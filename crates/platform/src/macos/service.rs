//! Los dos hilos que atienden los atajos.
//!
//! macOS entrega los avisos al hilo principal. Ahí solo se anota el instante exacto de
//! cada uno y qué ventana estaba activa, y se pasan al hilo de ventanas, que los procesa
//! en orden. Así, una aplicación que tarda en moverse no altera los tiempos ni hace
//! perder pulsaciones.

use std::cell::RefCell;
use std::ffi::c_void;
use std::io;
use std::ptr::{NonNull, null_mut};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use block2::RcBlock;
use dispatch2::run_on_main;
use gestor_core::{Action, Engine, GridMode, Outcome, Press, Shortcuts, Work};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSRunningApplication, NSWindow, NSWindowDidBecomeKeyNotification, NSWindowDidMoveNotification,
    NSWindowDidResizeNotification, NSWorkspace, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification,
};
use objc2_application_services::{AXObserver, AXUIElement};
use objc2_core_foundation::CFString;
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType, CGMouseButton};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNotificationName, NSQualityOfService, NSThread,
};

use super::carbon::*;
use super::desktop::{
    MacDesktop, Scene, WindowId, front_application, own_pid, system_wants_animations,
};
use super::element::{Element, Notices};
use super::hotkeys::{self, Hotkeys};

/// Cada cuánto se vuelve a mirar si una aplicación ocupada ya responde.
const RETRY_EVERY: Duration = Duration::from_millis(15);

/// Lo que tarda como mucho una aplicación en avisar de que su ventana cambió.
const ECHO: Duration = Duration::from_millis(250);

const FOCUS_CHANGED: &str = "AXFocusedWindowChanged";
const MOVED: &str = "AXWindowMoved";
const RESIZED: &str = "AXWindowResized";

/// Lo que recibe el hilo de ventanas, en el orden en que ocurrió.
enum Event {
    Press(Press<WindowId>, Scene),
    Activated(WindowId),
    Dragged(WindowId, Instant),
    Timeout(Duration),
    GridMode(GridMode),
    Animated(bool),
    Reset,
}

/// Atiende los atajos mientras exista. Solo puede haber uno en el programa.
pub struct Service {
    events: Sender<Event>,
}

impl Service {
    /// Arranca sin ningún atajo registrado. `on_outcome` se llama desde el hilo de
    /// ventanas después de cada pulsación.
    pub fn start(
        timeout: Duration,
        on_outcome: impl FnMut(Action, Outcome) + Send + 'static,
    ) -> io::Result<Self> {
        let (events, received) = mpsc::channel();
        thread::Builder::new()
            .name("ventanas".into())
            .spawn(move || manage_windows(timeout, received, on_outcome))?;
        let forward = events.clone();
        run_on_main(|_| {
            INPUT.set(Some(Input::start(forward)?));
            Ok::<_, io::Error>(())
        })?;
        Ok(Self { events })
    }

    /// Registra estos atajos en lugar de los anteriores, o ninguno. Devuelve las
    /// acciones cuya combinación ya usa otro programa. Cierra la secuencia pendiente.
    pub fn set_shortcuts(&self, shortcuts: Option<&Shortcuts>) -> Vec<Action> {
        let taken = run_on_main(|_| {
            with_input(|input| input.hotkeys.replace(shortcuts)).unwrap_or_default()
        });
        let _ = self.events.send(Event::Reset);
        taken
    }

    /// Cambia el tiempo entre pulsaciones. Cierra la secuencia pendiente.
    pub fn set_timeout(&self, timeout: Duration) {
        let _ = self.events.send(Event::Timeout(timeout));
    }

    /// Cambia las cuadrículas que se usan. Cierra la secuencia pendiente.
    pub fn set_grid_mode(&self, mode: GridMode) {
        let _ = self.events.send(Event::GridMode(mode));
    }

    /// Anima los movimientos, salvo que en macOS esté activado «Reducir movimiento».
    pub fn set_animated(&self, animated: bool) {
        let _ = self.events.send(Event::Animated(animated));
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        run_on_main(|_| drop(INPUT.take()));
    }
}

thread_local! {
    /// macOS llama a las funciones de aviso sin contexto propio. Lo hace en el hilo
    /// principal, así que ahí se deja lo que necesitan.
    static INPUT: RefCell<Option<Input>> = const { RefCell::new(None) };
}

fn with_input<T>(action: impl FnOnce(&mut Input) -> T) -> Option<T> {
    INPUT.with_borrow_mut(|input| input.as_mut().map(action))
}

/// Lo que hace el hilo principal.
struct Input {
    clock: Instant,
    events: Sender<Event>,
    hotkeys: Hotkeys,
    /// Aplicación activa, si admitió la suscripción a los avisos de sus ventanas.
    watched: Option<(i32, Notices)>,
    _handler: HotkeyHandler,
    _observers: [Observer; 4],
}

impl Input {
    fn start(events: Sender<Event>) -> io::Result<Self> {
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        let own = NSNotificationCenter::defaultCenter();
        let mut input = Self {
            clock: Instant::now(),
            events,
            hotkeys: Hotkeys::default(),
            watched: None,
            _handler: HotkeyHandler::install()?,
            // Accesibilidad no avisa de las ventanas propias. AppKit, sí.
            _observers: unsafe {
                [
                    Observer::new(
                        &workspace,
                        NSWorkspaceDidActivateApplicationNotification,
                        application_activated,
                    ),
                    Observer::new(&own, NSWindowDidBecomeKeyNotification, |notification| {
                        send(Event::Activated(
                            own_window(notification).unwrap_or(WindowId::NONE),
                        ));
                    }),
                    Observer::new(&own, NSWindowDidMoveNotification, own_window_changed),
                    Observer::new(&own, NSWindowDidResizeNotification, own_window_changed),
                ]
            },
        };
        input.watch_front_application();
        Ok(input)
    }

    /// Se suscribe a los avisos de la aplicación activa, si no lo estaba ya.
    fn watch_front_application(&mut self) {
        let front = front_application();
        if front == self.watched.as_ref().map(|(pid, _)| *pid) {
            return;
        }
        // Si está ocupada o falta el permiso no se puede. Se intentará en la próxima
        // pulsación.
        self.watched = front.filter(|pid| *pid != own_pid()).and_then(|pid| {
            let notices =
                Notices::subscribe(pid, &[FOCUS_CHANGED, MOVED, RESIZED], Some(on_notice));
            Some((pid, notices.ok()?))
        });
    }
}

fn send(event: Event) {
    with_input(|input| {
        let _ = input.events.send(event);
    });
}

/// Función a la que macOS avisa cuando se pulsa un atajo.
struct HotkeyHandler(EventHandlerRef);

impl HotkeyHandler {
    fn install() -> io::Result<Self> {
        let pressed = EventTypeSpec {
            eventClass: kEventClassKeyboard,
            eventKind: kEventHotKeyPressed,
        };
        let mut handler = null_mut();
        let status = unsafe {
            InstallEventHandler(
                GetEventDispatcherTarget(),
                on_hotkey,
                1,
                &pressed,
                null_mut(),
                &mut handler,
            )
        };
        if status == noErr {
            Ok(Self(handler))
        } else {
            Err(io::Error::from_raw_os_error(status))
        }
    }
}

impl Drop for HotkeyHandler {
    fn drop(&mut self) {
        let _ = unsafe { RemoveEventHandler(self.0) };
    }
}

unsafe extern "C-unwind" fn on_hotkey(
    _: EventHandlerCallRef,
    event: EventRef,
    _: *mut c_void,
) -> OSStatus {
    let mut id = EventHotKeyID::default();
    let status = unsafe {
        GetEventParameter(
            event,
            kEventParamDirectObject,
            typeEventHotKeyID,
            null_mut(),
            size_of::<EventHotKeyID>(),
            null_mut(),
            (&raw mut id).cast(),
        )
    };
    let Some(action) = hotkeys::action(id.id).filter(|_| status == noErr) else {
        return eventNotHandledErr;
    };
    // El aviso pudo esperar a que este hilo terminara otra cosa.
    let late = unsafe { GetCurrentEventTime() - GetEventTime(event) };
    let late = Duration::try_from_secs_f64(late).unwrap_or_default();
    let at = Instant::now() - late;
    let scene = Scene::now();
    with_input(|input| {
        let press = Press {
            action,
            at: at.saturating_duration_since(input.clock),
            window: scene.window(),
        };
        let _ = input.events.send(Event::Press(press, scene));
        input.watch_front_application();
    });
    noErr
}

fn application_activated(notification: &NSNotification) {
    let activated = notification
        .userInfo()
        .and_then(|info| info.objectForKey(unsafe { NSWorkspaceApplicationKey }))
        .and_then(|application| application.downcast::<NSRunningApplication>().ok())
        .map(|application| application.processIdentifier());
    // Si ya hay otra delante, el aviso llega tarde: se pasó por una ventana que no se sabe
    // cuál es.
    let window = (activated == front_application())
        .then(|| Scene::now().window())
        .flatten()
        .unwrap_or(WindowId::NONE);
    with_input(|input| {
        let _ = input.events.send(Event::Activated(window));
        input.watch_front_application();
    });
}

/// Aviso de la aplicación activa sobre una de sus ventanas.
unsafe extern "C-unwind" fn on_notice(
    _: NonNull<AXObserver>,
    element: NonNull<AXUIElement>,
    name: NonNull<CFString>,
    _: *mut c_void,
) {
    let window = || WindowId::of(&unsafe { Element::from_notice(element) }.main());
    if unsafe { name.as_ref() }.to_string() == FOCUS_CHANGED {
        send(Event::Activated(window().unwrap_or(WindowId::NONE)));
    } else if is_dragging()
        && let Some(window) = window()
    {
        send(Event::Dragged(window, Instant::now()));
    }
}

fn own_window(notification: &NSNotification) -> Option<WindowId> {
    let window = notification.object()?.downcast::<NSWindow>().ok()?;
    WindowId::own(&window)
}

fn own_window_changed(notification: &NSNotification) {
    if is_dragging()
        && let Some(window) = own_window(notification)
    {
        send(Event::Dragged(window, Instant::now()));
    }
}

/// El botón del ratón está pulsado, o se acaba de soltar. Distingue lo que hace el usuario
/// de lo que hace este programa, porque macOS avisa igual de las dos cosas.
fn is_dragging() -> bool {
    let state = CGEventSourceStateID::CombinedSessionState;
    let released = CGEventSource::seconds_since_last_event_type(state, CGEventType::LeftMouseUp);
    CGEventSource::button_state(state, CGMouseButton::Left) || released < ECHO.as_secs_f64()
}

/// Suscripción a un aviso de macOS.
struct Observer {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Observer {
    /// # Safety
    ///
    /// Los avisos con ese nombre deben llegar al hilo principal.
    unsafe fn new(
        center: &Retained<NSNotificationCenter>,
        name: &NSNotificationName,
        action: impl Fn(&NSNotification) + 'static,
    ) -> Self {
        let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
            action(unsafe { notification.as_ref() });
        });
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        Self {
            center: center.clone(),
            token,
        }
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        unsafe { self.center.removeObserver(self.token.as_ref()) };
    }
}

fn manage_windows(
    timeout: Duration,
    events: Receiver<Event>,
    mut on_outcome: impl FnMut(Action, Outcome),
) {
    // Para que la respuesta siga siendo inmediata con el equipo ocupado. Pasa casi todo el
    // tiempo dormido.
    NSThread::currentThread().setQualityOfService(NSQualityOfService::UserInteractive);
    let mut engine = Engine::new(timeout);
    let mut desktop = MacDesktop::new();
    let mut animated = false;
    loop {
        let event = match engine.work() {
            Work::None => {
                desktop.rest();
                events.recv().map_err(Into::into)
            }
            Work::Waiting => events.recv_timeout(RETRY_EVERY),
            Work::Moving => {
                desktop.wait_for_next_frame();
                events.recv_timeout(Duration::ZERO)
            }
        };
        let event = match event {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => {
                engine.advance(&mut desktop);
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        match event {
            Event::Press(press, scene) => autoreleasepool(|_| {
                desktop.enter(scene);
                engine.set_animated(animated && system_wants_animations());
                let outcome = engine.press(&mut desktop, press);
                on_outcome(press.action, outcome);
            }),
            Event::Activated(window) => engine.window_activated(window),
            // Con el ratón pulsado, un cambio propio parecería un arrastre.
            Event::Dragged(window, at)
                if desktop.touched(window).is_some_and(|t| at < t + ECHO) => {}
            Event::Dragged(window, _) => engine.window_moved_by_user(window),
            Event::Timeout(timeout) => engine.set_timeout(timeout),
            Event::GridMode(mode) => engine.set_grid_mode(mode),
            Event::Animated(value) => animated = value,
            Event::Reset => engine.reset(),
        }
    }
}
