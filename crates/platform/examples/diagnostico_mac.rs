//! Comprueba cómo se comporta una aplicación concreta: la abre, lleva su ventana a varias
//! zonas, de golpe y con animación, y compara lo pedido con lo que se ve. Los argumentos son
//! los de la orden `open`.
//!
//! ```text
//! cargo run -p gestor-platform --example diagnostico_mac -- -n -a TextEdit
//! ```

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    diagnosis::run();
}

#[cfg(target_os = "macos")]
mod diagnosis {
    use std::process::Command;
    use std::time::{Duration, Instant};
    use std::{env, mem};

    use gestor_core::{
        Action, Column, Desktop, Engine, Outcome, Placement, Press, Rect, Refusal, Request, Row,
        WindowState, Work,
    };
    use gestor_platform::{MacDesktop, WindowId, active_window, has_permission};
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSScreen;
    use objc2_foundation::{NSDate, NSRunLoop};

    const PLACES: [(&str, Column, Row); 15] = [
        ("cuarto izquierdo", Column::LeftQuarter, Row::Full),
        ("cuarto central izq.", Column::MidLeftQuarter, Row::Full),
        ("tercio izquierdo", Column::LeftThird, Row::Full),
        ("tercio central", Column::CenterThird, Row::Full),
        ("tercio derecho", Column::RightThird, Row::Full),
        ("mitad izquierda", Column::LeftHalf, Row::Full),
        ("mitad derecha", Column::RightHalf, Row::Full),
        ("2/3 izquierdos", Column::LeftTwoThirds, Row::Full),
        ("2/3 derechos", Column::RightTwoThirds, Row::Full),
        ("mitad superior", Column::Full, Row::Top),
        ("mitad inferior", Column::Full, Row::Bottom),
        ("1/6 centro abajo", Column::CenterThird, Row::Bottom),
        ("cuadrante der. arr.", Column::RightHalf, Row::Top),
        ("1/8 derecha arriba", Column::RightQuarter, Row::Top),
        ("1/6 izq. abajo", Column::LeftThird, Row::Bottom),
    ];

    pub fn run() {
        let command: Vec<String> = env::args().skip(1).collect();
        assert!(
            !command.is_empty(),
            "falta la aplicación que se quiere probar"
        );
        assert!(has_permission(), "falta el permiso de Accesibilidad");

        let mut desktop = Meter::default();
        let before = active_window();
        let opened = Command::new("open").args(&command).status();
        assert!(opened.unwrap().success());
        let Some(window) = wait_for_new_window(before, &mut desktop) else {
            println!("{}: no apareció ninguna ventana", command.join(" "));
            return;
        };
        // Deja que termine de cargar y de recordar su último tamaño.
        wait(Duration::from_millis(1500));

        println!("{}", command.join(" "));
        place_directly(&mut desktop, window);
        place_animated(&mut desktop, window);
    }

    fn place_directly(desktop: &mut Meter, window: WindowId) {
        let mut wrong = 0;
        for (name, column, row) in PLACES {
            let Some(state) = desktop.inspect(window) else {
                println!("  {name:<19} no se puede gestionar");
                return;
            };
            let zone = Placement { column, row }.zone(state.monitor.area);
            let mut result = desktop.apply(window, Request::Place(zone));
            for _ in 0..100 {
                if result != Ok(None) {
                    break;
                }
                wait(Duration::from_millis(15));
                result = desktop.apply(window, Request::Place(zone));
            }
            // Lo que queda un momento después, por si la aplicación se reajusta sola.
            wait(Duration::from_millis(150));
            let settled = desktop.inspect(window).map(|state| state.frame);
            if result == Ok(Some(zone.target)) && settled == Some(zone.target) {
                continue;
            }
            wrong += 1;
            println!(
                "  {name:<19} pedido {}  obtenido {}  después {}",
                show(Some(zone.target)),
                match result {
                    Ok(frame) => show(frame),
                    Err(Refusal::AccessDenied) => "sin permiso".into(),
                    Err(Refusal::Failed) => "rechazado".into(),
                },
                show(settled),
            );
        }
        println!(
            "  de golpe: {} de {} exactas; {}",
            PLACES.len() - wrong,
            PLACES.len(),
            desktop.report()
        );
    }

    fn place_animated(desktop: &mut Meter, window: WindowId) {
        let screens = NSScreen::screens(MainThreadMarker::new().unwrap());
        let frames = screens.iter().map(|screen| screen.maximumFramesPerSecond());
        let frame = Duration::from_secs(1) / frames.max().unwrap_or(60) as u32;
        let mut engine = Engine::new(Duration::from_secs(1));
        engine.set_animated(true);
        for action in [
            Action::Left,
            Action::Right,
            Action::Right,
            Action::Right,
            Action::Up,
            Action::Left,
            Action::Down,
        ] {
            let press = Press {
                action,
                at: desktop.now(),
                window: Some(window),
            };
            let start = desktop.now();
            let outcome = engine.press(desktop, press);
            while engine.work() == Work::Moving {
                wait(frame);
                engine.advance(desktop);
            }
            let total = desktop.now() - start;
            println!(
                "  animada {action:?}: {total:.0?} en total; {}",
                desktop.report()
            );
            if let Outcome::Refused(refusal) = outcome {
                println!("  {refusal:?}");
            }
            wait(Duration::from_millis(100));
        }
    }

    /// El escritorio real, que además mide lo que tarda cada cambio.
    #[derive(Default)]
    struct Meter {
        desktop: MacDesktop,
        costs: Vec<Duration>,
        sizes: Vec<(i32, i32)>,
    }

    impl Meter {
        fn report(&mut self) -> String {
            let mut costs = mem::take(&mut self.costs);
            let mut sizes = mem::take(&mut self.sizes);
            sizes.dedup();
            costs.sort();
            let Some(slowest) = costs.last() else {
                return "sin cambios".into();
            };
            format!(
                "{} cambios, {} de tamaño, mediana {:.1?}, el más lento {slowest:.1?}",
                costs.len(),
                sizes.len() - 1,
                costs[costs.len() / 2]
            )
        }
    }

    impl Desktop for Meter {
        type Window = WindowId;

        fn now(&self) -> Duration {
            self.desktop.now()
        }

        fn inspect(&mut self, window: WindowId) -> Option<WindowState> {
            let state = self.desktop.inspect(window)?;
            self.sizes.push(state.frame.size());
            Some(state)
        }

        fn above(&mut self, window: WindowId) -> Vec<(WindowId, Rect)> {
            self.desktop.above(window)
        }

        fn apply(&mut self, window: WindowId, request: Request) -> Result<Option<Rect>, Refusal> {
            let start = Instant::now();
            let result = self.desktop.apply(window, request);
            self.costs.push(start.elapsed());
            self.sizes
                .extend(result.ok().flatten().map(|frame| frame.size()));
            result
        }
    }

    fn show(rect: Option<Rect>) -> String {
        rect.map_or("ocupada".into(), |r| {
            format!("({}, {}) {}×{}", r.x, r.y, r.width, r.height)
        })
    }

    fn wait_for_new_window(before: Option<WindowId>, desktop: &mut Meter) -> Option<WindowId> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(12) {
            wait(Duration::from_millis(200));
            let window = active_window().filter(|window| Some(*window) != before);
            if window.is_some_and(|window| desktop.inspect(window).is_some()) {
                return window;
            }
        }
        None
    }

    /// Mientras se espera, macOS pone al día qué aplicación está activa.
    fn wait(time: Duration) {
        let end = NSDate::dateWithTimeIntervalSinceNow(time.as_secs_f64());
        NSRunLoop::mainRunLoop().runUntilDate(&end);
    }
}
