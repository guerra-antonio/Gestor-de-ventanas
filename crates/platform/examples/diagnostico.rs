//! Comprueba cómo se comporta un programa concreto: lo abre, lo lleva a varias zonas,
//! de golpe y con animación, y compara lo pedido con lo que se ve.
//!
//! ```text
//! cargo run -p gestor-platform --example diagnostico -- mspaint.exe
//! ```

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    diagnosis::run();
}

#[cfg(windows)]
mod diagnosis {
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use gestor_core::{
        Action, Column, Desktop, Engine, Placement, Press, Rect, Refusal, Request, Row,
        WindowState, Work,
    };
    use gestor_platform::{WindowId, WindowsDesktop, use_physical_pixels};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Dwm::DwmFlush;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowTextLengthW, PostMessageW, SW_SHOWNORMAL, WM_CLOSE,
    };
    use windows::core::{BOOL, HSTRING, w};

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
        use_physical_pixels();
        let command: Vec<String> = std::env::args().skip(1).collect();
        assert!(
            !command.is_empty(),
            "falta el programa que se quiere probar"
        );

        let mut desktop = Meter::default();
        let before = windows();
        // Como si se abriera desde el Explorador. Admite direcciones ms-…:
        let (program, arguments) = (
            HSTRING::from(&command[0]),
            HSTRING::from(command[1..].join(" ")),
        );
        unsafe { ShellExecuteW(None, w!("open"), &program, &arguments, None, SW_SHOWNORMAL) };
        let Some(hwnd) = wait_for_new_window(&before, &mut desktop) else {
            println!("{:<34} no apareció ninguna ventana", command.join(" "));
            return;
        };
        let window = WindowId::from_raw(hwnd);
        // Deja que termine de cargar y de recordar su último tamaño.
        sleep(Duration::from_millis(1500));

        println!("{}  (clase {})", command.join(" "), class_name(hwnd));
        place_directly(&mut desktop, window);
        place_animated(&mut desktop, window);
        let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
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
                sleep(Duration::from_millis(15));
                result = desktop.apply(window, Request::Place(zone));
            }
            // Lo que queda un momento después, por si la aplicación se reajusta sola.
            sleep(Duration::from_millis(150));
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
            if result == Err(Refusal::AccessDenied) {
                return;
            }
        }
        if let Some(state) = desktop.inspect(window).filter(|state| state.can_maximize) {
            let maximized = desktop.apply(window, Request::Maximize);
            if maximized != Ok(Some(state.monitor.area)) {
                println!("  maximizar: {maximized:?}");
            }
        }
        println!(
            "  de golpe: {} de {} exactas; {}",
            PLACES.len() - wrong,
            PLACES.len(),
            desktop.report()
        );
    }

    fn place_animated(desktop: &mut Meter, window: WindowId) {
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
                let _ = unsafe { DwmFlush() };
                engine.advance(desktop);
            }
            let total = desktop.now() - start;
            println!(
                "  animada {action:?}: {:.0?} en total; {}{}",
                total,
                desktop.report(),
                if let gestor_core::Outcome::Refused(refusal) = outcome {
                    format!(" {refusal:?}")
                } else {
                    String::new()
                }
            );
            sleep(Duration::from_millis(100));
        }
    }

    /// El escritorio real, que además mide lo que tarda cada cambio.
    #[derive(Default)]
    struct Meter {
        desktop: WindowsDesktop,
        costs: Vec<Duration>,
    }

    impl Meter {
        fn report(&mut self) -> String {
            let mut costs = std::mem::take(&mut self.costs);
            costs.sort();
            let Some(slowest) = costs.last() else {
                return "sin cambios".into();
            };
            format!(
                "{} cambios, mediana {:.1?}, el más lento {slowest:.1?}",
                costs.len(),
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
            self.desktop.inspect(window)
        }

        fn above(&mut self, window: WindowId) -> Vec<(WindowId, Rect)> {
            self.desktop.above(window)
        }

        fn apply(&mut self, window: WindowId, request: Request) -> Result<Option<Rect>, Refusal> {
            let start = Instant::now();
            let result = self.desktop.apply(window, request);
            self.costs.push(start.elapsed());
            result
        }
    }

    fn show(rect: Option<Rect>) -> String {
        rect.map_or("ocupada".into(), |r| {
            format!("({}, {}) {}×{}", r.x, r.y, r.width, r.height)
        })
    }

    fn wait_for_new_window(before: &[isize], desktop: &mut Meter) -> Option<isize> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(12) {
            sleep(Duration::from_millis(200));
            let found = windows().into_iter().find(|hwnd| {
                !before.contains(hwnd)
                    && unsafe { GetWindowTextLengthW(HWND(*hwnd as *mut _)) } > 0
                    && desktop.inspect(WindowId::from_raw(*hwnd)).is_some()
            });
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn windows() -> Vec<isize> {
        unsafe extern "system" fn add(hwnd: HWND, list: LPARAM) -> BOOL {
            unsafe { &mut *(list.0 as *mut Vec<isize>) }.push(hwnd.0 as isize);
            true.into()
        }
        let mut list: Vec<isize> = Vec::new();
        let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut list as isize)) };
        list
    }

    fn class_name(hwnd: isize) -> String {
        let mut buffer = [0; 128];
        let length = unsafe { GetClassNameW(HWND(hwnd as *mut _), &mut buffer) } as usize;
        String::from_utf16_lossy(&buffer[..length])
    }
}
