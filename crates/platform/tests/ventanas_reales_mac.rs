//! Pruebas con ventanas y teclas de verdad en macOS, en el escritorio de quien las ejecuta.
//!
//! Mueven ventanas y simulan el teclado y el ratón, así que no se lanzan solas. Hay que
//! pedirlo, dar permiso de Accesibilidad al terminal y no tocar el equipo mientras duran:
//!
//! ```text
//! cargo test -p gestor-platform --test ventanas_reales_mac -- --ignored [NOMBRE…]
//! ```

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    real::run();
}

#[cfg(target_os = "macos")]
mod real {
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{self, Child, Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{self, Receiver};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, sleep};
    use std::time::{Duration, Instant};
    use std::{env, mem, panic};

    use dispatch2::run_on_main;
    use gestor_core::{
        Action, Arrow, Column, Desktop, Grid, GridMode, Monitor, Outcome, Placement, Rect, Request,
        Row, Shortcuts,
    };
    use gestor_platform::{
        MacDesktop, Service, WindowId, active_window, has_permission, monitors, typed_text,
    };
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSWindow,
        NSWindowAnimationBehavior, NSWindowStyleMask,
    };
    use objc2_core_foundation::{
        CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect,
    };
    use objc2_core_graphics::{
        CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton,
        CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
        kCGWindowBounds, kCGWindowNumber,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    macro_rules! tests {
        ($($name:ident,)*) => { &[$((stringify!($name), $name as fn())),*] };
    }

    const TESTS: &[(&str, fn())] = tests![
        todas_las_zonas_son_exactas_al_punto,
        las_ventanas_vecinas_no_dejan_huecos,
        cada_ventana_se_queda_en_su_monitor,
        secuencias_con_atajos_reales,
        una_mitad_y_dos_cuartos,
        el_octante_dura_mientras_se_vea_la_mitad,
        una_mitad_que_no_responde_no_retrasa_la_flecha,
        la_cuadricula_se_elige_sobre_la_marcha,
        secuencias_animadas_con_atajos_reales,
        la_animacion_es_corta_y_va_por_un_camino_recto,
        apoyada_a_la_derecha_no_se_separa_del_borde,
        el_plazo_con_atajos_reales,
        mantener_una_flecha_cuenta_una_vez,
        las_flechas_solas_llegan_al_programa,
        soltar_los_modificadores_no_tiene_efectos,
        un_tamano_minimo_no_interrumpe,
        una_terminal_ajustada_por_celdas_no_interrumpe,
        una_ventana_de_tamano_fijo_solo_se_mueve,
        a_pantalla_completa_no_se_toca,
        minimizada_no_se_toca,
        con_una_hoja_abierta_se_mueve_su_ventana,
        las_ventanas_propias_tambien_se_mueven,
        una_aplicacion_ocupada_acaba_en_el_ultimo_destino,
        una_aplicacion_colgada_no_bloquea_a_las_demas,
        cambiar_de_ventana_cierra_la_secuencia,
        ir_y_volver_cuenta_aunque_el_aviso_llegue_tarde,
        arrastrar_la_ventana_cierra_la_secuencia,
        se_detectan_los_atajos_ocupados,
        los_atajos_se_cambian_sobre_la_marcha,
        se_reconoce_lo_que_escribe_opcion,
    ];

    /// macOS entrega los atajos al hilo principal, así que las pruebas van en otro, de una
    /// en una.
    pub fn run() {
        let arguments: Vec<String> = env::args().skip(1).collect();
        let (options, names): (Vec<_>, Vec<_>) =
            arguments.into_iter().partition(|a| a.starts_with("--"));
        let chosen: Vec<_> = TESTS
            .iter()
            .filter(|(name, _)| names.is_empty() || names.iter().any(|n| name.contains(n)))
            .collect();
        if !options.iter().any(|option| option == "--ignored") {
            println!(
                "{} pruebas con ventanas reales: se piden con --ignored",
                chosen.len()
            );
            return;
        }
        assert!(has_permission(), "falta el permiso de Accesibilidad");

        let application = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
        application.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        thread::spawn(move || {
            let mouse = mouse_position();
            let mut failed = 0;
            for (name, test) in &chosen {
                if mouse_position() != mouse {
                    println!("Alguien movió el ratón: las pruebas se quedan aquí.");
                    failed += 1;
                    break;
                }
                let start = Instant::now();
                let passed = panic::catch_unwind(test).is_ok();
                failed += i32::from(!passed);
                let result = if passed { "ok" } else { "FALLÓ" };
                println!("test {name} ... {result} ({:.1?})", start.elapsed());
            }
            println!("{} pruebas, {failed} con fallos", chosen.len());
            process::exit(failed);
        });
        application.run();
    }

    // Códigos de las teclas.
    const LEFT: u16 = 123;
    const RIGHT: u16 = 124;
    const DOWN: u16 = 125;
    const UP: u16 = 126;
    const RETURN: u16 = 36;
    const J: u16 = 38;
    const F9: u16 = 101;
    const CONTROL: u16 = 59;
    const OPTION: u16 = 58;
    const SHIFT: u16 = 56;
    const COMMAND: u16 = 55;

    /// Los modificadores de los atajos que se usan aquí. Llevan Mayúsculas de más para no
    /// chocar con el propio programa si está abierto.
    const MODIFIERS: &[u16] = &[CONTROL, OPTION, SHIFT];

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
        number: u32,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Lab {
        fn open(options: &[&str]) -> Self {
            let lab = Self::launch(options);
            lab.focus();
            lab
        }

        fn launch(options: &[&str]) -> Self {
            // cargo compila los ejemplos junto con las pruebas.
            let program = env::current_exe()
                .unwrap()
                .ancestors()
                .find_map(|folder| {
                    let path = folder.join("examples").join("ventana_prueba_mac");
                    path.exists().then_some(path)
                })
                .expect("falta el ejemplo ventana_prueba_mac");
            let mut process = Command::new(program)
                .args(options)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut lines = BufReader::new(process.stdout.take().unwrap()).lines();
            let number = lines
                .by_ref()
                .map_while(Result::ok)
                .find_map(|line| line.strip_prefix("ventana ")?.parse().ok())
                .unwrap();
            let log = Arc::new(Mutex::new(Vec::new()));
            let writer = log.clone();
            thread::spawn(move || {
                for line in lines.map_while(Result::ok) {
                    writer.lock().unwrap().push(line);
                }
            });
            Self {
                process,
                number,
                log,
            }
        }

        fn id(&self) -> WindowId {
            WindowId::from_raw(self.number)
        }

        fn order(&self, text: &str) {
            writeln!(self.process.stdin.as_ref().unwrap(), "{text}").unwrap();
        }

        /// Se mira desde el hilo principal, como el programa. Desde otro, macOS puede contestar
        /// con la aplicación que estaba delante antes.
        fn is_active(&self) -> bool {
            run_on_main(|_| active_window()) == Some(self.id())
        }

        fn focus(&self) {
            for attempt in 0..100 {
                if self.is_active() {
                    sleep(Duration::from_millis(30));
                    return;
                }
                if attempt % 25 == 0 {
                    self.order("activar");
                }
                sleep(Duration::from_millis(20));
            }
            panic!("no se pudo activar la ventana de prueba");
        }

        /// Lo que se ve, medido aparte del código que se prueba.
        fn frame(&self) -> Rect {
            visible_frame(self.number)
        }

        /// Lo mismo, cuando ya se ve lo que la aplicación dice que hizo. El sistema de ventanas
        /// se entera un poco después.
        fn shown_frame(&self) -> Rect {
            let said = MacDesktop::new().inspect(self.id());
            let said = said.map(|state| state.frame);
            let start = Instant::now();
            while Some(self.frame()) != said && start.elapsed() < Duration::from_millis(200) {
                sleep(Duration::from_millis(1));
            }
            self.frame()
        }

        /// Lo mismo, cuando ya no cambia.
        fn settled_frame(&self) -> Rect {
            settled(|| self.frame()).0
        }

        /// Lo que contó la ventana desde la última vez.
        fn take_log(&self) -> Vec<String> {
            sleep(Duration::from_millis(40));
            mem::take(&mut self.log.lock().unwrap())
        }

        fn wait_for(&self, text: &str) {
            let start = Instant::now();
            while !self.log.lock().unwrap().iter().any(|line| line == text) {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "no llegó «{text}»"
                );
                sleep(Duration::from_millis(10));
            }
        }

        /// Tamaños y posiciones por los que pasó, sin repeticiones seguidas.
        fn take_path(&self) -> Vec<Rect> {
            let mut path: Vec<Rect> = self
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
            path.dedup();
            path
        }

        /// Deja de atender a nadie durante un rato.
        fn block(&self, milliseconds: u64) {
            self.order(&format!("ocupada {milliseconds}"));
            sleep(Duration::from_millis(30));
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            drop(self.process.stdin.take());
            let _ = self.process.wait();
        }
    }

    type Entry = CFDictionary<CFString, CFType>;

    /// Lo que cuenta el sistema de ventanas, con el número de una como referencia.
    fn window_list(options: CGWindowListOption, number: u32) -> CFRetained<CFArray<Entry>> {
        let list = CGWindowListCopyWindowInfo(options, number);
        unsafe { CFRetained::cast_unchecked(list.unwrap()) }
    }

    fn number_of(window: &Entry) -> Option<u32> {
        let number = window.get(unsafe { kCGWindowNumber })?;
        u32::try_from(number.downcast::<CFNumber>().ok()?.as_i32()?).ok()
    }

    /// Rectángulo de una ventana según el sistema de ventanas.
    fn visible_frame(number: u32) -> Rect {
        let list = window_list(CGWindowListOption::OptionIncludingWindow, number);
        let window = list.get(0).expect("la ventana ya no existe");
        let bounds = window.get(unsafe { kCGWindowBounds }).unwrap();
        let bounds = bounds.downcast::<CFDictionary>().unwrap();
        let mut frame = CGRect::default();
        assert!(unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut frame) });
        let CGRect { origin, size } = frame;
        Rect::new(
            origin.x as i32,
            origin.y as i32,
            size.width as i32,
            size.height as i32,
        )
    }

    /// Espera a que algo deje de cambiar. Devuelve también cuándo cambió por última vez.
    fn settled(frame: impl Fn() -> Rect) -> (Rect, Instant) {
        let mut last = (frame(), Instant::now());
        let start = Instant::now();
        while last.1.max(start).elapsed() < Duration::from_millis(80) {
            let now = frame();
            if now != last.0 {
                last = (now, Instant::now());
            }
            sleep(Duration::from_millis(2));
        }
        last
    }

    /// Modificadores que se mantienen pulsados, como los cuenta macOS.
    static HELD: AtomicU64 = AtomicU64::new(0);

    fn send(code: u16, down: bool, repeated: bool) {
        // macOS marca así las teclas que en un portátil se pulsan con `fn`.
        let own = match code {
            LEFT | RIGHT | DOWN | UP => {
                CGEventFlags::MaskNumericPad | CGEventFlags::MaskSecondaryFn
            }
            F9 => CGEventFlags::MaskSecondaryFn,
            _ => CGEventFlags(0),
        };
        let event = CGEvent::new_keyboard_event(None, code, down);
        let event = event.as_deref();
        CGEvent::set_flags(event, CGEventFlags(HELD.load(Ordering::Relaxed)) | own);
        if repeated {
            CGEvent::set_integer_value_field(event, CGEventField::KeyboardEventAutorepeat, 1);
        }
        CGEvent::post(CGEventTapLocation::HIDEventTap, event);
    }

    /// Teclas mantenidas mientras dura. Se sueltan aunque falle la prueba.
    struct Modifiers(&'static [u16]);

    impl Modifiers {
        fn hold(keys: &'static [u16]) -> Self {
            for &key in keys {
                HELD.fetch_or(flag(key), Ordering::Relaxed);
                send(key, true, false);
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
                HELD.fetch_and(!flag(key), Ordering::Relaxed);
                send(key, false, false);
            }
        }
    }

    fn flag(key: u16) -> u64 {
        match key {
            CONTROL => CGEventFlags::MaskControl.0,
            OPTION => CGEventFlags::MaskAlternate.0,
            SHIFT => CGEventFlags::MaskShift.0,
            COMMAND => CGEventFlags::MaskCommand.0,
            _ => unreachable!(),
        }
    }

    /// Pulsa una tecla, siempre que la reciba la ventana de prueba. Nunca otra.
    fn tap(lab: &Lab, key: u16) {
        assert!(lab.is_active(), "otra ventana tiene el foco");
        send(key, true, false);
        send(key, false, false);
    }

    fn key_for(name: &str) -> u16 {
        match name {
            "←" => LEFT,
            "→" => RIGHT,
            "↑" => UP,
            "↓" => DOWN,
            "Enter" => RETURN,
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
            let pause = Duration::from_millis(pause_ms);
            let mut last_key = Instant::now();
            {
                let _modifiers = Modifiers::of_shortcuts();
                for name in keys.split_whitespace() {
                    last_key = Instant::now();
                    tap(lab, key_for(name));
                    sleep(pause);
                }
            }
            let (frame, stopped) = settled(|| lab.frame());
            while self.outcomes.try_recv().is_ok() {}
            (frame, stopped.saturating_duration_since(last_key))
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
                tap(lab, key_for(name));
                self.outcome();
                frames.push(lab.shown_frame());
                sleep(Duration::from_millis(pause_ms).saturating_sub(start.elapsed()));
            }
            frames
        }
    }

    fn monitor() -> Monitor {
        monitors()[0]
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

    fn todas_las_zonas_son_exactas_al_punto() {
        for style in ["estilo=normal", "estilo=sinmarco"] {
            let lab = Lab::open(&[style]);
            let mut desktop = MacDesktop::new();
            let mut slowest = Duration::ZERO;
            for column in COLUMNS {
                for row in [Row::Full, Row::Top, Row::Bottom] {
                    let placement = Placement { column, row };
                    let start = Instant::now();
                    let request = Request::Place(placement.zone(area()));
                    let frame = desktop.apply(lab.id(), request).unwrap();
                    slowest = slowest.max(start.elapsed());
                    let expected = placement.rect(area());
                    assert_eq!(frame, Some(expected), "{style} {placement:?}");
                    assert_eq!(lab.settled_frame(), expected, "{style} {placement:?}");
                }
            }
            println!("{style}: 36 zonas exactas, la más lenta en {slowest:?}");
        }
    }

    /// Casos 22, 41 y 55 con ventanas de verdad.
    fn las_ventanas_vecinas_no_dejan_huecos() {
        use Column::*;
        let labs = [Lab::open(&[]), Lab::open(&[]), Lab::open(&[])];
        for columns in [
            [LeftThird, CenterThird, RightThird],
            [LeftHalf, MidRightQuarter, RightQuarter],
            [LeftQuarter, MidLeftQuarter, RightHalf],
        ] {
            for (lab, column) in labs.iter().zip(columns) {
                let row = Row::Full;
                let request = Request::Place(Placement { column, row }.zone(area()));
                MacDesktop::new().apply(lab.id(), request).unwrap();
            }
            let frames = labs.each_ref().map(Lab::settled_frame);
            assert_eq!(frames[0].x, area().x, "{columns:?}");
            assert_eq!(frames[0].right(), frames[1].x, "{columns:?}");
            assert_eq!(frames[1].right(), frames[2].x, "{columns:?}");
            assert_eq!(frames[2].right(), area().right(), "{columns:?}");
        }
    }

    /// Una ventana de otra pantalla no sale de ella.
    fn cada_ventana_se_queda_en_su_monitor() {
        let bench = Bench::start(1000);
        for Monitor { area, .. } in monitors() {
            let (x, y) = (area.x + 40, area.y + 40);
            let lab = Lab::open(&[&format!("rect={x},{y},420,320")]);
            let zone = |column, row| Placement { column, row }.rect(area);
            assert_eq!(
                bench.run(&lab, "→ → ↓ Enter ←", 60),
                [
                    zone(Column::RightThird, Row::Full),
                    zone(Column::RightHalf, Row::Full),
                    zone(Column::RightHalf, Row::Bottom),
                    zone(Column::Full, Row::Full),
                    zone(Column::LeftThird, Row::Full),
                ]
            );
            println!("zonas exactas en la pantalla con área útil {area:?}");
        }
    }

    /// Casos 01, 05, 07, 12, 31, 37, 39 y 42 de extremo a extremo.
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

    /// Casos 55, 56 y 65: la mitad y dos cuartos, sin contar cuántas flechas hacen falta.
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
                    let expected = zone(column, Row::Full);
                    assert_eq!(frame, expected, "{keys}, animada: {animated}");
                }
                // Ninguna movió a las anteriores.
                for (lab, (keys, column)) in labs.iter().zip(layout) {
                    assert_eq!(lab.frame(), zone(column, Row::Full), "{keys}");
                }
            }
        }
    }

    /// Casos 57 a 64: las ocho celdas, y el octante mientras la mitad siga a la vista.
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
            // Al volver de otro escritorio, las ventanas entran deslizándose.
            other.settled_frame();
            bench.forget();
            assert_eq!(bench.run(&other, "→", 0), [target], "{situation}");
        };
        let change = |order: &str, result: &str| {
            half.take_log();
            half.order(order);
            half.wait_for(result);
        };
        expect(quarter, "a la vista");
        change("minimizar", "minimizada");
        expect(third, "minimizada");
        change("restaurar", "restaurada");
        expect(quarter, "restaurada");
        change("ocultar", "oculta");
        expect(third, "con su aplicación oculta");
        change("mostrar", "a la vista");
        expect(quarter, "con su aplicación otra vez a la vista");
        change("completa", "a pantalla completa");
        expect(third, "en otro escritorio");
        change("completa", "de vuelta");
        expect(quarter, "de vuelta de otro escritorio");

        let cover = Lab::open(&[&everywhere()]);
        expect(third, "tapada por otra que llena la pantalla");
        drop(cover);
        expect(quarter, "destapada");
        // Una capa que ocupa toda la pantalla, pero deja ver y pulsar lo que hay debajo.
        let layer = Lab::launch(&["estilo=capa", &everywhere()]);
        wait_until_above(&layer, &half);
        expect(quarter, "debajo de una capa transparente");
        drop(layer);

        // Cada pestaña es otra ventana para macOS, y la que se movió queda oculta detrás. La
        // que se ve es además un poco más alta.
        half.focus();
        bench.run(&half, "← ← ↑", 0);
        change("pestaña", "pestaña abierta");
        expect(quarter, "con otra pestaña delante");
        change("cerrar", "cerrada");
        expect(third, "cerrada");
    }

    /// Opción para que una ventana de laboratorio ocupe toda el área útil.
    fn everywhere() -> String {
        let area = area();
        format!("rect={},{},{},{}", area.x, area.y, area.width, area.height)
    }

    /// Espera a que el sistema ponga una ventana delante de otra.
    fn wait_until_above(front: &Lab, back: &Lab) {
        let options = CGWindowListOption::OptionOnScreenAboveWindow;
        let start = Instant::now();
        while !window_list(options, back.number)
            .iter()
            .any(|window| number_of(&window) == Some(front.number))
        {
            assert!(start.elapsed() < Duration::from_secs(2), "no está delante");
            sleep(Duration::from_millis(10));
        }
    }

    /// Para saber si la mitad sigue a la vista no se le pregunta a su aplicación.
    fn una_mitad_que_no_responde_no_retrasa_la_flecha() {
        let bench = Bench::start(1000);
        let half = Lab::open(&[]);
        bench.run(&half, "→ →", 0);
        let other = Lab::open(&["rect=300,150,800,600"]);
        let press = |column: Column, situation: &str| {
            other.focus();
            bench.forget();
            let _modifiers = Modifiers::of_shortcuts();
            let start = Instant::now();
            tap(&other, LEFT);
            bench.outcome();
            let elapsed = start.elapsed();
            println!("{situation}, la flecha tarda {elapsed:.1?}");
            assert_eq!(
                other.settled_frame(),
                zone(column, Row::Full),
                "{situation}"
            );
            elapsed
        };
        press(Column::LeftQuarter, "si responde");
        half.block(1500);
        let elapsed = press(Column::LeftQuarter, "si no responde");
        assert!(elapsed < Duration::from_millis(50), "{elapsed:?}");

        // La que tapa la mitad cuenta aunque tampoco responda. A ella sí hay que preguntarle.
        let cover = Lab::open(&[&everywhere()]);
        other.focus();
        cover.block(1500);
        press(Column::LeftThird, "tapada por otra que no responde");
    }

    /// Casos 68, 70 y 71: la cuadrícula se cambia sin reiniciar.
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
    fn secuencias_animadas_con_atajos_reales() {
        use Column::*;
        let bench = Bench::start(1000);
        bench.service.set_animated(true);
        for (options, pauses) in [
            (&["estilo=normal"][..], &[20, 70, 180][..]),
            (&["estilo=sinmarco"], &[40]),
            (&["min=1400,800"], &[40]),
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
            let path = lab.take_path();
            println!("{keys}: {} cambios en {elapsed:.0?}", path.len());
            assert!(path.len() > 6, "{path:?}");
            assert!(elapsed < Duration::from_millis(220), "{elapsed:?}");
            for pair in path.windows(2) {
                let toward =
                    |from: i32, to: i32, goal: i32| (goal - from).signum() * (to - from) >= 0;
                assert!(
                    toward(start.x, pair[1].x, target.x) && toward(pair[0].x, pair[1].x, target.x),
                    "{keys} retrocede: {path:?}"
                );
            }
        }
        // Llenar la pantalla y volver, partiendo de una ventana suelta.
        drop(lab);
        bench.forget();
        let lab = Lab::open(&["rect=300,150,800,600"]);
        assert_eq!(bench.hurry(&lab, "Enter", 40).0, area());
        assert_eq!(bench.hurry(&lab, "Enter", 40).0, original);
        assert_eq!(bench.hurry(&lab, "Enter Enter", 40).0, original);
    }

    /// Caso 52: el borde en el que se apoya la ventana no retrocede mientras cambia de ancho.
    fn apoyada_a_la_derecha_no_se_separa_del_borde() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&["rect=300,150,800,600"]);
        for animated in [true, false] {
            bench.service.set_animated(animated);
            bench.forget();
            bench.hurry(&lab, "→", 0);
            // Crece dos veces y, con la secuencia cerrada, vuelve a encoger.
            for column in [
                Column::RightHalf,
                Column::RightTwoThirds,
                Column::RightThird,
            ] {
                if column == Column::RightThird {
                    bench.forget();
                }
                lab.take_log();
                let (frame, _) = bench.hurry(&lab, "→", 0);
                assert_eq!(frame, zone(column, Row::Full));
                let path = lab.take_path();
                assert!(
                    path.iter().all(|rect| rect.right() >= area().right()),
                    "{column:?}, animada {animated}: {path:?}"
                );
            }
        }
    }

    /// Casos 09, 13 y 14: el plazo, con tiempos reales y margen para el sistema.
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
    fn mantener_una_flecha_cuenta_una_vez() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&[]);
        let _modifiers = Modifiers::of_shortcuts();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1500) {
            assert!(lab.is_active());
            send(RIGHT, true, start.elapsed() > Duration::from_millis(20));
            sleep(Duration::from_millis(33));
        }
        send(RIGHT, false, false);
        bench.outcome();
        assert!(bench.outcomes.try_recv().is_err(), "llegó más de un aviso");
        assert_eq!(lab.settled_frame(), zone(Column::RightThird, Row::Full));
        // El plazo cuenta desde el toque, no desde la última repetición.
        tap(&lab, LEFT);
        bench.outcome();
        assert_eq!(lab.settled_frame(), zone(Column::LeftThird, Row::Full));
    }

    /// Caso 21: sin modificadores, el programa recibe sus teclas. Con ellos, el atajo no
    /// le llega.
    fn las_flechas_solas_llegan_al_programa() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&[]);
        let before = lab.frame();
        lab.take_log();
        for key in [LEFT, RIGHT, UP, DOWN, RETURN] {
            tap(&lab, key);
        }
        let expected = [
            "tecla 123",
            "tecla 124",
            "tecla 126",
            "tecla 125",
            "tecla 36",
        ];
        assert_eq!(lab.take_log(), expected);
        assert_eq!(lab.frame(), before);
        assert!(bench.outcomes.try_recv().is_err());

        bench.run(&lab, "← ↑ Enter", 100);
        let received = lab.take_log();
        assert!(
            !received.iter().any(|line| line.starts_with("tecla")),
            "{received:?}"
        );
    }

    /// Los atajos con un solo modificador tampoco cambian el foco ni llegan al programa.
    fn soltar_los_modificadores_no_tiene_efectos() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&[]);
        for (text, modifier, key) in [
            ("Alt+KeyJ", &[OPTION], J),
            ("Alt+ArrowLeft", &[OPTION], LEFT),
            ("Meta+F9", &[COMMAND], F9),
        ] {
            let changed = shortcuts()
                .with(Action::Left, text.parse().unwrap())
                .unwrap();
            assert_eq!(bench.service.set_shortcuts(Some(&changed)), [], "{text}");
            lab.take_log();
            {
                let _modifier = Modifiers::hold(modifier);
                tap(&lab, key);
                assert_eq!(bench.outcome().0, Action::Left, "{text}");
            }
            sleep(Duration::from_millis(400));
            assert!(lab.is_active(), "{text} cambió el foco");
            let received = lab.take_log();
            assert!(
                !received.iter().any(|line| line.starts_with("tecla")),
                "{text} llegó al programa: {received:?}"
            );
        }
    }

    /// Caso 44: con un tamaño mínimo grande. macOS no dice cuál es, así que la primera vez
    /// se descubre al pedirle menos. A partir de ahí ya no asoma fuera de la pantalla.
    fn un_tamano_minimo_no_interrumpe() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&["min=1400,800"]);
        let area = area();
        let frames = bench.run(&lab, "→ ← ↓ ← →", 150);
        let center = area.x + 1147 + (1146_i32 - 1400).div_euclid(2);
        let low = area.bottom() - 800;
        assert_eq!(
            frames,
            [
                Rect::new(area.right() - 1400, area.y, 1400, area.height),
                Rect::new(center, area.y, 1400, area.height),
                Rect::new(center, low, 1400, 800),
                Rect::new(area.x, low, 1400, 800),
                Rect::new(center, low, 1400, 800),
            ]
        );
        bench.forget();
        lab.take_log();
        bench.run(&lab, "→ ← →", 150);
        let path = lab.take_path();
        println!("con tamaño mínimo pasó por: {path:?}");
        assert!(path.iter().all(|frame| frame.right() <= area.right()));
    }

    /// Caso 45: una terminal que se ajusta a filas y columnas. macOS redondea a la más
    /// cercana.
    fn una_terminal_ajustada_por_celdas_no_interrumpe() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&["celda=19,41"]);
        bench.run(&lab, "→ ← ←", 200);
        let frame = lab.frame();
        let target = zone(Column::LeftThird, Row::Full);
        assert_eq!((frame.x, frame.y), (target.x, target.y));
        assert!((target.width - frame.width).abs() < 19, "{frame:?}");
        assert!((target.height - frame.height).abs() < 41, "{frame:?}");
    }

    fn una_ventana_de_tamano_fijo_solo_se_mueve() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&["estilo=fija"]);
        let Rect { width, height, .. } = lab.frame();
        let area = area();
        let (end, low) = (area.right() - width, area.bottom() - height);
        let center = area.x + 1147 + (1146 - width).div_euclid(2);
        assert_eq!(
            bench.run(&lab, "→ ↓ ← ←", 150),
            [
                Rect::new(end, area.y, width, height),
                Rect::new(end, low, width, height),
                Rect::new(center, low, width, height),
                Rect::new(area.x, low, width, height),
            ]
        );
    }

    /// Con la pantalla completa de macOS y con una ventana sin marco que lo cubre todo.
    fn a_pantalla_completa_no_se_toca() {
        let bench = Bench::start(1000);
        let Rect { width, height, .. } = monitor().bounds;
        for options in [
            &["estilo=cubre", &format!("rect=0,0,{width},{height}")][..],
            &["estilo=completa"],
        ] {
            let lab = Lab::open(options);
            if options == ["estilo=completa"] {
                lab.wait_for("a pantalla completa");
            }
            let before = lab.settled_frame();
            {
                let _modifiers = Modifiers::of_shortcuts();
                for key in [LEFT, RETURN] {
                    tap(&lab, key);
                    assert_eq!(bench.outcome().1, Outcome::Ignored, "{options:?}");
                }
            }
            assert_eq!(lab.settled_frame(), before, "{options:?}");
        }
    }

    /// El sistema tarda un instante en poner una ventana nueva en su lista.
    fn wait_until_listed(window: WindowId) {
        let start = Instant::now();
        while MacDesktop::new().inspect(window).is_none() {
            assert!(start.elapsed() < Duration::from_secs(2));
            sleep(Duration::from_millis(10));
        }
    }

    fn minimizada_no_se_toca() {
        let lab = Lab::open(&[]);
        wait_until_listed(lab.id());
        lab.order("minimizar");
        lab.wait_for("minimizada");
        assert_eq!(MacDesktop::new().inspect(lab.id()), None);
    }

    /// El foco lo tiene la hoja, como la de guardar un documento.
    fn con_una_hoja_abierta_se_mueve_su_ventana() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&[]);
        lab.order("hoja");
        lab.wait_for("hoja abierta");
        sleep(Duration::from_millis(400));
        assert_eq!(
            bench.run(&lab, "→ →", 100),
            [
                zone(Column::RightThird, Row::Full),
                zone(Column::RightHalf, Row::Full),
            ]
        );
    }

    /// La guía se prueba con la propia ventana del programa.
    fn las_ventanas_propias_tambien_se_mueven() {
        thread_local! {
            static WINDOW: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
        }
        let number = run_on_main(|mtm| {
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    NSRect::new(NSPoint::new(300.0, 300.0), NSSize::new(760.0, 600.0)),
                    NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.setMinSize(NSSize::new(400.0, 360.0));
            window.setAnimationBehavior(NSWindowAnimationBehavior::None);
            window.makeKeyAndOrderFront(None);
            let number = window.windowNumber();
            WINDOW.set(Some(window));
            number as u32
        });
        let mut desktop = MacDesktop::new();
        let id = WindowId::from_raw(number);
        wait_until_listed(id);
        for column in COLUMNS {
            let placement = Placement {
                column,
                row: Row::Top,
            };
            let request = Request::Place(placement.zone(area()));
            let expected = placement.rect(area());
            assert_eq!(desktop.apply(id, request), Ok(Some(expected)));
            assert_eq!(settled(|| visible_frame(number)).0, expected);
        }
        run_on_main(|_| WINDOW.take().unwrap().close());
    }

    /// Una aplicación ocupada no bloquea el gestor, y al volver acaba en el último
    /// destino, no en uno anterior.
    fn una_aplicacion_ocupada_acaba_en_el_ultimo_destino() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&[]);
        for (busy, keys) in [(1500, "→ ← ↑"), (550, "→ ← ↑"), (350, "← → → ↓")]
        {
            lab.block(busy);
            let start = Instant::now();
            {
                let _modifiers = Modifiers::of_shortcuts();
                for name in keys.split_whitespace() {
                    let pressed = Instant::now();
                    // No contesta, así que manda la que está delante.
                    tap(&lab, key_for(name));
                    bench.outcome();
                    sleep(Duration::from_millis(200).saturating_sub(pressed.elapsed()));
                }
            }
            let elapsed = start.elapsed();
            sleep(Duration::from_millis(busy + 400).saturating_sub(elapsed));
            let expected = keys
                .split_whitespace()
                .map(|key| match key {
                    "←" => Arrow::Left,
                    "→" => Arrow::Right,
                    "↑" => Arrow::Up,
                    _ => Arrow::Down,
                })
                .fold(None, |placement: Option<Placement>, arrow| {
                    let grid = Grid::Sextants;
                    Some(match placement {
                        Some(placement) => placement.next(arrow, grid),
                        None => Placement::start(arrow, grid),
                    })
                })
                .unwrap();
            assert_eq!(
                lab.settled_frame(),
                expected.rect(area()),
                "ocupada {busy} ms, {keys}"
            );
            bench.forget();
        }
    }

    /// Si una aplicación se cuelga justo mientras cambia de tamaño, los atajos siguen
    /// funcionando con las demás, y ella acaba en su destino cuando se recupera.
    fn una_aplicacion_colgada_no_bloquea_a_las_demas() {
        let bench = Bench::start(1000);
        let healthy = Lab::open(&[]);
        let stuck = Lab::open(&["cuelgue=3500"]);
        let hang = Instant::now();
        {
            let _modifiers = Modifiers::of_shortcuts();
            tap(&stuck, RIGHT);
            sleep(Duration::from_millis(100));
            healthy.focus();
            tap(&healthy, LEFT);
            for _ in 0..2 {
                bench
                    .outcomes
                    .recv_timeout(Duration::from_millis(3000))
                    .expect("los atajos se quedaron bloqueados");
            }
        }
        assert_eq!(healthy.settled_frame(), zone(Column::LeftThird, Row::Full));
        assert!(hang.elapsed() < Duration::from_millis(3200));
        sleep(Duration::from_millis(4500).saturating_sub(hang.elapsed()));
        assert_eq!(stuck.settled_frame(), zone(Column::RightThird, Row::Full));
    }

    /// Casos 17 y 47 con cambios de ventana reales.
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
        assert_eq!(
            frames,
            [zone(Column::LeftThird, Row::Full)],
            "después, {:?}; la otra, {:?}",
            first.settled_frame(),
            second.frame(),
        );
    }

    /// Con el equipo muy cargado, los avisos de ir y volver llegan cuando ya se ha vuelto.
    fn ir_y_volver_cuenta_aunque_el_aviso_llegue_tarde() {
        let bench = Bench::start(3000);
        let first = Lab::open(&[]);
        let second = Lab::open(&[]);
        first.focus();
        bench.run(&first, "→", 0);

        // Los avisos los recibe el hilo principal.
        run_on_main(|_| {
            for lab in [&second, &first] {
                lab.order("activar");
                sleep(Duration::from_millis(250));
            }
        });
        first.focus();
        let frames = bench.run(&first, "←", 0);
        assert_eq!(frames, [zone(Column::LeftThird, Row::Full)]);
    }

    fn mouse_position() -> (i32, i32) {
        let CGPoint { x, y } = CGEvent::location(CGEvent::new(None).as_deref());
        (x as i32, y as i32)
    }

    fn mouse(kind: CGEventType, (x, y): (i32, i32)) {
        let point = CGPoint::new(x.into(), y.into());
        let event = CGEvent::new_mouse_event(None, kind, point, CGMouseButton::Left);
        let event = event.as_deref();
        CGEvent::set_integer_value_field(event, CGEventField::MouseEventClickState, 1);
        CGEvent::post(CGEventTapLocation::HIDEventTap, event);
        sleep(Duration::from_millis(40));
    }

    /// Caso 48: arrastrar la ventana por su título, aunque sea poco.
    fn arrastrar_la_ventana_cierra_la_secuencia() {
        let bench = Bench::start(3000);
        let lab = Lab::open(&[]);
        let frame = bench.run(&lab, "→", 0)[0];
        // Los avisos que llegan ahora son de este cambio, no de un arrastre.
        sleep(Duration::from_millis(300));

        let original = mouse_position();
        let title = (frame.x + frame.width / 2, frame.y + 14);
        mouse(CGEventType::MouseMoved, title);
        mouse(CGEventType::LeftMouseDown, title);
        for step in 1..=6 {
            let point = (title.0 - 4 * step, title.1 + 3 * step);
            mouse(CGEventType::LeftMouseDragged, point);
        }
        mouse(CGEventType::LeftMouseUp, (title.0 - 24, title.1 + 18));
        mouse(CGEventType::MouseMoved, original);

        let moved = lab.settled_frame();
        assert_ne!(moved, frame, "el arrastre simulado no movió la ventana");
        assert!(moved.is_near(&frame, 64), "se movió demasiado: {moved:?}");
        let frames = bench.run(&lab, "←", 0);
        assert_eq!(frames, [zone(Column::LeftThird, Row::Full)]);
    }

    /// Caso 50: se identifica la combinación que ya usan otro programa o el propio macOS.
    fn se_detectan_los_atajos_ocupados() {
        let other = Lab::open(&["atajo=Ctrl+Alt+Shift+ArrowDown"]);
        let ours = Service::start(Duration::from_secs(1), |_, _| {}).unwrap();
        // Solo coincide la flecha abajo.
        assert_eq!(ours.set_shortcuts(Some(&shortcuts())), [Action::Down]);
        // Al liberarla el otro programa, queda disponible.
        other.order("liberar");
        other.wait_for("libre");
        assert_eq!(ours.set_shortcuts(Some(&shortcuts())), []);

        let is_taken = |text: &str| {
            let changed = shortcuts().with(Action::Left, text.parse().unwrap());
            ours.set_shortcuts(Some(&changed.unwrap())) == [Action::Left]
        };
        // El usuario puede haber quitado alguno de los de macOS, pero no todos.
        let of_the_system = ["Meta+Space", "Ctrl+F5", "Ctrl+ArrowUp"].map(|t| (t, is_taken(t)));
        println!("ocupados por macOS: {of_the_system:?}");
        assert!(of_the_system.iter().any(|(_, taken)| *taken));
        // En la lista de macOS aparecen, pero son con la tecla del globo.
        for free in ["Alt+ArrowLeft", "Ctrl+Alt+Shift+ArrowLeft"] {
            assert!(!is_taken(free), "{free}");
        }
    }

    /// Caso 49: cambiar los atajos sin reiniciar. El anterior queda libre.
    fn los_atajos_se_cambian_sobre_la_marcha() {
        let bench = Bench::start(1000);
        let lab = Lab::open(&[]);
        let changed = shortcuts()
            .with(Action::Left, "Ctrl+Alt+Shift+KeyJ".parse().unwrap())
            .unwrap();
        assert_eq!(bench.service.set_shortcuts(Some(&changed)), []);
        lab.take_log();

        let _modifiers = Modifiers::of_shortcuts();
        tap(&lab, J);
        assert_eq!(bench.outcome().0, Action::Left);
        assert_eq!(lab.settled_frame(), zone(Column::LeftThird, Row::Full));

        tap(&lab, LEFT);
        sleep(Duration::from_millis(100));
        assert!(bench.outcomes.try_recv().is_err());
        let received = lab.take_log();
        assert!(
            received.iter().any(|line| line == "tecla 123"),
            "{received:?}"
        );
    }

    /// Opción + 2 escribe algo en todos los teclados con letras latinas. Con Control o con
    /// Comando no se escribe nada.
    fn se_reconoce_lo_que_escribe_opcion() {
        let typed = |text: &str| typed_text(&text.parse().unwrap());
        println!("Opción + 2 escribe {:?}", typed("Alt+Digit2"));
        assert!(typed("Alt+Digit2").is_some());
        for free in [
            "Ctrl+Alt+Digit2",
            "Alt+Meta+Digit2",
            "Alt+ArrowLeft",
            "Alt+Enter",
            "Alt+F9",
            "Alt+Numpad4",
        ] {
            assert_eq!(typed(free), None, "{free}");
        }
    }
}
