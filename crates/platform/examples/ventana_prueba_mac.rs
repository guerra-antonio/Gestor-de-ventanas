//! Ventana de laboratorio para las pruebas con ventanas reales en macOS. Se ejecuta en otro
//! proceso, como cualquier programa, y cuenta por la salida estándar lo que le pasa.
//!
//! ```text
//! ventana_prueba_mac [estilo=normal|fija|sinmarco|cubre|capa|completa] [rect=X,Y,AN,AL]
//!                    [min=AN,AL] [celda=AN,AL] [lenta=MS] [cuelgue=MS] [atajo=COMBINACIÓN]
//! ```
//!
//! Por la entrada estándar admite `activar`, `minimizar`, `restaurar`, `ocultar`, `mostrar`,
//! `completa`, `pestaña`, `cerrar`, `hoja`, `ocupada MS` y `liberar`. Se cierra con ella.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    laboratory::run();
}

#[cfg(target_os = "macos")]
mod laboratory {
    use std::cell::Cell;
    use std::io::{BufRead, Write};
    use std::process;
    use std::thread::{self, sleep};
    use std::time::Duration;

    use dispatch2::run_on_main;
    use gestor_core::{Action, Shortcuts};
    use gestor_platform::Service;
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSEvent,
        NSScreen, NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
        NSWindowDelegate, NSWindowOrderingMode, NSWindowStyleMask,
    };
    use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, ns_string};

    struct Weight {
        /// Lo que tarda cada cambio de tamaño.
        slow: Duration,
        /// Lo que se cuelga en el próximo.
        hang: Cell<Duration>,
    }

    define_class!(
        // SAFETY: NSWindow admite subclases, y esta no cambia nada delicado.
        #[unsafe(super(NSWindow))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Weight]
        struct LabWindow;

        impl LabWindow {
            /// Una ventana sin marco no recibe el teclado si no lo pide.
            #[unsafe(method(canBecomeKeyWindow))]
            fn can_become_key(&self) -> bool {
                !self.ignoresMouseEvents()
            }

            #[unsafe(method(canBecomeMainWindow))]
            fn can_become_main(&self) -> bool {
                !self.ignoresMouseEvents()
            }

            #[unsafe(method(keyDown:))]
            fn key_down(&self, event: &NSEvent) {
                say(&format!("tecla {}", event.keyCode()));
            }
        }

        unsafe impl NSObjectProtocol for LabWindow {}

        unsafe impl NSWindowDelegate for LabWindow {
            #[unsafe(method(windowDidMove:))]
            fn moved(&self, _: &NSNotification) {
                self.tell_frame();
            }

            #[unsafe(method(windowDidResize:))]
            fn resized(&self, _: &NSNotification) {
                let Weight { slow, hang } = self.ivars();
                sleep(*slow + hang.take());
                self.tell_frame();
            }

            #[unsafe(method(windowDidEnterFullScreen:))]
            fn full_screen(&self, _: &NSNotification) {
                say("a pantalla completa");
            }

            #[unsafe(method(windowDidExitFullScreen:))]
            fn back_from_full_screen(&self, _: &NSNotification) {
                say("de vuelta");
            }

            #[unsafe(method(windowDidMiniaturize:))]
            fn minimized(&self, _: &NSNotification) {
                say("minimizada");
            }

            #[unsafe(method(windowDidDeminiaturize:))]
            fn restored(&self, _: &NSNotification) {
                say("restaurada");
            }
        }
    );

    impl LabWindow {
        fn tell_frame(&self) {
            let NSRect { origin, size } = self.frame();
            let top = primary_height(self.mtm()) - origin.y - size.height;
            say(&format!(
                "pos {} {top} {} {}",
                origin.x, size.width, size.height
            ));
        }
    }

    fn say(text: &str) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{text}");
        let _ = out.flush();
    }

    fn primary_height(mtm: MainThreadMarker) -> f64 {
        NSScreen::screens(mtm).objectAtIndex(0).frame().size.height
    }

    fn option(name: &str) -> Option<String> {
        std::env::args()
            .find_map(|argument| Some(argument.strip_prefix(name)?.strip_prefix('=')?.to_owned()))
    }

    fn numbers(name: &str) -> Vec<f64> {
        option(name)
            .map(|text| text.split(',').map(|n| n.parse().unwrap()).collect())
            .unwrap_or_default()
    }

    fn milliseconds(name: &str) -> Duration {
        Duration::from_millis(option(name).map_or(0, |ms| ms.parse().unwrap()))
    }

    pub fn run() {
        let mtm = MainThreadMarker::new().unwrap();
        let application = NSApplication::sharedApplication(mtm);
        application.setActivationPolicy(NSApplicationActivationPolicy::Regular);

        let window = open(mtm);
        application.finishLaunching();
        activate(mtm);

        // Otro programa que ya tiene uno de los atajos.
        let service = option("atajo").map(|shortcut| {
            let service = Service::start(Duration::from_secs(1), |_, _| {}).unwrap();
            let mut busy = Shortcuts::default();
            for (action, text) in [
                (Action::Left, "Ctrl+Alt+Shift+F9"),
                (Action::Right, "Ctrl+Alt+Shift+F10"),
                (Action::Up, "Ctrl+Alt+Shift+F11"),
                (Action::Down, shortcut.as_str()),
                (Action::Maximize, "Ctrl+Alt+Shift+F8"),
            ] {
                busy = busy.with(action, text.parse().unwrap()).unwrap();
            }
            assert_eq!(service.set_shortcuts(Some(&busy)), []);
            service
        });
        say(&format!("ventana {}", window.windowNumber()));

        thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                match line.split_once(' ') {
                    Some(("ocupada", time)) => {
                        let time = Duration::from_millis(time.parse().unwrap());
                        run_on_main(move |_| sleep(time));
                    }
                    None if line == "activar" => run_on_main(activate),
                    None if line == "minimizar" => run_on_main(|mtm| {
                        main_window(mtm).miniaturize(None);
                    }),
                    None if line == "restaurar" => run_on_main(|mtm| {
                        main_window(mtm).deminiaturize(None);
                    }),
                    None if line == "ocultar" => run_on_main(|mtm| {
                        NSApplication::sharedApplication(mtm).hide(None);
                        say("oculta");
                    }),
                    None if line == "mostrar" => run_on_main(|mtm| {
                        NSApplication::sharedApplication(mtm).unhideWithoutActivation();
                        say("a la vista");
                    }),
                    // Ir y volver: su pantalla completa es otro escritorio.
                    None if line == "completa" => run_on_main(|mtm| {
                        let window = main_window(mtm);
                        window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
                        window.toggleFullScreen(None);
                    }),
                    None if line == "pestaña" => run_on_main(open_tab),
                    None if line == "cerrar" => run_on_main(|mtm| {
                        for window in NSApplication::sharedApplication(mtm).windows() {
                            window.close();
                        }
                        say("cerrada");
                    }),
                    None if line == "hoja" => run_on_main(open_sheet),
                    None if line == "liberar" => {
                        service.as_ref().unwrap().set_shortcuts(None);
                        say("libre");
                    }
                    _ => panic!("orden desconocida: {line}"),
                }
            }
            // La ventana se cierra cuando la prueba cierra la entrada estándar, aunque en
            // ese momento esté ocupada.
            process::exit(0);
        });
        application.run();
    }

    fn open(mtm: MainThreadMarker) -> Retained<LabWindow> {
        let style = option("estilo");
        let style = style.as_deref().unwrap_or("normal");
        let mask = match style {
            "normal" | "completa" => {
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable
            }
            "fija" => NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            "sinmarco" => NSWindowStyleMask::Borderless | NSWindowStyleMask::Resizable,
            "cubre" | "capa" => NSWindowStyleMask::Borderless,
            other => panic!("estilo desconocido: {other}"),
        };
        let [x, y, width, height] = match numbers("rect")[..] {
            [x, y, width, height] => [x, y, width, height],
            _ => [400.0, 200.0, 900.0, 700.0],
        };
        let frame = NSRect::new(
            NSPoint::new(x, primary_height(mtm) - y - height),
            NSSize::new(width, height),
        );

        let window = LabWindow::alloc(mtm).set_ivars(Weight {
            slow: milliseconds("lenta"),
            hang: Cell::new(Duration::ZERO),
        });
        let window: Retained<LabWindow> = unsafe {
            msg_send![
                super(window),
                initWithContentRect: frame,
                styleMask: mask,
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(ns_string!("Ventana de prueba de Gestor de Ventanas"));
        // Si no, macOS la abre creciendo, y durante un rato no mide lo que dice.
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
        if let [width, height] = numbers("min")[..] {
            window.setMinSize(NSSize::new(width, height));
        }
        if let [width, height] = numbers("celda")[..] {
            window.setResizeIncrements(NSSize::new(width, height));
        }
        window.setFrame_display(frame, true);
        if style == "capa" {
            // No dibuja nada y deja pasar el ratón, como las de algunas utilidades.
            window.setBackgroundColor(Some(&NSColor::clearColor()));
            window.setOpaque(false);
            window.setIgnoresMouseEvents(true);
        }
        window.makeKeyAndOrderFront(None);
        window.setDelegate(Some(ProtocolObject::from_ref(&*window)));
        window.ivars().hang.set(milliseconds("cuelgue"));
        if style == "completa" {
            window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
            window.toggleFullScreen(None);
        }
        window
    }

    fn main_window(mtm: MainThreadMarker) -> Retained<NSWindow> {
        NSApplication::sharedApplication(mtm)
            .windows()
            .objectAtIndex(0)
    }

    #[expect(deprecated, reason = "la alternativa pide macOS 14")]
    fn activate(mtm: MainThreadMarker) {
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        main_window(mtm).makeKeyAndOrderFront(None);
    }

    fn open_sheet(mtm: MainThreadMarker) {
        main_window(mtm).beginSheet_completionHandler(&another_window(mtm), None);
        say("hoja abierta");
    }

    /// Se abre delante, como en el Finder, y la primera queda oculta detrás. La ventana crece
    /// para que quepa la barra de pestañas, como en Terminal.
    fn open_tab(mtm: MainThreadMarker) {
        const BAR: f64 = 36.0;
        let tab = another_window(mtm);
        main_window(mtm).addTabbedWindow_ordered(&tab, NSWindowOrderingMode::Above);
        tab.makeKeyAndOrderFront(None);
        let mut frame = tab.frame();
        frame.origin.y -= BAR;
        frame.size.height += BAR;
        tab.setFrame_display(frame, true);
        say("pestaña abierta");
    }

    fn another_window(mtm: MainThreadMarker) -> Retained<NSWindow> {
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(300.0, 120.0)),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        // Vive hasta que se cierra el programa.
        std::mem::forget(window.clone());
        window
    }
}
