//! Pruebas con ventanas y teclas de verdad, en el escritorio de quien las ejecuta.
//!
//! Mueven ventanas y simulan el teclado, así que no se lanzan solas. Hay que pedirlo
//! y no tocar el equipo durante unos segundos:
//!
//! ```text
//! cargo test -p gestor-platform --test ventanas_reales -- --ignored --test-threads=1
//! ```
#![cfg(windows)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use gestor_core::{
    Action, Arrow, Column, Desktop, Grid, GridMode, Monitor, Outcome, Placement, Rect, Request,
    Row, Shortcuts,
};
use gestor_platform::{
    Service, WindowId, WindowsDesktop, active_window, monitors, use_physical_pixels,
};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const ARROWS: [VIRTUAL_KEY; 4] = [VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN];

/// Los modificadores de los atajos que se usan aquí. Llevan Mayús de más para no
/// chocar con el propio programa si está abierto.
const MODIFIERS: &[VIRTUAL_KEY] = &[VK_CONTROL, VK_MENU, VK_SHIFT];

fn shortcuts() -> Shortcuts {
    [
        (Action::Left, "Ctrl+Alt+Shift+ArrowLeft"),
        (Action::Right, "Ctrl+Alt+Shift+ArrowRight"),
        (Action::Up, "Ctrl+Alt+Shift+ArrowUp"),
        (Action::Down, "Ctrl+Alt+Shift+ArrowDown"),
        (Action::Maximize, "Ctrl+Alt+Shift+Enter"),
    ]
    .into_iter()
    .fold(Shortcuts::default(), |shortcuts, (action, text)| {
        shortcuts.with(action, text.parse().unwrap()).unwrap()
    })
}

/// Ventana de laboratorio en otro proceso.
struct Lab {
    process: Child,
    hwnd: isize,
    log: Arc<Mutex<Vec<String>>>,
}

impl Lab {
    fn open(options: &[&str]) -> Self {
        use_physical_pixels();
        // cargo compila los ejemplos junto con las pruebas.
        let program = std::env::current_exe()
            .unwrap()
            .ancestors()
            .find_map(|folder| {
                let path = folder.join("examples").join("ventana_prueba.exe");
                path.exists().then_some(path)
            })
            .expect("falta el ejemplo ventana_prueba");
        let mut process = Command::new(program)
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(process.stdout.take().unwrap()).lines();
        let hwnd = lines
            .by_ref()
            .map_while(Result::ok)
            .find_map(|line| line.strip_prefix("hwnd ")?.parse().ok())
            .unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let writer = log.clone();
        std::thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                writer.lock().unwrap().push(line);
            }
        });
        let lab = Self { process, hwnd, log };
        lab.focus();
        lab
    }

    fn handle(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }

    fn id(&self) -> WindowId {
        WindowId::from_raw(self.hwnd)
    }

    fn focus(&self) {
        for _ in 0..50 {
            if active_window() == Some(self.id()) {
                sleep(Duration::from_millis(30));
                return;
            }
            // Una tecla sin efecto da permiso para cambiar la ventana activa.
            send(&[(VIRTUAL_KEY(0xE8), true), (VIRTUAL_KEY(0xE8), false)]);
            let _ = unsafe { SetForegroundWindow(self.handle()) };
            sleep(Duration::from_millis(20));
        }
        panic!("no se pudo activar la ventana de prueba");
    }

    /// Lo que se ve, medido aparte del código que se prueba.
    fn frame(&self) -> Rect {
        let mut rect = RECT::default();
        unsafe {
            DwmGetWindowAttribute(
                self.handle(),
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut rect).cast(),
                size_of::<RECT>() as u32,
            )
        }
        .unwrap();
        Rect::from_edges(rect.left, rect.top, rect.right, rect.bottom)
    }

    fn is_maximized(&self) -> bool {
        unsafe { IsZoomed(self.handle()) }.as_bool()
    }

    /// Lo que contó la ventana desde la última vez.
    fn take_log(&self) -> Vec<String> {
        sleep(Duration::from_millis(40));
        std::mem::take(&mut self.log.lock().unwrap())
    }

    /// Tamaños por los que pasó, sin repeticiones seguidas.
    fn take_sizes(&self) -> Vec<Rect> {
        let mut sizes: Vec<Rect> = self
            .take_log()
            .iter()
            .filter_map(|line| {
                let numbers: Vec<i32> = line
                    .strip_prefix("pos ")?
                    .split(' ')
                    .map(|n| n.parse().unwrap())
                    .collect();
                Some(Rect::new(numbers[0], numbers[1], numbers[2], numbers[3]))
            })
            .collect();
        sizes.dedup();
        sizes
    }

    /// Deja de atender mensajes durante un rato.
    fn block(&self, milliseconds: usize) {
        unsafe {
            PostMessageW(
                Some(self.handle()),
                WM_APP + 1,
                WPARAM(milliseconds),
                LPARAM(0),
            )
        }
        .unwrap();
        sleep(Duration::from_millis(30));
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        drop(self.process.stdin.take());
        let _ = self.process.wait();
    }
}

fn send(keys: &[(VIRTUAL_KEY, bool)]) {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&(key, down)| {
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if ARROWS.contains(&key) {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if !down {
                flags |= KEYEVENTF_KEYUP;
            }
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        wScan: unsafe { MapVirtualKeyW(key.0.into(), MAPVK_VK_TO_VSC) } as u16,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            }
        })
        .collect();
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    assert_eq!(sent as usize, inputs.len());
}

/// Teclas mantenidas mientras dura. Se sueltan aunque falle la prueba.
struct Modifiers(&'static [VIRTUAL_KEY]);

impl Modifiers {
    fn hold(keys: &'static [VIRTUAL_KEY]) -> Self {
        for &key in keys {
            send(&[(key, true)]);
        }
        Self(keys)
    }

    fn of_shortcuts() -> Self {
        Self::hold(MODIFIERS)
    }
}

impl Drop for Modifiers {
    fn drop(&mut self) {
        for &key in self.0.iter().rev() {
            send(&[(key, false)]);
        }
    }
}

fn tap(key: VIRTUAL_KEY) {
    send(&[(key, true), (key, false)]);
}

fn key_for(name: &str) -> VIRTUAL_KEY {
    match name {
        "←" => VK_LEFT,
        "→" => VK_RIGHT,
        "↑" => VK_UP,
        "↓" => VK_DOWN,
        "Enter" => VK_RETURN,
        other => panic!("tecla desconocida: {other}"),
    }
}

/// El servicio de verdad, con los atajos registrados y las cuadrículas de un monitor
/// ultrawide.
struct Bench {
    service: Service,
    timeout: Duration,
    outcomes: Receiver<(Action, Outcome)>,
}

impl Bench {
    fn start(timeout_ms: u64) -> Self {
        let (sender, outcomes) = mpsc::channel();
        let timeout = Duration::from_millis(timeout_ms);
        let service = Service::start(timeout, move |action, outcome| {
            let _ = sender.send((action, outcome));
        })
        .unwrap();
        assert_eq!(service.set_shortcuts(Some(&shortcuts())), []);
        service.set_grid_mode(GridMode::Ultrawide);
        Self {
            service,
            timeout,
            outcomes,
        }
    }

    /// Cierra la secuencia pendiente sin esperar a que venza el plazo.
    fn forget(&self) {
        self.service.set_timeout(self.timeout);
    }

    /// Pulsa una secuencia sin esperar a que la ventana llegue a cada sitio, y
    /// devuelve dónde acaba y lo que tardó en pararse desde la última tecla.
    fn hurry(&self, lab: &Lab, keys: &str, pause_ms: u64) -> (Rect, Duration) {
        let _modifiers = Modifiers::of_shortcuts();
        for name in keys.split_whitespace() {
            tap(key_for(name));
            sleep(Duration::from_millis(pause_ms));
        }
        let start = Instant::now();
        let mut still_since = (lab.frame(), start);
        while still_since.1.elapsed() < Duration::from_millis(100) {
            let frame = lab.frame();
            if frame != still_since.0 {
                still_since = (frame, Instant::now());
            }
            sleep(Duration::from_millis(2));
        }
        while self.outcomes.try_recv().is_ok() {}
        (
            still_since.0,
            still_since.1 - start + Duration::from_millis(pause_ms),
        )
    }

    fn outcome(&self) -> (Action, Outcome) {
        self.outcomes
            .recv_timeout(Duration::from_secs(2))
            .expect("el atajo no llegó")
    }

    /// Pulsa una secuencia con los modificadores mantenidos y devuelve lo que se ve
    /// después de cada tecla.
    fn run(&self, lab: &Lab, keys: &str, pause_ms: u64) -> Vec<Rect> {
        let _modifiers = Modifiers::of_shortcuts();
        let mut frames = Vec::new();
        for name in keys.split_whitespace() {
            let start = Instant::now();
            tap(key_for(name));
            self.outcome();
            frames.push(lab.frame());
            sleep(Duration::from_millis(pause_ms).saturating_sub(start.elapsed()));
        }
        frames
    }
}

fn monitor() -> Monitor {
    use_physical_pixels();
    let all = monitors();
    *all.iter()
        .find(|monitor| (monitor.bounds.x, monitor.bounds.y) == (0, 0))
        .unwrap()
}

fn area() -> Rect {
    monitor().area
}

fn zone(column: Column, row: Row) -> Rect {
    Placement { column, row }.rect(area())
}

const COLUMNS: [Column; 12] = [
    Column::LeftQuarter,
    Column::MidLeftQuarter,
    Column::MidRightQuarter,
    Column::RightQuarter,
    Column::LeftThird,
    Column::CenterThird,
    Column::RightThird,
    Column::LeftHalf,
    Column::RightHalf,
    Column::LeftTwoThirds,
    Column::RightTwoThirds,
    Column::Full,
];

#[test]
#[ignore = "mueve ventanas reales"]
fn todas_las_zonas_son_exactas_al_pixel() {
    for options in [
        &["estilo=normal"][..],
        &["estilo=sinmarco"],
        &["maximizada=si"],
    ] {
        let lab = Lab::open(options);
        let mut desktop = WindowsDesktop::new();
        let mut slowest = Duration::ZERO;
        for column in COLUMNS {
            for row in [Row::Full, Row::Top, Row::Bottom] {
                let placement = Placement { column, row };
                let start = Instant::now();
                let request = Request::Place(placement.zone(area()));
                let frame = desktop.apply(lab.id(), request).unwrap();
                slowest = slowest.max(start.elapsed());
                assert_eq!(
                    frame,
                    Some(placement.rect(area())),
                    "{options:?} {placement:?}"
                );
                assert_eq!(
                    lab.frame(),
                    placement.rect(area()),
                    "{options:?} {placement:?}"
                );
            }
        }
        println!("{options:?}: 36 zonas exactas, la más lenta en {slowest:?}");
    }
}

/// Casos 22, 41 y 55 con ventanas de verdad.
#[test]
#[ignore = "mueve ventanas reales"]
fn las_ventanas_vecinas_no_dejan_huecos() {
    use Column::*;
    let labs = [Lab::open(&[]), Lab::open(&[]), Lab::open(&[])];
    for columns in [
        [LeftThird, CenterThird, RightThird],
        [LeftHalf, MidRightQuarter, RightQuarter],
        [LeftQuarter, MidLeftQuarter, RightHalf],
    ] {
        for (lab, column) in labs.iter().zip(columns) {
            let placement = Placement {
                column,
                row: Row::Full,
            };
            WindowsDesktop::new()
                .apply(lab.id(), Request::Place(placement.zone(area())))
                .unwrap();
        }
        let frames = labs.each_ref().map(Lab::frame);
        assert_eq!(frames[0].x, area().x, "{columns:?}");
        assert_eq!(frames[0].right(), frames[1].x, "{columns:?}");
        assert_eq!(frames[1].right(), frames[2].x, "{columns:?}");
        assert_eq!(frames[2].right(), area().right(), "{columns:?}");
    }
}

/// Casos 01, 05, 07, 12, 31, 37, 39 y 42 de extremo a extremo.
#[test]
#[ignore = "simula el teclado"]
fn secuencias_con_atajos_reales() {
    use Column::*;
    let bench = Bench::start(1000);
    let lab = Lab::open(&[]);
    let all = area();
    let cases: &[(&str, &[Rect])] = &[
        (
            "→ ← ←",
            &[
                zone(RightThird, Row::Full),
                zone(CenterThird, Row::Full),
                zone(LeftThird, Row::Full),
            ],
        ),
        (
            "→ → ↑ Enter ←",
            &[
                zone(RightThird, Row::Full),
                zone(RightHalf, Row::Full),
                zone(RightHalf, Row::Top),
                all,
                zone(LeftThird, Row::Full),
            ],
        ),
        (
            "← ← → ← → ↑",
            &[
                zone(LeftThird, Row::Full),
                zone(LeftHalf, Row::Full),
                zone(RightHalf, Row::Full),
                zone(LeftHalf, Row::Full),
                zone(RightHalf, Row::Full),
                zone(RightHalf, Row::Top),
            ],
        ),
        (
            "→ → → → ↓ ←",
            &[
                zone(RightThird, Row::Full),
                zone(RightHalf, Row::Full),
                zone(RightTwoThirds, Row::Full),
                zone(RightTwoThirds, Row::Full),
                zone(RightTwoThirds, Row::Bottom),
                zone(LeftTwoThirds, Row::Bottom),
            ],
        ),
        (
            "→ → ↑ Enter Enter ←",
            &[
                zone(RightThird, Row::Full),
                zone(RightHalf, Row::Full),
                zone(RightHalf, Row::Top),
                all,
                zone(RightHalf, Row::Top),
                zone(LeftThird, Row::Full),
            ],
        ),
        (
            "↑ ← ↓ → ↑ ←",
            &[
                zone(Full, Row::Top),
                zone(LeftHalf, Row::Top),
                zone(LeftHalf, Row::Bottom),
                zone(RightHalf, Row::Bottom),
                zone(RightHalf, Row::Top),
                zone(LeftHalf, Row::Top),
            ],
        ),
    ];
    for (keys, expected) in cases {
        assert_eq!(bench.run(&lab, keys, 60), *expected, "{keys}");
        bench.forget();
    }
}

/// Caso 55: una ventana en la mitad y dos en un cuarto cada una, y su reflejo.
#[test]
#[ignore = "simula el teclado"]
fn una_mitad_y_dos_cuartos() {
    use Column::*;
    for animated in [false, true] {
        for layout in [
            [
                ("← ←", LeftHalf),
                ("→", RightQuarter),
                ("→ ←", MidRightQuarter),
            ],
            [
                ("→ →", RightHalf),
                ("←", LeftQuarter),
                ("← →", MidLeftQuarter),
            ],
        ] {
            let bench = Bench::start(1000);
            bench.service.set_animated(animated);
            let labs = [Lab::open(&[]), Lab::open(&[]), Lab::open(&[])];
            for (lab, (keys, column)) in labs.iter().zip(layout) {
                lab.focus();
                let (frame, _) = bench.hurry(lab, keys, 40);
                assert_eq!(
                    frame,
                    zone(column, Row::Full),
                    "{keys}, animada: {animated}"
                );
            }
            // Ninguna movió a las anteriores.
            for (lab, (keys, column)) in labs.iter().zip(layout) {
                assert_eq!(lab.frame(), zone(column, Row::Full), "{keys}");
            }
        }
    }
}

/// Casos 57 a 64: las ocho celdas, y el octante mientras la mitad siga a la vista.
#[test]
#[ignore = "simula el teclado"]
fn el_octante_dura_mientras_se_vea_la_mitad() {
    use Column::*;
    let bench = Bench::start(1000);
    let half = Lab::open(&[]);
    bench.run(&half, "← ←", 0);
    let other = Lab::open(&["rect=300,150,800,600"]);
    assert_eq!(
        bench.run(&other, "→ ↑ ↓ ← ← ← ↑", 60),
        [
            zone(RightQuarter, Row::Full),
            zone(RightQuarter, Row::Top),
            zone(RightQuarter, Row::Bottom),
            zone(MidRightQuarter, Row::Bottom),
            zone(MidLeftQuarter, Row::Bottom),
            zone(LeftQuarter, Row::Bottom),
            zone(LeftQuarter, Row::Top),
        ]
    );

    let quarter = zone(RightQuarter, Row::Full);
    let third = zone(RightThird, Row::Full);
    let expect = |target: Rect, situation: &str| {
        other.focus();
        bench.forget();
        assert_eq!(bench.run(&other, "→", 0), [target], "{situation}");
    };
    expect(quarter, "a la vista");
    let _ = unsafe { ShowWindow(half.handle(), SW_SHOWMINNOACTIVE) };
    expect(third, "minimizada");
    let _ = unsafe { ShowWindow(half.handle(), SW_SHOWNOACTIVATE) };
    expect(quarter, "restaurada");
    let cover = Lab::open(&["maximizada=si"]);
    expect(third, "tapada por otra maximizada");
    drop(cover);
    expect(quarter, "destapada");
    // Una capa que ocupa toda la pantalla, pero deja ver y pulsar lo que hay debajo.
    let Rect { width, height, .. } = monitor().bounds;
    let layer = Lab::open(&["estilo=capa", &format!("rect=0,0,{width},{height}")]);
    expect(quarter, "debajo de una capa transparente");
    drop(layer);
    let place = Placement {
        column: CenterThird,
        row: Row::Full,
    };
    WindowsDesktop::new()
        .apply(half.id(), Request::Place(place.zone(area())))
        .unwrap();
    expect(third, "movida");
}

/// Casos 68, 70 y 71: la cuadrícula se cambia sin reiniciar.
#[test]
#[ignore = "simula el teclado"]
fn la_cuadricula_se_elige_sobre_la_marcha() {
    use Column::*;
    let bench = Bench::start(1000);
    let lab = Lab::open(&[]);
    assert_eq!(bench.run(&lab, "←", 0), [zone(LeftThird, Row::Full)]);
    bench.service.set_grid_mode(GridMode::Quadrants);
    assert_eq!(
        bench.run(&lab, "→ → ↑ ← ↓", 60),
        [
            zone(RightHalf, Row::Full),
            zone(RightHalf, Row::Full),
            zone(RightHalf, Row::Top),
            zone(LeftHalf, Row::Top),
            zone(LeftHalf, Row::Bottom),
        ]
    );
    // En automático decide la forma de este monitor.
    bench.service.set_grid_mode(GridMode::Auto);
    let Rect { width, height, .. } = monitor().bounds;
    let first = if width >= 2 * height {
        RightThird
    } else {
        RightHalf
    };
    assert_eq!(bench.run(&lab, "→", 0), [zone(first, Row::Full)]);
}

/// Con animación se acaba en los mismos sitios, también si cada tecla llega mientras la
/// ventana aún va de camino.
#[test]
#[ignore = "simula el teclado"]
fn secuencias_animadas_con_atajos_reales() {
    use Column::*;
    let bench = Bench::start(1000);
    bench.service.set_animated(true);
    for (options, pauses) in [
        (&["estilo=normal"][..], &[20, 70, 180][..]),
        (&["estilo=sinmarco"], &[40]),
        (&["min=1414,807"], &[40]),
    ] {
        let lab = Lab::open(options);
        for (keys, column, row) in [
            ("→", RightThird, Row::Full),
            ("→ ← ←", LeftThird, Row::Full),
            ("→ → →", RightTwoThirds, Row::Full),
            ("← → ↓", CenterThird, Row::Bottom),
            ("← ← → ↑ Enter Enter", RightHalf, Row::Top),
            ("→ → ↑ Enter ←", LeftThird, Row::Full),
            ("Enter →", RightThird, Row::Full),
        ] {
            for &pause in pauses {
                let zone = Placement { column, row }.zone(area());
                let expected = if options[0].starts_with("min") {
                    // 1414 × 807 con los márgenes invisibles son 1400 × 800 visibles.
                    zone.fit(zone.target.width.max(1400), zone.target.height.max(800))
                } else {
                    zone.target
                };
                let (frame, _) = bench.hurry(&lab, keys, pause);
                assert_eq!(frame, expected, "{options:?}, {keys}, cada {pause} ms");
                bench.forget();
            }
        }
    }
}

#[test]
#[ignore = "simula el teclado"]
fn la_animacion_es_corta_y_va_por_un_camino_recto() {
    let bench = Bench::start(1000);
    bench.service.set_animated(true);
    let lab = Lab::open(&["rect=300,150,800,600"]);
    let original = lab.frame();
    for (keys, target) in [
        ("→", zone(Column::RightThird, Row::Full)),
        ("↑", zone(Column::RightThird, Row::Top)),
        ("←", zone(Column::CenterThird, Row::Top)),
    ] {
        let start = lab.frame();
        lab.take_log();
        let (frame, elapsed) = bench.hurry(&lab, keys, 0);
        assert_eq!(frame, target);
        let path = lab.take_sizes();
        println!("{keys}: {} fotogramas en {elapsed:.0?}", path.len());
        assert!(path.len() > 6, "{path:?}");
        assert!(elapsed < Duration::from_millis(220), "{elapsed:?}");
        for pair in path.windows(2) {
            let toward = |from: i32, to: i32, goal: i32| (goal - from).signum() * (to - from) >= 0;
            assert!(
                toward(start.x, pair[1].x, target.x) && toward(pair[0].x, pair[1].x, target.x - 7),
                "{keys} retrocede: {path:?}"
            );
        }
    }
    // Una ventana que Windows acopló o maximizó también vuelve a donde estaba.
    bench.forget();
    let _ = unsafe { SetWindowPos(lab.handle(), None, 300, 150, 800, 600, SWP_NOZORDER) };
    assert_eq!(bench.hurry(&lab, "Enter Enter", 40).0, original);
}

/// Casos 09, 13 y 14: el plazo, con tiempos reales y margen para el sistema.
#[test]
#[ignore = "simula el teclado"]
fn el_plazo_con_atajos_reales() {
    let bench = Bench::start(500);
    let lab = Lab::open(&[]);
    for (pause, column) in [
        (400, Column::CenterThird),
        (480, Column::CenterThird),
        (520, Column::LeftThird),
        (700, Column::LeftThird),
    ] {
        let frames = bench.run(&lab, "→ ←", pause);
        assert_eq!(frames[1], zone(column, Row::Full), "pausa de {pause} ms");
        bench.forget();
    }
}

/// Caso 16: mantener la flecha cuenta como un solo toque, y no renueva el plazo.
#[test]
#[ignore = "simula el teclado"]
fn mantener_una_flecha_cuenta_una_vez() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&[]);
    let _modifiers = Modifiers::of_shortcuts();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1500) {
        send(&[(VK_RIGHT, true)]);
        sleep(Duration::from_millis(33));
    }
    send(&[(VK_RIGHT, false)]);
    bench.outcome();
    assert!(bench.outcomes.try_recv().is_err(), "llegó más de un aviso");
    assert_eq!(lab.frame(), zone(Column::RightThird, Row::Full));
    // El plazo cuenta desde el toque, no desde la última repetición.
    tap(VK_LEFT);
    bench.outcome();
    assert_eq!(lab.frame(), zone(Column::LeftThird, Row::Full));
}

/// Caso 21: sin modificadores, el programa recibe sus teclas. Con ellos, el atajo no
/// le llega.
#[test]
#[ignore = "simula el teclado"]
fn las_flechas_solas_llegan_al_programa() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&[]);
    let before = lab.frame();
    lab.take_log();
    for key in [VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_RETURN] {
        tap(key);
    }
    let received: Vec<String> = lab.take_log();
    assert_eq!(
        received,
        ["tecla 37", "tecla 39", "tecla 38", "tecla 40", "tecla 13"]
    );
    assert_eq!(lab.frame(), before);
    assert!(bench.outcomes.try_recv().is_err());

    bench.run(&lab, "← ↑ Enter", 100);
    let received = lab.take_log();
    for key in ["tecla 37", "tecla 38", "tecla 13"] {
        assert!(!received.iter().any(|line| line == key), "{received:?}");
    }
    assert!(
        !received.iter().any(|line| line.starts_with("orden f100")),
        "se activó el menú: {received:?}"
    );
}

/// Caso 43 y salida de maximizada: sin pasar por el tamaño anterior.
#[test]
#[ignore = "simula el teclado"]
fn de_maximizada_se_va_directamente_al_destino() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&["rect=300,150,800,600"]);
    let original = lab.frame();
    let _ = unsafe { ShowWindow(lab.handle(), SW_MAXIMIZE) };
    assert_eq!(bench.run(&lab, "Enter", 0), [original]);
    assert_eq!(bench.run(&lab, "Enter", 0), [area()]);
    assert!(lab.is_maximized());

    lab.take_log();
    let target = zone(Column::RightThird, Row::Full);
    assert_eq!(bench.run(&lab, "→", 0), [target]);
    assert!(!lab.is_maximized());
    let sizes = lab.take_sizes();
    println!("tamaños al salir de maximizada: {sizes:?}");
    for size in sizes {
        assert!(size.is_near(&target, 16), "pasó por {size:?}");
    }
}

/// Una ventana que Windows acopló con Win + flecha se maneja igual que las demás, y
/// deshacer la maximización la devuelve a donde estaba.
#[test]
#[ignore = "simula el teclado"]
fn una_ventana_acoplada_por_windows() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&["rect=300,150,800,600"]);
    let arranged = || unsafe { IsWindowArranged(lab.handle()) }.as_bool();
    let snap = || {
        {
            let _windows_key = Modifiers::hold(&[VK_LWIN]);
            tap(VK_RIGHT);
        }
        let start = Instant::now();
        while !arranged() && start.elapsed() < Duration::from_secs(2) {
            sleep(Duration::from_millis(20));
        }
        sleep(Duration::from_millis(400));
        // El asistente que ofrece otras ventanas para el hueco libre.
        if active_window() != Some(lab.id()) {
            tap(VK_ESCAPE);
            sleep(Duration::from_millis(200));
        }
        lab.focus();
        assert!(arranged(), "Windows no acopló la ventana");
        lab.frame()
    };

    let docked = snap();
    println!("acoplada por Windows en {docked:?}");
    assert_eq!(
        bench.run(&lab, "← → ↑", 60),
        [
            zone(Column::LeftThird, Row::Full),
            zone(Column::CenterThird, Row::Full),
            zone(Column::CenterThird, Row::Top),
        ]
    );
    assert!(!arranged());
    bench.forget();

    let docked = snap();
    assert_eq!(bench.run(&lab, "Enter Enter", 60), [area(), docked]);
}

/// Al soltar Alt después de un atajo no debe activarse el menú del programa, ni al
/// soltar la tecla Windows abrirse Inicio.
#[test]
#[ignore = "simula el teclado"]
fn soltar_los_modificadores_no_tiene_efectos() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&[]);
    for (text, modifier, key) in [
        ("Alt+KeyJ", &[VK_MENU], VK_J),
        ("Alt+ArrowLeft", &[VK_MENU], VK_LEFT),
        ("Meta+F9", &[VK_LWIN], VK_F9),
    ] {
        let shortcuts = shortcuts()
            .with(Action::Left, text.parse().unwrap())
            .unwrap();
        assert_eq!(bench.service.set_shortcuts(Some(&shortcuts)), [], "{text}");
        lab.take_log();
        {
            let _modifier = Modifiers::hold(modifier);
            tap(key);
            assert_eq!(bench.outcome().0, Action::Left, "{text}");
        }
        sleep(Duration::from_millis(400));
        assert_eq!(active_window(), Some(lab.id()), "{text} cambió el foco");
        let received = lab.take_log();
        assert!(
            !received.iter().any(|line| line.starts_with("orden")),
            "{text} activó el menú: {received:?}"
        );
    }
}

/// Caso 44: con un tamaño mínimo grande, sin asomar fuera de la pantalla.
#[test]
#[ignore = "simula el teclado"]
fn un_tamano_minimo_no_interrumpe_ni_asoma() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&["min=1414,807"]);
    let area = area();
    lab.take_log();
    let frames = bench.run(&lab, "→ ← ↓ ← →", 150);
    // 1414 × 807 con los márgenes invisibles son 1400 × 800 visibles.
    let center = area.x + 1147 + (1146_i32 - 1400).div_euclid(2);
    assert_eq!(
        frames,
        [
            Rect::new(area.right() - 1400, 0, 1400, area.height),
            Rect::new(center, 0, 1400, area.height),
            Rect::new(center, area.bottom() - 800, 1400, 800),
            Rect::new(0, area.bottom() - 800, 1400, 800),
            Rect::new(center, area.bottom() - 800, 1400, 800),
        ]
    );
    let sizes = lab.take_sizes();
    println!("con tamaño mínimo pasó por: {sizes:?}");
    assert_eq!(sizes.len(), 5, "hubo saltos intermedios: {sizes:?}");
}

/// Caso 45: una terminal que se ajusta a celdas un instante después.
#[test]
#[ignore = "simula el teclado"]
fn una_terminal_ajustada_por_celdas_no_interrumpe() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&["celda=19,41"]);
    bench.run(&lab, "→ ← ←", 200);
    let frame = lab.frame();
    let target = zone(Column::LeftThird, Row::Full);
    assert_eq!((frame.x, frame.y), (target.x, target.y));
    assert!((0..19).contains(&(target.width - frame.width)), "{frame:?}");
    assert!(
        (0..41).contains(&(target.height - frame.height)),
        "{frame:?}"
    );
}

#[test]
#[ignore = "simula el teclado"]
fn una_ventana_de_tamano_fijo_solo_se_mueve() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&["estilo=fija"]);
    let Rect { width, height, .. } = lab.frame();
    let area = area();
    assert_eq!(
        bench.run(&lab, "→ ↓ ← ←", 150),
        [
            Rect::new(area.right() - width, 0, width, height),
            Rect::new(area.right() - width, area.bottom() - height, width, height),
            Rect::new(
                area.x + 1147 + (1146 - width).div_euclid(2),
                area.bottom() - height,
                width,
                height
            ),
            Rect::new(0, area.bottom() - height, width, height),
        ]
    );
}

#[test]
#[ignore = "simula el teclado"]
fn a_pantalla_completa_no_se_toca() {
    let bench = Bench::start(1000);
    let Rect { width, height, .. } = monitor().bounds;
    let lab = Lab::open(&["estilo=completa", &format!("rect=0,0,{width},{height}")]);
    let before = lab.frame();
    let _modifiers = Modifiers::of_shortcuts();
    for key in [VK_LEFT, VK_RETURN] {
        tap(key);
        assert_eq!(bench.outcome().1, Outcome::Ignored);
    }
    assert_eq!(lab.frame(), before);
}

/// Una aplicación ocupada no bloquea el gestor, y al volver acaba en el último
/// destino, no en uno anterior.
#[test]
#[ignore = "simula el teclado"]
fn una_aplicacion_ocupada_acaba_en_el_ultimo_destino() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&[]);
    for (busy, keys) in [(1500, "→ ← ↑"), (550, "→ ← ↑"), (350, "← → → ↓")] {
        lab.block(busy);
        let start = Instant::now();
        bench.run(&lab, keys, 200);
        let elapsed = start.elapsed();
        sleep(Duration::from_millis(busy as u64 + 400).saturating_sub(elapsed));
        let expected = keys
            .split_whitespace()
            .map(|key| match key {
                "←" => Arrow::Left,
                "→" => Arrow::Right,
                "↑" => Arrow::Up,
                _ => Arrow::Down,
            })
            .fold(None, |placement: Option<Placement>, arrow| {
                Some(
                    placement.map_or(Placement::start(arrow, Grid::Sextants), |p| {
                        p.next(arrow, Grid::Sextants)
                    }),
                )
            })
            .unwrap();
        assert_eq!(
            lab.frame(),
            expected.rect(area()),
            "ocupada {busy} ms, {keys}"
        );
        bench.forget();
    }
}

/// Si una aplicación se cuelga justo mientras cambia de tamaño, los atajos siguen
/// funcionando con las demás, y ella acaba en su destino cuando se recupera.
#[test]
#[ignore = "simula el teclado"]
fn una_aplicacion_colgada_no_bloquea_a_las_demas() {
    let bench = Bench::start(1000);
    let healthy = Lab::open(&[]);
    let stuck = Lab::open(&["cuelgue=3500"]);
    let hang = Instant::now();
    let _modifiers = Modifiers::of_shortcuts();
    tap(VK_RIGHT);
    sleep(Duration::from_millis(100));
    healthy.focus();
    tap(VK_LEFT);
    for _ in 0..2 {
        bench
            .outcomes
            .recv_timeout(Duration::from_millis(3000))
            .expect("los atajos se quedaron bloqueados");
    }
    assert_eq!(healthy.frame(), zone(Column::LeftThird, Row::Full));
    assert!(hang.elapsed() < Duration::from_millis(3000));
    sleep(Duration::from_millis(4500).saturating_sub(hang.elapsed()));
    assert_eq!(stuck.frame(), zone(Column::RightThird, Row::Full));
}

/// Casos 17 y 47 con cambios de ventana reales.
#[test]
#[ignore = "simula el teclado"]
fn cambiar_de_ventana_cierra_la_secuencia() {
    let bench = Bench::start(2000);
    let first = Lab::open(&[]);
    let second = Lab::open(&[]);

    first.focus();
    bench.run(&first, "→", 0);
    second.focus();
    let frames = bench.run(&second, "←", 0);
    assert_eq!(frames, [zone(Column::LeftThird, Row::Full)]);
    assert_eq!(first.frame(), zone(Column::RightThird, Row::Full));

    // Ir y volver sin pulsar nada en la otra también la cierra.
    first.focus();
    bench.run(&first, "→", 0);
    second.focus();
    first.focus();
    let frames = bench.run(&first, "←", 0);
    assert_eq!(frames, [zone(Column::LeftThird, Row::Full)]);
}

/// Caso 48: arrastrar la ventana por su título, aunque sea poco.
#[test]
#[ignore = "simula el teclado y el ratón"]
fn arrastrar_la_ventana_cierra_la_secuencia() {
    let bench = Bench::start(3000);
    let lab = Lab::open(&[]);
    let frame = bench.run(&lab, "→", 0)[0];

    let mut original = Default::default();
    unsafe { GetCursorPos(&mut original) }.unwrap();
    let title = (frame.x + frame.width / 2, frame.y + 15);
    let mouse = |flags| {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        assert_eq!(unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }, 1);
        sleep(Duration::from_millis(40));
    };
    unsafe { SetCursorPos(title.0, title.1) }.unwrap();
    mouse(MOUSEEVENTF_LEFTDOWN);
    for step in 1..=6 {
        unsafe { SetCursorPos(title.0 - 4 * step, title.1 + 3 * step) }.unwrap();
        sleep(Duration::from_millis(20));
    }
    mouse(MOUSEEVENTF_LEFTUP);
    unsafe { SetCursorPos(original.x, original.y) }.unwrap();

    let moved = lab.frame();
    assert_ne!(moved, frame, "el arrastre simulado no movió la ventana");
    assert!(moved.is_near(&frame, 64), "se movió demasiado: {moved:?}");
    let frames = bench.run(&lab, "←", 0);
    assert_eq!(frames, [zone(Column::LeftThird, Row::Full)]);
}

/// Caso 50: se identifica la combinación que ya usa otro programa.
#[test]
#[ignore = "registra atajos"]
fn se_detectan_los_atajos_ocupados() {
    let other = Service::start(Duration::from_secs(1), |_, _| {}).unwrap();
    let ours = Service::start(Duration::from_secs(1), |_, _| {}).unwrap();
    let mut busy = shortcuts();
    for (action, text) in [
        (Action::Left, "Ctrl+Alt+Shift+F9"),
        (Action::Right, "Ctrl+Alt+Shift+F10"),
        (Action::Up, "Ctrl+Alt+Shift+F11"),
        (Action::Maximize, "Ctrl+Alt+Shift+F8"),
    ] {
        busy = busy.with(action, text.parse().unwrap()).unwrap();
    }
    assert_eq!(other.set_shortcuts(Some(&busy)), []);
    // Solo coincide la flecha abajo.
    assert_eq!(ours.set_shortcuts(Some(&shortcuts())), [Action::Down]);
    // Al liberarla el otro programa, queda disponible.
    other.set_shortcuts(None);
    assert_eq!(ours.set_shortcuts(Some(&shortcuts())), []);
}

/// Caso 49: cambiar los atajos sin reiniciar. El anterior queda libre.
#[test]
#[ignore = "simula el teclado"]
fn los_atajos_se_cambian_sobre_la_marcha() {
    let bench = Bench::start(1000);
    let lab = Lab::open(&[]);
    let changed = shortcuts()
        .with(Action::Left, "Ctrl+Alt+Shift+KeyJ".parse().unwrap())
        .unwrap();
    assert_eq!(bench.service.set_shortcuts(Some(&changed)), []);
    lab.take_log();

    let _modifiers = Modifiers::of_shortcuts();
    tap(VK_J);
    assert_eq!(bench.outcome().0, Action::Left);
    assert_eq!(lab.frame(), zone(Column::LeftThird, Row::Full));

    tap(VK_LEFT);
    sleep(Duration::from_millis(100));
    assert!(bench.outcomes.try_recv().is_err());
    let received = lab.take_log();
    assert!(
        received.iter().any(|line| line == "tecla 37"),
        "{received:?}"
    );
}
