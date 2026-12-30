//! Los dos hilos que atienden los atajos.
//!
//! El de entrada solo recibe avisos del sistema, anota el instante exacto de cada
//! uno y lo pasa al otro. El de ventanas los procesa en orden. Así, una aplicación
//! que tarda en moverse no altera los tiempos ni hace perder pulsaciones.

use std::cell::RefCell;
use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gestor_core::{Action, Engine, GridMode, Outcome, Press, Shortcuts, Work};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART, GetMessageW,
    MSG, OBJID_WINDOW, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WINEVENT_OUTOFCONTEXT,
    WM_APP, WM_HOTKEY,
};

use super::desktop::{
    WindowId, WindowsDesktop, active_window, system_wants_animations, wait_for_next_frame,
};
use super::hotkeys::{self, Hotkeys};
use super::use_physical_pixels;

/// Cada cuánto se vuelve a mirar si una aplicación ocupada ya responde.
const RETRY_EVERY: Duration = Duration::from_millis(15);

/// Lo que recibe el hilo de ventanas, en el orden en que ocurrió.
enum Event {
    Press(Press<WindowId>),
    Activated(WindowId),
    MovedByUser(WindowId),
    Timeout(Duration),
    GridMode(GridMode),
    Animated(bool),
    Reset,
}

/// Lo que recibe el hilo de entrada.
enum Command {
    Shortcuts(Option<Shortcuts>, Sender<Vec<Action>>),
    Quit,
}

/// Atiende los atajos mientras exista.
pub struct Service {
    input: InputThread,
    events: Sender<Event>,
}

struct InputThread {
    id: u32,
    commands: Sender<Command>,
    handle: Option<JoinHandle<()>>,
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

        let (commands, orders) = mpsc::channel();
        let (ready, id) = mpsc::channel();
        let forward = events.clone();
        let handle = thread::Builder::new()
            .name("atajos".into())
            .spawn(move || receive_input(ready, orders, forward))?;
        let id = id.recv().map_err(io::Error::other)?;

        Ok(Self {
            input: InputThread {
                id,
                commands,
                handle: Some(handle),
            },
            events,
        })
    }

    /// Registra estos atajos en lugar de los anteriores, o ninguno. Devuelve las
    /// acciones cuya combinación ya usa otro programa. Cierra la secuencia pendiente.
    pub fn set_shortcuts(&self, shortcuts: Option<&Shortcuts>) -> Vec<Action> {
        let (reply, taken) = mpsc::channel();
        self.input
            .send(Command::Shortcuts(shortcuts.cloned(), reply));
        let taken = taken.recv().unwrap_or_default();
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

    /// Anima los movimientos, salvo que Windows tenga desactivadas las animaciones.
    pub fn set_animated(&self, animated: bool) {
        let _ = self.events.send(Event::Animated(animated));
    }
}

impl InputThread {
    /// El hilo duerme esperando avisos del sistema: hay que mandarle uno para que
    /// mire si tiene órdenes.
    fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            let _ = unsafe { PostThreadMessageW(self.id, WM_APP, WPARAM(0), LPARAM(0)) };
        }
    }
}

impl Drop for InputThread {
    fn drop(&mut self) {
        self.send(Command::Quit);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

thread_local! {
    /// Windows llama a [`on_window_event`] sin contexto propio. Lo hace en el hilo de
    /// entrada, así que ahí se deja a dónde enviar los avisos.
    static EVENTS: RefCell<Option<Sender<Event>>> = const { RefCell::new(None) };
}

fn receive_input(ready: Sender<u32>, orders: Receiver<Command>, events: Sender<Event>) {
    prepare_thread();
    let clock = Instant::now();
    let mut hotkeys = Hotkeys::default();
    EVENTS.set(Some(events.clone()));
    let _hooks = [
        EventHook::new(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        EventHook::new(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
    ];

    let mut message = MSG::default();
    unsafe {
        // Crea la cola de mensajes antes de anunciar que ya se le puede escribir.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = ready.send(GetCurrentThreadId());
    }

    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_HOTKEY => {
                let at = clock.elapsed();
                let window = active_window();
                if let Some(action) = hotkeys::action(message.wParam.0) {
                    let _ = events.send(Event::Press(Press { action, at, window }));
                }
            }
            WM_APP => {
                for command in orders.try_iter() {
                    match command {
                        Command::Shortcuts(shortcuts, reply) => {
                            let _ = reply.send(hotkeys.replace(shortcuts.as_ref()));
                        }
                        Command::Quit => return,
                    }
                }
            }
            _ => {}
        }
    }
}

fn manage_windows(
    timeout: Duration,
    events: Receiver<Event>,
    mut on_outcome: impl FnMut(Action, Outcome),
) {
    prepare_thread();
    let mut engine = Engine::new(timeout);
    let mut desktop = WindowsDesktop::new();
    let mut animated = false;
    loop {
        let event = match engine.work() {
            Work::None => events.recv().map_err(Into::into),
            Work::Waiting => events.recv_timeout(RETRY_EVERY),
            Work::Moving => {
                wait_for_next_frame();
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
            Event::Press(press) => {
                engine.set_animated(animated && system_wants_animations());
                let outcome = engine.press(&mut desktop, press);
                on_outcome(press.action, outcome);
            }
            Event::Activated(window) => engine.window_activated(window),
            Event::MovedByUser(window) => engine.window_moved_by_user(window),
            Event::Timeout(timeout) => engine.set_timeout(timeout),
            Event::GridMode(mode) => engine.set_grid_mode(mode),
            Event::Animated(value) => animated = value,
            Event::Reset => engine.reset(),
        }
    }
}

/// Prioridad algo mayor, para que la respuesta siga siendo inmediata con el equipo
/// ocupado. Ambos hilos pasan casi todo el tiempo dormidos.
fn prepare_thread() {
    use_physical_pixels();
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
}

/// Suscripción a los avisos de Windows sobre ventanas.
struct EventHook(HWINEVENTHOOK);

impl EventHook {
    fn new(first: u32, last: u32) -> Self {
        Self(unsafe {
            SetWinEventHook(
                first,
                last,
                None,
                Some(on_window_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        })
    }
}

impl Drop for EventHook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

unsafe extern "system" fn on_window_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    let Some(window) = WindowId::root_of(hwnd) else {
        return;
    };
    let event = match event {
        EVENT_SYSTEM_FOREGROUND => Event::Activated(window),
        _ => Event::MovedByUser(window),
    };
    EVENTS.with_borrow(|events| {
        if let Some(events) = events {
            let _ = events.send(event);
        }
    });
}
