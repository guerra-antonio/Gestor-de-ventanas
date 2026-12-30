//! Pruebas de aceptación de la especificación (sección 8), con un reloj y un
//! escritorio simulados. Los números de los casos son los del documento.
//!
//! Los casos que dependen del sistema (16, 21, 43, 49 y 50) se comprueban además
//! con ventanas y teclas reales en el crate de plataforma.

use std::time::Duration;

use gestor_core::{
    Action, Desktop, Engine, GridMode, Monitor, Outcome, Press, Rect, Refusal, Request,
    WindowState, Work, Zone, monitor_for, settle_into,
};

// Zonas de un área útil de 3440 × 1440, escritas a mano a partir de la tabla de la
// sección 6 para no comprobar el código contra sí mismo.
const LEFT_QUARTER: Rect = Rect::new(0, 0, 860, 1440);
const MID_LEFT_QUARTER: Rect = Rect::new(860, 0, 860, 1440);
const MID_RIGHT_QUARTER: Rect = Rect::new(1720, 0, 860, 1440);
const RIGHT_QUARTER: Rect = Rect::new(2580, 0, 860, 1440);
const LEFT_THIRD: Rect = Rect::new(0, 0, 1147, 1440);
const CENTER_THIRD: Rect = Rect::new(1147, 0, 1146, 1440);
const RIGHT_THIRD: Rect = Rect::new(2293, 0, 1147, 1440);
const LEFT_HALF: Rect = Rect::new(0, 0, 1720, 1440);
const RIGHT_HALF: Rect = Rect::new(1720, 0, 1720, 1440);
const LEFT_TWO_THIRDS: Rect = Rect::new(0, 0, 2293, 1440);
const RIGHT_TWO_THIRDS: Rect = Rect::new(1147, 0, 2293, 1440);
const FULL: Rect = Rect::new(0, 0, 3440, 1440);

const FREE: Rect = Rect::new(400, 200, 900, 700);

/// Lo que dura un fotograma del escritorio simulado.
const FRAME: Duration = Duration::from_millis(6);

const fn top(zone: Rect) -> Rect {
    Rect {
        height: 720,
        ..zone
    }
}

const fn bottom(zone: Rect) -> Rect {
    Rect {
        y: 720,
        height: 720,
        ..zone
    }
}

#[derive(Clone, Copy)]
struct Window {
    frame: Rect,
    /// Tamaño al que vuelve al dejar de estar maximizada.
    normal: Rect,
    maximized: bool,
    min: (i32, i32),
    /// Solo admite tamaños múltiplos de esta celda, como algunas terminales.
    cell: (i32, i32),
    resizable: bool,
    can_maximize: bool,
    manageable: bool,
    /// No atiende ningún cambio, como una aplicación ocupada.
    busy: bool,
    denies: bool,
    /// Lo que tarda en cambiar de tamaño.
    cost: Duration,
}

impl Window {
    fn new(frame: Rect) -> Self {
        Self {
            frame,
            normal: frame,
            maximized: false,
            min: (0, 0),
            cell: (1, 1),
            resizable: true,
            can_maximize: true,
            manageable: true,
            busy: false,
            denies: false,
            cost: Duration::ZERO,
        }
    }
}

struct FakeDesktop {
    monitors: Vec<Monitor>,
    windows: Vec<Window>,
    /// Cuál está encima de cuál, empezando por la de delante.
    order: Vec<usize>,
    clock: Duration,
    /// Todo lo que se pidió: a qué ventana y cómo quedó.
    requests: Vec<(usize, Rect)>,
}

impl Desktop for FakeDesktop {
    type Window = usize;

    fn now(&self) -> Duration {
        self.clock
    }

    fn inspect(&mut self, window: usize) -> Option<WindowState> {
        let window = &self.windows[window];
        if !window.manageable {
            return None;
        }
        let monitor = monitor_for(&window.frame, &self.monitors)?;
        Some(WindowState {
            frame: window.frame,
            monitor,
            maximized: window.maximized,
            can_maximize: window.can_maximize,
        })
    }

    fn above(&mut self, window: usize) -> Vec<(usize, Rect)> {
        let in_front = self.order.iter().take_while(|&&other| other != window);
        in_front
            .map(|&other| (other, self.windows[other]))
            .filter(|(_, other)| other.manageable)
            .map(|(id, other)| (id, other.frame))
            .collect()
    }

    fn apply(&mut self, window: usize, request: Request) -> Result<Option<Rect>, Refusal> {
        let Window {
            frame: before,
            denies,
            busy,
            cost,
            ..
        } = self.windows[window];
        self.requests.push((window, before));
        if denies {
            return Err(Refusal::AccessDenied);
        }
        if busy {
            return Ok(None);
        }
        match request {
            Request::Place(zone) => self.place(window, &zone),
            Request::Maximize => self.maximize(window),
            Request::Restore => {
                let window = &mut self.windows[window];
                window.frame = window.normal;
                window.maximized = false;
            }
        }
        let frame = self.windows[window].frame;
        if frame.size() != before.size() {
            self.clock += cost;
        }
        self.requests.last_mut().unwrap().1 = frame;
        Ok(Some(frame))
    }
}

impl FakeDesktop {
    fn place(&mut self, window: usize, zone: &Zone) {
        let window = &mut self.windows[window];
        window.maximized = false;
        settle_into::<()>(zone, (0, 0), |rect| {
            let (width, height) = if window.resizable {
                (
                    rect.width.max(window.min.0) / window.cell.0 * window.cell.0,
                    rect.height.max(window.min.1) / window.cell.1 * window.cell.1,
                )
            } else {
                (window.frame.width, window.frame.height)
            };
            window.frame = Rect::new(rect.x, rect.y, width, height);
            Ok(window.frame)
        })
        .unwrap();
    }

    fn maximize(&mut self, window: usize) {
        let area = monitor_for(&self.windows[window].frame, &self.monitors)
            .unwrap()
            .area;
        let window = &mut self.windows[window];
        window.normal = window.frame;
        window.frame = area;
        window.maximized = true;
    }
}

struct Bench {
    engine: Engine<usize>,
    desktop: FakeDesktop,
    active: usize,
    pause: Duration,
    last: Option<Outcome>,
}

/// Un monitor de 3440 × 1440 con una ventana libre y T = 1000 ms.
fn bench() -> Bench {
    bench_with(1000, vec![Window::new(FREE)])
}

/// Lo mismo, con las ventanas animadas.
fn animated_with(window: Window) -> Bench {
    let mut test = bench_with(1000, vec![window]);
    test.engine.set_animated(true);
    test
}

fn bench_with(timeout_ms: u64, windows: Vec<Window>) -> Bench {
    Bench {
        engine: Engine::new(Duration::from_millis(timeout_ms)),
        desktop: FakeDesktop {
            monitors: vec![Monitor {
                id: 1,
                bounds: FULL,
                area: FULL,
            }],
            order: (0..windows.len()).collect(),
            windows,
            clock: Duration::from_secs(1),
            requests: Vec::new(),
        },
        active: 0,
        pause: Duration::from_millis(200),
        last: None,
    }
}

impl Bench {
    fn wait(&mut self, milliseconds: u64) -> &mut Self {
        self.wait_until(self.desktop.clock + Duration::from_millis(milliseconds));
        self
    }

    /// Deja pasar el tiempo, fotograma a fotograma mientras algo se mueva.
    fn wait_until(&mut self, end: Duration) {
        while self.engine.work() == Work::Moving && self.desktop.clock + FRAME <= end {
            self.desktop.clock += FRAME;
            self.engine.advance(&mut self.desktop);
        }
        self.desktop.clock = self.desktop.clock.max(end);
    }

    /// Espera a que termine la animación y devuelve dónde acabó la ventana.
    fn settle(&mut self) -> Rect {
        while self.engine.work() == Work::Moving {
            self.desktop.clock += FRAME;
            self.engine.advance(&mut self.desktop);
        }
        self.frame()
    }

    /// Lo que se ha visto de la ventana activa desde la última vez.
    fn take_path(&mut self) -> Vec<Rect> {
        let requests = std::mem::take(&mut self.desktop.requests);
        let active = |&(window, _): &(usize, Rect)| window == self.active;
        requests.into_iter().filter(active).map(|r| r.1).collect()
    }

    fn activate(&mut self, window: usize) -> &mut Self {
        self.active = window;
        self.desktop.order.retain(|&other| other != window);
        self.desktop.order.insert(0, window);
        self.engine.window_activated(window);
        self
    }

    fn frame(&self) -> Rect {
        self.desktop.windows[self.active].frame
    }

    fn press(&mut self, key: &str) {
        let action = match key {
            "←" => Action::Left,
            "→" => Action::Right,
            "↑" => Action::Up,
            "↓" => Action::Down,
            "Enter" => Action::Maximize,
            other => panic!("tecla desconocida: {other}"),
        };
        let press = Press {
            action,
            at: self.desktop.clock,
            window: Some(self.active),
        };
        self.last = Some(self.engine.press(&mut self.desktop, press));
    }

    /// Pulsa la secuencia con la pausa habitual y devuelve dónde acaba la ventana
    /// después de cada tecla.
    fn run(&mut self, keys: &str) -> Vec<Rect> {
        let mut frames = Vec::new();
        let mut next = self.desktop.clock;
        for key in keys.split_whitespace() {
            self.wait_until(next);
            next += self.pause;
            self.press(key);
            frames.push(self.settle());
        }
        frames
    }

    /// Pulsa la secuencia sin esperar a que la ventana llegue y devuelve dónde acaba.
    fn hurry(&mut self, keys: &str, pause_ms: u64) -> Rect {
        for key in keys.split_whitespace() {
            self.press(key);
            self.wait(pause_ms);
        }
        self.settle()
    }

    /// Resultado final de la secuencia.
    fn end(&mut self, keys: &str) -> Rect {
        *self.run(keys).last().unwrap()
    }
}

/// Casos que son una secuencia rápida desde cero: cada pulsación con su resultado.
const SEQUENCES: &[(&str, &str, &[Rect])] = &[
    ("01", "→ ← ←", &[RIGHT_THIRD, CENTER_THIRD, LEFT_THIRD]),
    ("02", "← → →", &[LEFT_THIRD, CENTER_THIRD, RIGHT_THIRD]),
    ("03 a", "→ →", &[RIGHT_THIRD, RIGHT_HALF]),
    ("03 b", "← ←", &[LEFT_THIRD, LEFT_HALF]),
    ("04", "→ ↑", &[RIGHT_THIRD, top(RIGHT_THIRD)]),
    (
        "05",
        "→ ← ↑",
        &[RIGHT_THIRD, CENTER_THIRD, top(CENTER_THIRD)],
    ),
    (
        "06",
        "← → ↓",
        &[LEFT_THIRD, CENTER_THIRD, bottom(CENTER_THIRD)],
    ),
    ("07", "→ → ↑", &[RIGHT_THIRD, RIGHT_HALF, top(RIGHT_HALF)]),
    ("08", "← ← ↓", &[LEFT_THIRD, LEFT_HALF, bottom(LEFT_HALF)]),
    (
        "12",
        "→ → ↑ Enter ←",
        &[RIGHT_THIRD, RIGHT_HALF, top(RIGHT_HALF), FULL, LEFT_THIRD],
    ),
    (
        "18",
        "→ → → ↑",
        &[
            RIGHT_THIRD,
            RIGHT_HALF,
            RIGHT_TWO_THIRDS,
            top(RIGHT_TWO_THIRDS),
        ],
    ),
    (
        "19",
        "→ ↑ ↓ ←",
        &[
            RIGHT_THIRD,
            top(RIGHT_THIRD),
            bottom(RIGHT_THIRD),
            bottom(CENTER_THIRD),
        ],
    ),
    (
        "20",
        "→ → ← ↓",
        &[RIGHT_THIRD, RIGHT_HALF, LEFT_HALF, bottom(LEFT_HALF)],
    ),
    ("23", "↑", &[top(FULL)]),
    ("25 a", "↑ ←", &[top(FULL), top(LEFT_HALF)]),
    ("25 b", "← ↑", &[LEFT_THIRD, top(LEFT_THIRD)]),
    (
        "26 a",
        "↑ ← ↓ →",
        &[
            top(FULL),
            top(LEFT_HALF),
            bottom(LEFT_HALF),
            bottom(RIGHT_HALF),
        ],
    ),
    (
        "26 b",
        "← ↑ ↓ →",
        &[
            LEFT_THIRD,
            top(LEFT_THIRD),
            bottom(LEFT_THIRD),
            bottom(CENTER_THIRD),
        ],
    ),
    (
        "28",
        "← ↑ ↓ → → →",
        &[
            LEFT_THIRD,
            top(LEFT_THIRD),
            bottom(LEFT_THIRD),
            bottom(CENTER_THIRD),
            bottom(RIGHT_THIRD),
            bottom(RIGHT_THIRD),
        ],
    ),
    ("29", "← ← →", &[LEFT_THIRD, LEFT_HALF, RIGHT_HALF]),
    ("30", "→ → ←", &[RIGHT_THIRD, RIGHT_HALF, LEFT_HALF]),
    (
        "31",
        "← ← → ← → ↑",
        &[
            LEFT_THIRD,
            LEFT_HALF,
            RIGHT_HALF,
            LEFT_HALF,
            RIGHT_HALF,
            top(RIGHT_HALF),
        ],
    ),
    ("33", "↓", &[bottom(FULL)]),
    ("34 b", "↑ →", &[top(FULL), top(RIGHT_HALF)]),
    (
        "34 c",
        "← ← → ↑",
        &[LEFT_THIRD, LEFT_HALF, RIGHT_HALF, top(RIGHT_HALF)],
    ),
    (
        "35",
        "↑ ← ↓ → ↑ ←",
        &[
            top(FULL),
            top(LEFT_HALF),
            bottom(LEFT_HALF),
            bottom(RIGHT_HALF),
            top(RIGHT_HALF),
            top(LEFT_HALF),
        ],
    ),
    (
        "37 a",
        "→ → →",
        &[RIGHT_THIRD, RIGHT_HALF, RIGHT_TWO_THIRDS],
    ),
    ("37 b", "← ← ←", &[LEFT_THIRD, LEFT_HALF, LEFT_TWO_THIRDS]),
    (
        "38",
        "→ → → ←",
        &[RIGHT_THIRD, RIGHT_HALF, RIGHT_TWO_THIRDS, LEFT_TWO_THIRDS],
    ),
    (
        "39",
        "→ → → → ↓",
        &[
            RIGHT_THIRD,
            RIGHT_HALF,
            RIGHT_TWO_THIRDS,
            RIGHT_TWO_THIRDS,
            bottom(RIGHT_TWO_THIRDS),
        ],
    ),
    (
        "40",
        "← ← → →",
        &[LEFT_THIRD, LEFT_HALF, RIGHT_HALF, RIGHT_TWO_THIRDS],
    ),
    (
        "42",
        "→ → ↑ Enter Enter ←",
        &[
            RIGHT_THIRD,
            RIGHT_HALF,
            top(RIGHT_HALF),
            FULL,
            top(RIGHT_HALF),
            LEFT_THIRD,
        ],
    ),
    // Sección 5: fuera de la celda y vertical repetida.
    (
        "5 a",
        "← ↑ ←",
        &[LEFT_THIRD, top(LEFT_THIRD), top(LEFT_THIRD)],
    ),
    ("5 b", "↑ ← ←", &[top(FULL), top(LEFT_HALF), top(LEFT_HALF)]),
    (
        "5 c",
        "↑ ← ↓ ↓ →",
        &[
            top(FULL),
            top(LEFT_HALF),
            bottom(LEFT_HALF),
            bottom(LEFT_HALF),
            bottom(RIGHT_HALF),
        ],
    ),
];

#[test]
fn secuencias_con_pausas_de_200_ms() {
    for (id, keys, expected) in SEQUENCES {
        assert_eq!(bench().run(keys), *expected, "caso {id}: {keys}");
    }
}

#[test]
fn caso_09_y_10_la_pausa_larga_empieza_de_nuevo() {
    let mut test = bench();
    test.run("→");
    assert_eq!(test.wait(1100).end("←"), LEFT_THIRD);

    let mut test = bench();
    test.run("→");
    assert_eq!(test.wait(1100).end("→"), RIGHT_THIRD);
}

#[test]
fn caso_11_al_vencer_el_plazo_la_ventana_no_se_mueve() {
    let mut test = bench();
    assert_eq!(test.end("→ ← ↑"), top(CENTER_THIRD));
    test.wait(1500);
    assert_eq!(test.frame(), top(CENTER_THIRD));
}

#[test]
fn caso_13_cada_pulsacion_renueva_el_plazo() {
    let mut test = bench_with(500, vec![Window::new(FREE)]);
    test.pause = Duration::from_millis(400);
    assert_eq!(test.end("→ ← ↑"), top(CENTER_THIRD));
}

#[test]
fn caso_14_y_15_el_limite_exacto_reinicia() {
    for (timeout, pause, expected) in [
        (500, 499, CENTER_THIRD),
        (500, 500, LEFT_THIRD),
        (500, 501, LEFT_THIRD),
        (637, 636, CENTER_THIRD),
        (637, 637, LEFT_THIRD),
    ] {
        let mut test = bench_with(timeout, vec![Window::new(FREE)]);
        test.pause = Duration::from_millis(pause);
        assert_eq!(test.end("→ ←"), expected, "T = {timeout}, pausa = {pause}");
    }
}

#[test]
fn caso_17_y_47_cambiar_de_ventana_cierra_la_secuencia() {
    let windows = vec![Window::new(FREE), Window::new(FREE)];

    let mut test = bench_with(1000, windows.clone());
    test.run("→");
    assert_eq!(test.activate(1).wait(200).end("←"), LEFT_THIRD);
    assert_eq!(test.desktop.windows[0].frame, RIGHT_THIRD);
    // Volver a la primera tampoco recupera su secuencia.
    assert_eq!(test.activate(0).wait(200).end("←"), LEFT_THIRD);

    // Ni siquiera si no se pulsó nada en la otra.
    let mut test = bench_with(1000, windows);
    test.run("→");
    test.activate(1).wait(100).activate(0).wait(100);
    assert_eq!(test.end("←"), LEFT_THIRD);
}

/// La tecla puede llegar antes que el aviso de que cambió la ventana activa.
#[test]
fn caso_17_sin_aviso_previo_del_sistema() {
    let mut test = bench_with(1000, vec![Window::new(FREE), Window::new(RIGHT_THIRD)]);
    test.run("→");
    test.active = 1;
    assert_eq!(test.wait(200).end("←"), LEFT_THIRD);
    assert_eq!(test.desktop.windows[0].frame, RIGHT_THIRD);
}

#[test]
fn que_el_sistema_repita_el_aviso_de_la_misma_ventana_no_corta_la_secuencia() {
    let mut test = bench();
    test.run("→");
    assert_eq!(test.activate(0).wait(200).end("←"), CENTER_THIRD);
}

#[test]
fn caso_22_y_41_las_ventanas_vecinas_comparten_borde() {
    let mut test = bench_with(1000, vec![Window::new(FREE); 3]);
    let left = test.end("←");
    let center = test.activate(1).end("← →");
    let right = test.activate(2).end("→");
    assert_eq!(left.right(), center.x);
    assert_eq!(center.right(), right.x);
    assert_eq!(left.width + center.width + right.width, 3440);

    let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
    let wide = test.end("→ → →");
    let narrow = test.activate(1).end("←");
    assert_eq!((wide.width, narrow.width), (2293, 1147));
    assert_eq!(narrow.right(), wide.x);
}

#[test]
fn caso_24_32_y_36_la_grilla_se_olvida_con_el_plazo() {
    let mut test = bench();
    test.run("→");
    assert_eq!(test.wait(1100).end("↑"), top(FULL));

    let mut test = bench();
    test.run("← ←");
    assert_eq!(test.wait(1100).end("→"), RIGHT_THIRD);

    let mut test = bench();
    test.run("↑");
    assert_eq!(test.wait(1100).end("→ ↑"), top(RIGHT_THIRD));
}

#[test]
fn caso_27_recorrido_de_las_seis_celdas() {
    let mut test = bench_with(500, vec![Window::new(FREE)]);
    test.pause = Duration::from_millis(300);
    let start = test.desktop.clock;
    assert_eq!(
        test.run("← ↑ ↓ → → ↑ ← ←"),
        [
            LEFT_THIRD,
            top(LEFT_THIRD),
            bottom(LEFT_THIRD),
            bottom(CENTER_THIRD),
            bottom(RIGHT_THIRD),
            top(RIGHT_THIRD),
            top(CENTER_THIRD),
            top(LEFT_THIRD),
        ]
    );
    assert_eq!(test.desktop.clock - start, Duration::from_millis(2100));
}

#[test]
fn caso_43_enter_deshace_una_maximizacion_hecha_por_otros_medios() {
    let mut test = bench();
    test.desktop.maximize(0);
    assert_eq!(test.end("Enter"), FREE);
}

/// En macOS, y en Windows con las ventanas sin botón de maximizar, el tamaño
/// anterior lo recuerda el propio gestor.
#[test]
fn caso_42_sin_maximizacion_nativa() {
    let window = Window {
        can_maximize: false,
        ..Window::new(FREE)
    };
    let mut test = bench_with(1000, vec![window]);
    assert_eq!(
        test.run("Enter Enter Enter Enter"),
        [FULL, FREE, FULL, FREE]
    );

    // Si entre medias cambió de tamaño, Enter vuelve a maximizar.
    test.run("Enter");
    test.desktop.windows[0].frame = LEFT_HALF;
    assert_eq!(test.run("Enter Enter"), [FULL, LEFT_HALF]);

    // Una ventana que asomaba fuera de la pantalla vuelve justo a donde estaba.
    let outside = Rect::new(-300, 200, 900, 700);
    test.desktop.windows[0].frame = outside;
    assert_eq!(test.run("Enter Enter"), [FULL, outside]);
}

#[test]
fn caso_44_un_tamano_minimo_no_interrumpe_la_secuencia() {
    let window = Window {
        min: (1300, 900),
        ..Window::new(FREE)
    };
    let mut test = bench_with(1000, vec![window]);
    assert_eq!(
        test.run("→ ← ↑ ↓ ← →"),
        [
            Rect::new(2140, 0, 1300, 1440),
            Rect::new(1070, 0, 1300, 1440),
            Rect::new(1070, 0, 1300, 900),
            Rect::new(1070, 540, 1300, 900),
            Rect::new(0, 540, 1300, 900),
            Rect::new(1070, 540, 1300, 900),
        ]
    );
}

#[test]
fn caso_45_una_terminal_ajustada_por_celdas_no_interrumpe_la_secuencia() {
    let window = Window {
        cell: (19, 41),
        ..Window::new(FREE)
    };
    let mut test = bench_with(1000, vec![window]);
    let frames = test.run("→ ← ←");
    for (frame, zone) in frames.iter().zip([RIGHT_THIRD, CENTER_THIRD, LEFT_THIRD]) {
        assert!(zone.width - frame.width < 19 && zone.height - frame.height < 41);
        assert!(frame.x >= zone.x && frame.right() <= zone.right());
    }
    assert_eq!(frames[0].right(), 3440);
    assert_eq!(frames[2].x, 0);
}

/// La terminal que se ajusta tarde, cuando el gestor ya leyó su tamaño.
#[test]
fn un_ajuste_tardio_de_la_propia_ventana_no_corta_la_secuencia() {
    let mut test = bench();
    test.run("→");
    test.desktop.windows[0].frame = Rect::new(2293, 0, 1140, 1410);
    assert_eq!(test.wait(200).end("←"), CENTER_THIRD);
}

#[test]
fn una_ventana_de_tamano_fijo_solo_se_mueve() {
    let window = Window {
        resizable: false,
        ..Window::new(FREE)
    };
    let mut test = bench_with(1000, vec![window]);
    assert_eq!(
        test.run("→ ← ↓"),
        [
            Rect::new(2540, 0, 900, 700),
            Rect::new(1270, 0, 900, 700),
            Rect::new(1270, 740, 900, 700),
        ]
    );
}

#[test]
fn caso_46_la_ventana_nunca_sale_de_su_monitor() {
    let area = Rect::new(-1920, 31, 1920, 1009);
    for (mode, first) in [
        (GridMode::Auto, Rect::new(-960, 31, 960, 1009)),
        (GridMode::Ultrawide, Rect::new(-640, 31, 640, 1009)),
    ] {
        let mut test = bench();
        test.engine.set_grid_mode(mode);
        test.desktop.monitors.push(Monitor {
            id: 2,
            bounds: Rect::new(-1920, 0, 1920, 1080),
            area,
        });
        for start in [
            Rect::new(-1500, 200, 800, 600),
            // Entre los dos, con la mayor parte en el segundo.
            Rect::new(-700, 200, 1000, 600),
        ] {
            test.desktop.windows[0].frame = start;
            let frames = test.wait(5000).run("→ ← ← ← ← → ↓ Enter");
            assert_eq!(frames[0], first);
            for frame in &frames {
                assert!(
                    frame.x >= area.x
                        && frame.right() <= area.right()
                        && frame.y >= area.y
                        && frame.bottom() <= area.bottom(),
                    "{frame:?} se sale del segundo monitor"
                );
            }
            test.run("Enter");
        }
    }
}

#[test]
fn caso_48_mover_la_ventana_a_mano_cierra_la_secuencia() {
    // El sistema avisa de los arrastres, aunque sean de pocos píxeles.
    let mut test = bench();
    test.run("→");
    test.engine.window_moved_by_user(0);
    assert_eq!(test.wait(200).end("←"), LEFT_THIRD);

    // Y sin aviso (Windows + flecha, el botón de maximizar) se nota el cambio.
    let mut test = bench();
    test.run("→");
    test.desktop.windows[0].frame = FREE;
    assert_eq!(test.wait(200).end("←"), LEFT_THIRD);

    let mut test = bench();
    test.run("→");
    test.desktop.maximize(0);
    assert_eq!(test.wait(200).end("←"), LEFT_THIRD);
}

#[test]
fn cambiar_el_area_util_o_de_monitor_cierra_la_secuencia() {
    let mut test = bench();
    test.run("→");
    test.desktop.monitors[0].area = Rect::new(0, 0, 3440, 1392);
    assert_eq!(test.wait(200).end("←"), Rect::new(0, 0, 1147, 1392));
}

#[test]
fn cambiar_el_tiempo_cierra_la_secuencia() {
    let mut test = bench();
    test.run("→");
    test.engine.set_timeout(Duration::from_millis(2000));
    assert_eq!(test.wait(200).end("←"), LEFT_THIRD);
    // Y se aplica sin reiniciar.
    assert_eq!(test.wait(1900).end("→"), CENTER_THIRD);
}

#[test]
fn una_ventana_que_no_se_puede_gestionar_no_se_toca() {
    let mut test = bench_with(1000, vec![Window::new(FREE), Window::new(FREE)]);
    test.desktop.windows[1].manageable = false;
    test.run("→");
    assert_eq!(test.activate(1).end("← Enter"), FREE);
    assert_eq!(test.last, Some(Outcome::Ignored));
    assert_eq!(test.desktop.windows[0].frame, RIGHT_THIRD);

    // Sin ventana activa tampoco se actúa sobre la anterior.
    let press = Press {
        action: Action::Left,
        at: test.desktop.clock,
        window: None,
    };
    let outcome = test.engine.press(&mut test.desktop, press);
    assert_eq!(outcome, Outcome::Ignored);
    assert_eq!(test.desktop.windows[0].frame, RIGHT_THIRD);
}

#[test]
fn sin_permiso_se_descarta_la_secuencia() {
    let mut test = bench();
    test.run("→");
    test.desktop.windows[0].denies = true;
    assert_eq!(test.wait(200).end("←"), RIGHT_THIRD);
    assert_eq!(test.last, Some(Outcome::Refused(Refusal::AccessDenied)));
    // La siguiente no continúa desde un destino que nunca se alcanzó.
    test.desktop.windows[0].denies = false;
    assert_eq!(test.wait(200).end("←"), LEFT_THIRD);
}

/// Una aplicación ocupada no se mueve todavía, pero la secuencia sigue y al final
/// solo cuenta el último destino.
#[test]
fn una_aplicacion_ocupada_acaba_en_el_ultimo_destino() {
    let mut test = bench();
    test.desktop.windows[0].busy = true;
    assert_eq!(test.run("→ ← ↑"), [FREE; 3]);
    test.engine.advance(&mut test.desktop);
    assert_eq!(test.frame(), FREE);
    assert_eq!(test.engine.work(), Work::Waiting);

    test.desktop.windows[0].busy = false;
    test.engine.advance(&mut test.desktop);
    assert_eq!(test.frame(), top(CENTER_THIRD));
    assert_eq!(test.engine.work(), Work::None);
    // La secuencia continúa después de ponerse al día.
    assert_eq!(test.wait(200).end("→"), top(RIGHT_THIRD));
}

/// Si la aplicación se recupera entre dos teclas, un cambio antiguo no puede llegar
/// después y deshacer el último.
#[test]
fn un_cambio_pendiente_no_pisa_a_uno_posterior() {
    let mut test = bench();
    test.desktop.windows[0].busy = true;
    test.run("→ ←");
    test.desktop.windows[0].busy = false;
    assert_eq!(test.wait(200).end("↑"), top(CENTER_THIRD));
    assert_eq!(test.engine.work(), Work::None);
    test.engine.advance(&mut test.desktop);
    assert_eq!(test.frame(), top(CENTER_THIRD));
}

/// Con la aplicación ocupada, cada Enter cuenta: el segundo deshace al primero aunque
/// este aún no se haya aplicado.
#[test]
fn enter_en_una_aplicacion_ocupada() {
    for (keys, expected) in [
        ("Enter", FULL),
        ("Enter Enter", FREE),
        ("→ Enter", FULL),
        ("→ Enter Enter", RIGHT_THIRD),
        ("→ Enter Enter Enter", FULL),
        ("Enter ←", LEFT_THIRD),
    ] {
        for can_maximize in [true, false] {
            let window = Window {
                busy: true,
                can_maximize,
                ..Window::new(FREE)
            };
            let mut test = bench_with(1000, vec![window]);
            test.run(keys);
            test.desktop.windows[0].busy = false;
            test.engine.advance(&mut test.desktop);
            assert_eq!(test.frame(), expected, "{keys}, nativa: {can_maximize}");
        }
    }

    // Lo mismo con una que ya estaba maximizada.
    for (keys, expected) in [
        ("Enter Enter", FULL),
        ("→ Enter", FULL),
        ("Enter →", RIGHT_THIRD),
    ] {
        let mut test = bench();
        test.desktop.maximize(0);
        test.desktop.windows[0].busy = true;
        test.run(keys);
        test.desktop.windows[0].busy = false;
        test.engine.advance(&mut test.desktop);
        assert_eq!(test.frame(), expected, "maximizada, {keys}");
    }
}

#[test]
fn un_cambio_pendiente_se_abandona_si_ya_no_procede() {
    // El usuario la movió a mano.
    let mut test = bench();
    test.desktop.windows[0].busy = true;
    test.run("→");
    test.engine.window_moved_by_user(0);
    assert_eq!(test.engine.work(), Work::None);

    // La aplicación no se recupera nunca.
    test.run("→");
    for _ in 0..1000 {
        test.engine.advance(&mut test.desktop);
    }
    assert_eq!(test.engine.work(), Work::None);

    // Pasar a otra ventana no lo cancela.
    let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
    test.desktop.windows[0].busy = true;
    test.run("→");
    test.activate(1).run("←");
    test.desktop.windows[0].busy = false;
    test.engine.advance(&mut test.desktop);
    assert_eq!(test.desktop.windows[0].frame, RIGHT_THIRD);
    assert_eq!(test.desktop.windows[1].frame, LEFT_THIRD);
}

/// Lo que tarde el sistema en mover una ventana no cambia el gesto: cuentan los
/// instantes de las teclas, aunque se procesen tarde y seguidas.
#[test]
fn cuentan_los_instantes_de_las_teclas() {
    let mut test = bench();
    for (at, action) in [(0, Action::Right), (900, Action::Left), (1800, Action::Up)] {
        let press = Press {
            action,
            at: Duration::from_millis(at),
            window: Some(0),
        };
        test.engine.press(&mut test.desktop, press);
    }
    assert_eq!(test.frame(), top(CENTER_THIRD));
}

/// La animación es solo el recorrido: se acaba en los mismos sitios con ella y sin
/// ella, también si las teclas llegan cuando la ventana aún va de camino.
#[test]
fn la_animacion_no_cambia_ningun_resultado() {
    for (id, keys, expected) in SEQUENCES {
        let mut test = animated_with(Window::new(FREE));
        assert_eq!(test.run(keys), *expected, "caso {id}: {keys}");
        for pause in [0, 5, 20, 60, 100, 125] {
            let mut test = animated_with(Window::new(FREE));
            assert_eq!(
                test.hurry(keys, pause),
                *expected.last().unwrap(),
                "caso {id}: {keys}, cada {pause} ms"
            );
        }
    }
}

#[test]
fn la_ventana_se_mueve_poco_a_poco_y_la_siguiente_tecla_no_espera() {
    let mut test = animated_with(Window::new(FREE));
    test.press("→");
    let start = test.desktop.clock;
    // Con la propia tecla ya empezó a moverse.
    assert!(test.frame().x > FREE.x && test.frame().x < RIGHT_THIRD.x);
    assert_eq!(test.settle(), RIGHT_THIRD);
    assert!(test.desktop.clock - start < Duration::from_millis(150));
    let path = test.take_path();
    assert!(path.len() > 15, "solo {} fotogramas", path.len());
    assert!(path.windows(2).all(|pair| pair[0].x <= pair[1].x));

    // Otra tecla a mitad de camino la desvía desde donde está, sin volver atrás.
    test.press("←");
    test.wait(40);
    let halfway = test.frame();
    assert!(halfway.x > CENTER_THIRD.x && halfway.x < RIGHT_THIRD.x);
    test.take_path();
    test.press("←");
    assert!(test.frame().x < halfway.x);
    assert_eq!(test.settle(), LEFT_THIRD);
    assert!(test.take_path().iter().all(|frame| frame.x <= halfway.x));
}

/// La entrada y la salida de maximizada ya las anima el propio sistema.
#[test]
fn no_se_anima_lo_que_ya_anima_el_sistema() {
    let mut test = animated_with(Window::new(FREE));
    for (key, expected) in [
        ("Enter", FULL),
        ("→", RIGHT_THIRD),
        ("Enter", FULL),
        ("Enter", RIGHT_THIRD),
    ] {
        test.wait(2000);
        test.press(key);
        assert_eq!(test.engine.work(), Work::None, "{key}");
        assert_eq!(test.frame(), expected);
    }
}

/// Deshacer una maximización pedida a mitad de camino devuelve la ventana a su
/// destino, no al punto por el que pasaba.
#[test]
fn enter_a_mitad_de_camino() {
    for can_maximize in [true, false] {
        for pause in [0, 5, 30, 90, 200] {
            let window = Window {
                can_maximize,
                ..Window::new(FREE)
            };
            for (keys, expected) in [
                ("→ Enter", FULL),
                ("→ Enter Enter", RIGHT_THIRD),
                ("→ ← ↑ Enter Enter", top(CENTER_THIRD)),
                ("Enter Enter", FREE),
                ("Enter Enter Enter", FULL),
            ] {
                assert_eq!(
                    animated_with(window).hurry(keys, pause),
                    expected,
                    "{keys}, cada {pause} ms, nativa: {can_maximize}"
                );
            }
        }
    }
}

/// Las que tardan en redibujarse irían a tirones si cambiaran de tamaño en cada
/// fotograma: se deslizan con el que tienen y lo cambian una vez, al llegar.
#[test]
fn una_ventana_pesada_cambia_de_tamano_una_sola_vez() {
    let resizes = |path: &[Rect]| {
        path.windows(2)
            .filter(|pair| pair[0].size() != pair[1].size())
            .count()
    };
    let window = Window {
        cost: Duration::from_millis(80),
        ..Window::new(FREE)
    };
    let mut test = animated_with(window);
    // La primera vez aún no se sabe.
    let mut path = vec![test.frame()];
    test.run("→");
    path.extend(test.take_path());
    assert!(resizes(&path) <= 2, "{path:?}");
    // A partir de ahí, sí.
    for (key, expected) in [
        ("←", CENTER_THIRD),
        ("↑", top(CENTER_THIRD)),
        ("→", top(RIGHT_THIRD)),
    ] {
        let mut path = vec![test.frame()];
        assert_eq!(test.wait(200).run(key), [expected]);
        path.extend(test.take_path());
        assert!(resizes(&path) <= 1, "{key}: {path:?}");
    }

    // Un tropiezo aislado no la deja marcada para siempre.
    test.desktop.windows[0].cost = Duration::ZERO;
    test.wait(2000).run("→ ← → ← →");
    let mut path = vec![test.frame()];
    test.take_path();
    test.wait(2000).run("↑");
    path.extend(test.take_path());
    assert!(resizes(&path) > 10, "{path:?}");
}

#[test]
fn una_ventana_en_movimiento_se_puede_coger_con_el_raton() {
    let mut test = animated_with(Window::new(FREE));
    test.press("→");
    test.wait(30);
    let grabbed = test.frame();
    test.engine.window_moved_by_user(0);
    assert_eq!(test.engine.work(), Work::None);
    assert_eq!(test.wait(500).frame(), grabbed);
}

#[test]
fn si_la_aplicacion_se_atasca_a_mitad_de_camino_llega_despues() {
    let mut test = animated_with(Window::new(FREE));
    test.press("→");
    test.wait(30);
    test.desktop.windows[0].busy = true;
    test.wait(12);
    assert_eq!(test.engine.work(), Work::Waiting);
    test.press("←");
    test.wait(400);
    test.desktop.windows[0].busy = false;
    test.engine.advance(&mut test.desktop);
    assert_eq!(test.settle(), CENTER_THIRD);
}

#[test]
fn si_la_ventana_se_cierra_a_mitad_de_camino_no_queda_nada_pendiente() {
    let mut test = animated_with(Window::new(FREE));
    test.press("→");
    test.desktop.windows[0].denies = true;
    test.wait(12);
    assert_eq!(test.engine.work(), Work::None);
    // La siguiente tecla no continúa desde un destino que nunca se alcanzó.
    test.desktop.windows[0].denies = false;
    assert_eq!(test.wait(100).end("←"), LEFT_THIRD);
}

/// Al terminar el recorrido se sabe dónde quedó de verdad la ventana, igual que sin
/// animación.
#[test]
fn despues_de_la_animacion_se_recuerda_donde_quedo() {
    // La movió otro programa, sin aviso.
    let mut test = animated_with(Window::new(FREE));
    test.run("→");
    test.desktop.windows[0].frame = FREE;
    assert_eq!(test.wait(100).end("←"), LEFT_THIRD);

    // No puede llenar la pantalla, y aun así el segundo Enter la devuelve a su sitio.
    let mut test = animated_with(Window {
        resizable: false,
        can_maximize: false,
        ..Window::new(FREE)
    });
    assert_eq!(
        test.run("Enter Enter"),
        [Rect::new(1270, 0, 900, 700), FREE]
    );
}

/// Preguntar a una aplicación ocupada lleva tiempo: mientras otra se mueve, no toca.
#[test]
fn una_aplicacion_ocupada_no_entrecorta_a_las_demas() {
    let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
    test.engine.set_animated(true);
    test.desktop.windows[1].busy = true;
    test.activate(1).press("→");
    test.activate(0).press("←");
    test.desktop.requests.clear();
    assert_eq!(test.settle(), LEFT_THIRD);
    assert!(test.desktop.requests.iter().all(|request| request.0 == 0));
    test.desktop.windows[1].busy = false;
    test.engine.advance(&mut test.desktop);
    test.settle();
    assert_eq!(test.desktop.windows[1].frame, RIGHT_THIRD);
}

// El octante (sección 3): con una ventana en la mitad, las demás se reparten en cuartos.

/// Tres ventanas. La primera ocupa ya la mitad izquierda, y la segunda está activa.
fn beside_left_half() -> Bench {
    let mut test = bench_with(1000, vec![Window::new(FREE); 3]);
    assert_eq!(test.end("← ←"), LEFT_HALF);
    test.activate(1);
    test
}

/// Secuencias con otra ventana en la mitad izquierda.
const OCTANT_SEQUENCES: &[(&str, &str, &[Rect])] = &[
    ("55 b", "→", &[RIGHT_QUARTER]),
    ("55 c", "→ ←", &[RIGHT_QUARTER, MID_RIGHT_QUARTER]),
    ("56 a", "→ ↑", &[RIGHT_QUARTER, top(RIGHT_QUARTER)]),
    (
        "56 b",
        "→ ← ↓",
        &[RIGHT_QUARTER, MID_RIGHT_QUARTER, bottom(MID_RIGHT_QUARTER)],
    ),
    (
        "57",
        "← ↑ ↓ → → → ↑ ← ← ←",
        &[
            LEFT_QUARTER,
            top(LEFT_QUARTER),
            bottom(LEFT_QUARTER),
            bottom(MID_LEFT_QUARTER),
            bottom(MID_RIGHT_QUARTER),
            bottom(RIGHT_QUARTER),
            top(RIGHT_QUARTER),
            top(MID_RIGHT_QUARTER),
            top(MID_LEFT_QUARTER),
            top(LEFT_QUARTER),
        ],
    ),
    (
        "58 a",
        "→ → → →",
        &[
            RIGHT_QUARTER,
            RIGHT_HALF,
            RIGHT_TWO_THIRDS,
            RIGHT_TWO_THIRDS,
        ],
    ),
    ("58 b", "← ← →", &[LEFT_QUARTER, LEFT_HALF, RIGHT_HALF]),
    (
        "58 c",
        "→ → ↑ ←",
        &[RIGHT_QUARTER, RIGHT_HALF, top(RIGHT_HALF), top(LEFT_HALF)],
    ),
    // Fuera de la cuadrícula no pasa nada, y a media altura el ancho no crece.
    (
        "58 d",
        "→ ↓ → ↓",
        &[
            RIGHT_QUARTER,
            bottom(RIGHT_QUARTER),
            bottom(RIGHT_QUARTER),
            bottom(RIGHT_QUARTER),
        ],
    ),
    // Empezar en vertical da lo mismo que siempre.
    ("59 a", "↑ →", &[top(FULL), top(RIGHT_HALF)]),
    (
        "59 b",
        "↓ ← ←",
        &[bottom(FULL), bottom(LEFT_HALF), bottom(LEFT_HALF)],
    ),
    ("59 c", "Enter →", &[FULL, RIGHT_QUARTER]),
];

#[test]
fn casos_55_a_59_secuencias_junto_a_una_mitad() {
    for (id, keys, expected) in OCTANT_SEQUENCES {
        assert_eq!(beside_left_half().run(keys), *expected, "caso {id}: {keys}");
        for pause in [0, 20, 100] {
            let mut test = beside_left_half();
            test.engine.set_animated(true);
            assert_eq!(
                test.hurry(keys, pause),
                *expected.last().unwrap(),
                "caso {id}: {keys}, animada, cada {pause} ms"
            );
        }
    }
}

/// Lo que motivó el octante: una ventana en la mitad y dos en un cuarto cada una.
#[test]
fn caso_55_una_mitad_y_dos_cuartos() {
    for (half, near, far) in [("← ←", "→ ←", "→"), ("→ →", "← →", "←")] {
        let mut test = bench_with(1000, vec![Window::new(FREE); 3]);
        let mut frames = [
            test.end(half),
            test.activate(1).end(near),
            test.activate(2).end(far),
        ];
        assert_eq!(frames.map(|frame| frame.width), [1720, 860, 860]);
        frames.sort_by_key(|frame| frame.x);
        let mut edge = 0;
        for frame in frames {
            assert_eq!((frame.x, frame.height), (edge, 1440), "{half}: {frames:?}");
            edge = frame.right();
        }
        assert_eq!(edge, 3440);
    }
}

/// También con la mitad partida: la ventana de media altura ocupa media pantalla de
/// ancho, y a su lado caben los mismos cuartos.
#[test]
fn caso_60_un_cuadrante_tambien_activa_el_octante() {
    for keys in ["↑ ←", "← ← ↓", "→ → ↑", "↓ →"] {
        let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
        test.run(keys);
        assert_eq!(test.activate(1).end("→"), RIGHT_QUARTER, "{keys}");
    }
    // Las demás posiciones, no.
    for keys in ["←", "→ ←", "← ← ←", "↑", "Enter", "← ← ← ↑", "← ← Enter"]
    {
        let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
        test.run(keys);
        // Que no tape a la primera, para que solo cuente dónde está.
        test.desktop.windows[1].frame = Rect::new(0, 0, 1, 1);
        assert_eq!(test.activate(1).end("→"), RIGHT_THIRD, "{keys}");
    }
}

/// El octante dura lo que dure la mitad en su sitio, no el tiempo entre pulsaciones.
#[test]
fn caso_61_el_octante_no_caduca() {
    let mut test = beside_left_half();
    assert_eq!(test.wait(3_600_000).end("→"), RIGHT_QUARTER);
    assert_eq!(
        test.wait(3_600_000).activate(2).end("→ ←"),
        MID_RIGHT_QUARTER
    );
    // Y sirve para recolocar las mismas.
    assert_eq!(
        test.wait(5000).activate(1).end("→ ← ↑"),
        top(MID_RIGHT_QUARTER)
    );
    assert_eq!(test.wait(5000).activate(2).end("→ ↑"), top(RIGHT_QUARTER));
}

/// A la ventana que ocupa la mitad no le cambia nada: sus secuencias siguen siendo
/// las de siempre. Es el camino de vuelta a los tercios.
#[test]
fn caso_62_la_que_ocupa_la_mitad_empieza_por_un_tercio() {
    let mut test = beside_left_half();
    test.run("→");
    assert_eq!(
        test.activate(0).wait(5000).run("← → →"),
        [LEFT_THIRD, CENTER_THIRD, RIGHT_THIRD]
    );
    // Ya no queda ninguna mitad, y las demás vuelven a los tercios.
    assert_eq!(test.activate(1).end("←"), LEFT_THIRD);

    // Con dos mitades, cada una es la que activa el octante de la otra.
    let mut test = beside_left_half();
    assert_eq!(test.end("→ →"), RIGHT_HALF);
    assert_eq!(test.activate(0).wait(5000).end("←"), LEFT_QUARTER);
    assert_eq!(test.activate(1).wait(5000).end("→"), RIGHT_THIRD);
}

#[test]
fn caso_63_el_octante_termina_cuando_la_mitad_deja_su_sitio() {
    type Change = fn(&mut Window);
    let ways: [(&str, Change); 4] = [
        ("cerrada o minimizada", |window| window.manageable = false),
        ("movida", |window| window.frame.x += 200),
        ("redimensionada", |window| window.frame.width += 200),
        ("maximizada", |window| {
            window.frame = FULL;
            window.maximized = true;
        }),
    ];
    for (name, change) in ways {
        let mut test = beside_left_half();
        let before = test.desktop.windows[0];
        change(&mut test.desktop.windows[0]);
        assert_eq!(test.end("→"), RIGHT_THIRD, "{name}");
        // Al volver a su sitio, vuelve el octante.
        test.desktop.windows[0] = before;
        assert_eq!(test.wait(5000).end("→"), RIGHT_QUARTER, "{name}, de vuelta");
    }

    // Ajustarse unos píxeles, como hacen las terminales, no es moverse.
    let mut test = beside_left_half();
    test.desktop.windows[0].frame = Rect::new(0, 0, 1710, 1405);
    assert_eq!(test.end("→"), RIGHT_QUARTER);
}

/// Una mitad que no se ve no puede decidir nada: parecería que el programa falla.
#[test]
fn caso_64_una_mitad_tapada_no_cuenta() {
    // La tercera está maximizada encima de la primera.
    let mut test = beside_left_half();
    test.activate(2).run("Enter");
    test.desktop.windows[1].frame = FREE;
    assert_eq!(test.activate(1).end("→"), RIGHT_THIRD);
    // Si se aparta, vuelve a verse.
    test.activate(2).run("→");
    assert_eq!(test.activate(1).wait(5000).end("→"), RIGHT_QUARTER);

    // La que se va a mover no cuenta, aunque la tape entera.
    let mut test = beside_left_half();
    test.run("Enter");
    assert_eq!(test.wait(5000).end("→"), RIGHT_QUARTER);

    // Una ventana suelta encima deja ver lo suficiente. Una rendija, no.
    for (width, expected) in [
        (900, RIGHT_QUARTER),
        (1540, RIGHT_QUARTER),
        (1560, RIGHT_THIRD),
    ] {
        let mut test = beside_left_half();
        test.activate(2).activate(1);
        test.desktop.windows[2].frame = Rect::new(0, 0, width, 1440);
        assert_eq!(test.end("→"), expected, "tapada con {width} de 1720");
    }
}

#[test]
fn caso_65_cada_monitor_tiene_su_octante() {
    let other = Rect::new(3440, 0, 3440, 1440);
    let mut test = beside_left_half();
    test.desktop.monitors.push(Monitor {
        id: 2,
        bounds: other,
        area: other,
    });
    test.desktop.windows[1].frame = Rect::new(4000, 200, 900, 700);
    assert_eq!(test.end("←"), Rect::new(3440, 0, 1147, 1440));
    // Y la mitad de este no influye en el primero.
    test.wait(5000).run("← ←");
    test.activate(0).run("←");
    assert_eq!(test.activate(2).end("←"), LEFT_THIRD);
}

/// La mitad puede estar aún de camino, o esperando a que responda su aplicación.
#[test]
fn caso_66_la_mitad_cuenta_desde_que_se_pide() {
    let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
    test.engine.set_animated(true);
    test.press("←");
    test.press("←");
    test.activate(1).press("→");
    assert_eq!(test.settle(), RIGHT_QUARTER);
    assert_eq!(test.desktop.windows[0].frame, LEFT_HALF);

    let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
    test.desktop.windows[0].busy = true;
    test.run("← ←");
    assert_eq!(test.activate(1).end("→"), RIGHT_QUARTER);
    // Si no llegó a responder, la mitad nunca existió.
    for _ in 0..1000 {
        test.engine.advance(&mut test.desktop);
    }
    assert_eq!(test.wait(5000).end("→"), RIGHT_THIRD);

    // Lo mismo si se cierra o se coge con el ratón a mitad de camino.
    for by_hand in [true, false] {
        let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
        test.engine.set_animated(true);
        test.press("←");
        test.press("←");
        test.wait(12);
        if by_hand {
            test.engine.window_moved_by_user(0);
        } else {
            test.desktop.windows[0].denies = true;
            test.wait(12);
        }
        assert_ne!(test.frame(), LEFT_HALF);
        assert_eq!(test.activate(1).end("→"), RIGHT_THIRD, "a mano: {by_hand}");
    }
}

/// Una secuencia empezada no cambia de cuadrícula, aunque la mitad desaparezca.
#[test]
fn caso_67_la_cuadricula_se_elige_al_empezar() {
    let mut test = beside_left_half();
    test.run("→");
    test.desktop.windows[0].manageable = false;
    assert_eq!(
        test.wait(200).run("← ← ←"),
        [MID_RIGHT_QUARTER, MID_LEFT_QUARTER, LEFT_QUARTER]
    );
}

// La cuadrícula de 2 × 2 (sección 3): la de los monitores que no son ultrawide.

/// Secuencias en un monitor en el que solo se usa la de 2 × 2.
const QUADRANT_SEQUENCES: &[(&str, &str, &[Rect])] = &[
    ("68 a", "←", &[LEFT_HALF]),
    ("68 b", "→ → →", &[RIGHT_HALF; 3]),
    ("68 c", "← → →", &[LEFT_HALF, RIGHT_HALF, RIGHT_HALF]),
    ("69 a", "← ↑", &[LEFT_HALF, top(LEFT_HALF)]),
    ("69 b", "→ ↓", &[RIGHT_HALF, bottom(RIGHT_HALF)]),
    (
        "69 c",
        "← ↑ → ↓ ←",
        &[
            LEFT_HALF,
            top(LEFT_HALF),
            top(RIGHT_HALF),
            bottom(RIGHT_HALF),
            bottom(LEFT_HALF),
        ],
    ),
    ("69 d", "↑ →", &[top(FULL), top(RIGHT_HALF)]),
    ("69 e", "↓", &[bottom(FULL)]),
    (
        "69 f",
        "→ ↑ Enter Enter ←",
        &[
            RIGHT_HALF,
            top(RIGHT_HALF),
            FULL,
            top(RIGHT_HALF),
            LEFT_HALF,
        ],
    ),
];

#[test]
fn casos_68_y_69_solo_con_la_cuadricula_de_2_por_2() {
    for (id, keys, expected) in QUADRANT_SEQUENCES {
        // Con otra ventana en la mitad tampoco aparecen los cuartos de ancho.
        for beside_half in [false, true] {
            let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
            test.engine.set_grid_mode(GridMode::Quadrants);
            if beside_half {
                test.run("←");
                test.activate(1);
            }
            assert_eq!(test.run(keys), *expected, "caso {id}: {keys}");
        }
    }
}

/// Sin tocar Ajustes, cada monitor usa lo que le conviene.
#[test]
fn caso_70_en_automatico_decide_el_monitor() {
    let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
    test.desktop.monitors.push(Monitor {
        id: 2,
        bounds: Rect::new(3440, 0, 1920, 1080),
        area: Rect::new(3440, 0, 1920, 1040),
    });
    test.desktop.windows[1].frame = Rect::new(3600, 100, 800, 600);
    assert_eq!(test.run("← ←"), [LEFT_THIRD, LEFT_HALF]);
    assert_eq!(
        test.activate(1).run("← ← ↑ →"),
        [
            Rect::new(3440, 0, 960, 1040),
            Rect::new(3440, 0, 960, 1040),
            Rect::new(3440, 0, 960, 520),
            Rect::new(4400, 0, 960, 520),
        ]
    );
}

#[test]
fn caso_71_se_puede_elegir_en_ajustes() {
    // En un monitor normal, a la fuerza.
    let mut test = bench_with(1000, vec![Window::new(FREE); 2]);
    let screen = Rect::new(0, 0, 1920, 1080);
    test.desktop.monitors[0].bounds = screen;
    test.desktop.monitors[0].area = screen;
    test.engine.set_grid_mode(GridMode::Ultrawide);
    assert_eq!(test.end("←"), Rect::new(0, 0, 640, 1080));
    test.run("←");
    assert_eq!(test.activate(1).end("→"), Rect::new(1440, 0, 480, 1080));

    // El cambio se aplica sin reiniciar y cierra la secuencia pendiente.
    let mut test = bench();
    test.run("←");
    test.engine.set_grid_mode(GridMode::Quadrants);
    assert_eq!(test.wait(200).end("→"), RIGHT_HALF);
    test.engine.set_grid_mode(GridMode::Auto);
    assert_eq!(test.wait(200).end("→"), RIGHT_THIRD);
}
