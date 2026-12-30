//! Une los ajustes guardados, los hilos que mueven las ventanas y lo que se ve en
//! Ajustes.

use std::error::Error;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;
#[cfg(windows)]
use std::{env, process::Command};

use gestor_core::{
    Action, DEFAULT_TIMEOUT_MS, GridMode, Key, MAX_TIMEOUT_MS, MIN_TIMEOUT_MS, Monitor, Outcome,
    Refusal, Settings, SettingsStore, Shortcut, ShortcutError, Shortcuts, clamp_timeout_ms,
};
use gestor_platform::{
    Service, Startup, StartupError, StartupMode, notify, system_wants_animations, typed_text,
};
#[cfg(target_os = "macos")]
use gestor_platform::{
    check_permission, has_permission, open_permission_settings, permission_is_override,
    request_permission, system_settings_name,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::NAME;
use crate::guide::{self, Section, Zone};
use crate::window::{self, Page};
#[cfg(windows)]
use {crate::RESTART, gestor_platform::is_administrator};

pub struct App {
    handle: AppHandle,
    store: SettingsStore,
    service: Service,
    startup: Startup,
    current: Mutex<Current>,
}

struct Current {
    settings: Settings,
    /// Acciones cuya combinación ya usa otro programa.
    taken: Vec<Action>,
}

/// Lo que no cambia mientras la ventana está abierta.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    version: &'static str,
    min_timeout_ms: u32,
    max_timeout_ms: u32,
    default_timeout_ms: u32,
    first_time: bool,
    modifiers: [&'static str; 4],
    /// Ajustes del Sistema, con el nombre que tiene en este Mac.
    #[cfg(target_os = "macos")]
    system_settings: String,
    /// Cómo se da ahí el permiso para mover ventanas.
    #[cfg(target_os = "macos")]
    permission_steps: String,
}

/// Lo que puede cambiar. Cada orden devuelve cómo queda todo.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    timeout_ms: u32,
    grid_mode: GridMode,
    screen: Screen,
    guide: Vec<Section>,
    animated: bool,
    system_animates: bool,
    shortcuts: Vec<ShortcutView>,
    at_login: bool,
    #[cfg(windows)]
    administrator: bool,
    #[cfg(windows)]
    can_be_administrator: bool,
    #[cfg(windows)]
    is_administrator: bool,
    /// macOS le deja mover las ventanas de otros programas.
    #[cfg(target_os = "macos")]
    permitted: bool,
}

/// Cómo es la pantalla en la que está Ajustes.
#[derive(Serialize)]
pub struct Screen {
    /// Es ultrawide.
    wide: bool,
    /// Ancho entre alto, para dibujarla con su forma.
    aspect: f64,
}

impl From<&Monitor> for Screen {
    fn from(monitor: &Monitor) -> Self {
        Self {
            wide: GridMode::Auto.is_ultrawide(&monitor.bounds),
            aspect: f64::from(monitor.area.width) / f64::from(monitor.area.height),
        }
    }
}

#[derive(Serialize)]
struct ShortcutView {
    action: Action,
    name: &'static str,
    keys: Vec<String>,
    /// Es la combinación inicial.
    original: bool,
    /// La usa otro programa, así que no funciona.
    taken: bool,
}

/// Lo que pasó con una pulsación, para la pantalla de prueba de la guía.
#[derive(Clone, Serialize)]
struct Report {
    action: Action,
    zone: Option<Zone>,
    message: Option<&'static str>,
}

impl App {
    pub fn start(handle: &AppHandle, startup: Startup) -> Result<Self, Box<dyn Error>> {
        let folder = handle.path().config_dir()?.join(NAME);
        let store = SettingsStore::new(folder.join("ajustes.json"));
        let settings = store.load();
        let service = Service::start(settings.timeout(), reporter(handle.clone()))?;
        service.set_grid_mode(settings.grid_mode);
        service.set_animated(settings.animated);
        let taken = service.set_shortcuts(Some(&settings.shortcuts));
        Ok(Self {
            handle: handle.clone(),
            store,
            service,
            startup,
            current: Mutex::new(Current { settings, taken }),
        })
    }

    pub fn is_welcomed(&self) -> bool {
        self.lock().settings.welcomed
    }

    /// Avisa al arrancar de los atajos que no van a funcionar.
    pub fn warn_about_taken_shortcuts(&self) {
        let current = self.lock();
        let taken: Vec<String> = current
            .taken
            .iter()
            .map(|action| describe(&current.settings.shortcuts.get(*action)))
            .collect();
        if !taken.is_empty() {
            warn(
                &self.handle,
                "Hay atajos que ya usa otro programa",
                format!("{}. Puedes elegir otros en Ajustes.", taken.join(", ")),
                show_settings,
            );
        }
    }

    /// Vuelve a atender los atajos después de grabar uno.
    pub fn resume_shortcuts(&self) {
        let mut current = self.lock();
        current.taken = self
            .service
            .set_shortcuts(Some(&current.settings.shortcuts));
    }

    fn view(&self) -> View {
        // Esto lo contesta el hilo principal, que podría estar esperando los ajustes. Por
        // eso va antes de tomarlos.
        let monitor = window::monitor(&self.handle);
        let mut current = self.lock();
        if !current.taken.is_empty() {
            // Quizá el otro programa ya se cerró.
            current.taken = self
                .service
                .set_shortcuts(Some(&current.settings.shortcuts));
        }
        let original = Shortcuts::default();
        let shortcuts = current
            .settings
            .shortcuts
            .iter()
            .map(|(action, shortcut)| ShortcutView {
                action,
                name: name(action),
                keys: keys(&shortcut),
                original: shortcut == original.get(action),
                taken: current.taken.contains(&action),
            })
            .collect();
        let mode = self.startup.mode();
        let grid_mode = current.settings.grid_mode;
        View {
            timeout_ms: current.settings.timeout_ms,
            grid_mode,
            screen: Screen::from(&monitor),
            guide: guide::sections(grid_mode.is_ultrawide(&monitor.bounds)),
            animated: current.settings.animated,
            system_animates: system_wants_animations(),
            shortcuts,
            at_login: mode.at_login,
            #[cfg(windows)]
            administrator: mode.administrator,
            #[cfg(windows)]
            can_be_administrator: self.startup.can_be_administrator(),
            #[cfg(windows)]
            is_administrator: is_administrator(),
            #[cfg(target_os = "macos")]
            permitted: has_permission(),
        }
    }

    /// Cambia los ajustes y los guarda. Aunque no se puedan guardar, quedan cambiados
    /// hasta que se cierre el programa.
    fn change(&self, edit: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut current = self.lock();
        let before = current.settings.clone();
        edit(&mut current.settings);
        if current.settings == before {
            return Ok(());
        }
        self.store.save(&current.settings).map_err(|_| {
            "No se pudo guardar el cambio: se perderá cuando se cierre el programa.".to_owned()
        })
    }

    /// Cambia un atajo mientras están en pausa. Si la combinación no sirve, todo sigue
    /// como estaba, a la espera de otra.
    fn change_shortcut(&self, action: Action, text: &str) -> Result<(), String> {
        let shortcut: Shortcut = text.parse().map_err(explain)?;
        if let Some(typed) = typed_text(&shortcut) {
            return Err(format!(
                "{} escribe «{typed}» en tu teclado. Elige otra combinación.",
                describe(&shortcut)
            ));
        }
        let shortcuts = self
            .lock()
            .settings
            .shortcuts
            .with(action, shortcut)
            .map_err(explain)?;
        let taken = self.service.set_shortcuts(Some(&shortcuts));
        if taken.contains(&action) {
            self.service.set_shortcuts(None);
            return Err(format!(
                "{} ya lo usa {SYSTEM} u otro programa. Elige otra combinación.",
                describe(&shortcut)
            ));
        }
        self.lock().taken = taken;
        self.change(|settings| settings.shortcuts = shortcuts)
    }

    fn set_startup(&self, mode: StartupMode) -> Result<(), String> {
        self.startup.set_mode(mode).map_err(|error| match error {
            StartupError::Cancelled if cfg!(target_os = "macos") => {
                "Está desactivado en macOS. Actívalo en la ventana que se acaba de abrir.".into()
            }
            StartupError::Cancelled => "No se cambió nada: hacía falta tu permiso.".into(),
            StartupError::Failed => format!("{SYSTEM} no dejó hacer el cambio."),
        })
    }

    /// Se cierra y se vuelve a abrir, para estrenar los permisos.
    #[cfg(windows)]
    fn restart(&self) {
        let reopened =
            env::current_exe().and_then(|program| Command::new(program).arg(RESTART).spawn());
        if reopened.is_ok() {
            self.handle.exit(0);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Current> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[tauri::command(async)]
pub fn info(app: State<'_, App>) -> Info {
    Info {
        version: env!("CARGO_PKG_VERSION"),
        min_timeout_ms: MIN_TIMEOUT_MS,
        max_timeout_ms: MAX_TIMEOUT_MS,
        default_timeout_ms: DEFAULT_TIMEOUT_MS,
        first_time: !app.is_welcomed(),
        modifiers: MODIFIERS,
        #[cfg(target_os = "macos")]
        system_settings: system_settings_name(),
        #[cfg(target_os = "macos")]
        permission_steps: permission_steps(),
    }
}

#[tauri::command(async)]
pub fn view(app: State<'_, App>) -> View {
    app.view()
}

/// Para saber si Ajustes cambió de pantalla. Lo pregunta cada vez que se mueve, y pedir
/// `view` podría cerrar la secuencia de flechas que la está moviendo.
#[tauri::command(async)]
pub fn screen(app: State<'_, App>) -> Screen {
    Screen::from(&window::monitor(&app.handle))
}

/// La página ya está dibujada: se puede enseñar la ventana.
#[tauri::command(async)]
pub fn ready(app: State<'_, App>, window: WebviewWindow) -> Result<(), String> {
    window::bring_to_front(&window);
    app.change(|settings| settings.welcomed = true)
}

#[tauri::command(async)]
pub fn set_timeout(app: State<'_, App>, milliseconds: u32) -> Result<View, String> {
    let milliseconds = clamp_timeout_ms(milliseconds);
    let timeout = Duration::from_millis(milliseconds.into());
    app.service.set_timeout(timeout);
    app.change(|settings| settings.timeout_ms = milliseconds)?;
    Ok(app.view())
}

#[tauri::command(async)]
pub fn set_grid_mode(app: State<'_, App>, mode: GridMode) -> Result<View, String> {
    app.service.set_grid_mode(mode);
    app.change(|settings| settings.grid_mode = mode)?;
    Ok(app.view())
}

#[tauri::command(async)]
pub fn set_animated(app: State<'_, App>, animated: bool) -> Result<View, String> {
    app.service.set_animated(animated);
    app.change(|settings| settings.animated = animated)?;
    Ok(app.view())
}

/// Deja de atender los atajos mientras se graba uno: si no, moverían la ventana en vez
/// de llegar a la página.
#[tauri::command(async)]
pub fn pause_shortcuts(app: State<'_, App>) {
    app.service.set_shortcuts(None);
}

#[tauri::command(async)]
pub fn resume_shortcuts(app: State<'_, App>) -> View {
    app.resume_shortcuts();
    app.view()
}

#[tauri::command(async)]
pub fn set_shortcut(app: State<'_, App>, action: Action, shortcut: String) -> Result<View, String> {
    app.change_shortcut(action, &shortcut)?;
    Ok(app.view())
}

#[tauri::command(async)]
pub fn reset_shortcuts(app: State<'_, App>) -> Result<View, String> {
    let saved = app.change(|settings| settings.shortcuts = Shortcuts::default());
    app.resume_shortcuts();
    saved.map(|()| app.view())
}

#[cfg(windows)]
#[tauri::command(async)]
pub fn set_startup(
    app: State<'_, App>,
    at_login: bool,
    administrator: bool,
) -> Result<View, String> {
    app.set_startup(StartupMode {
        at_login,
        administrator,
    })?;
    if administrator && !is_administrator() {
        app.restart();
    }
    Ok(app.view())
}

#[cfg(target_os = "macos")]
#[tauri::command(async)]
pub fn set_startup(app: State<'_, App>, at_login: bool) -> Result<View, String> {
    app.set_startup(StartupMode { at_login })?;
    Ok(app.view())
}

#[cfg(target_os = "macos")]
#[tauri::command(async)]
pub fn ask_for_permission() {
    request_permission();
}

#[cfg(target_os = "macos")]
fn permission_steps() -> String {
    let settings = system_settings_name();
    if permission_is_override() {
        format!(
            "Pulsa el botón y, en la lista que se abre en {settings}, pulsa +. Elige «{NAME}» y \
             después «Anular protecciones del sistema»: así llama ahora macOS a este permiso."
        )
    } else {
        format!(
            "Pulsa el botón y activa «{NAME}» en {settings}, Privacidad y seguridad, \
             Accesibilidad."
        )
    }
}

/// Cuenta lo que pasa con cada pulsación a la guía, si está abierta. La primera vez que
/// falta permiso lo explica.
fn reporter(app: AppHandle) -> impl FnMut(Action, Outcome) + Send + 'static {
    let mut warned = false;
    move |action, outcome| {
        window::tell(&app, "outcome", Report::new(action, outcome));
        if outcome == Outcome::Refused(Refusal::AccessDenied) && !warned {
            warned = true;
            explain_refusal(&app);
        }
    }
}

#[cfg(windows)]
fn explain_refusal(app: &AppHandle) {
    warn(
        app,
        "Windows protege esa ventana",
        "Es de un programa abierto como administrador. En Ajustes puedes dar permiso \
         para mover también esas."
            .into(),
        show_settings,
    );
}

#[cfg(target_os = "macos")]
fn explain_refusal(app: &AppHandle) {
    if !has_permission() {
        check_permission();
        return show_settings(app);
    }
    warn(
        app,
        "macOS protege esa ventana",
        format!(
            "Es de una aplicación que no está entre las que permitiste. Puedes añadirla en {}.",
            system_settings_name()
        ),
        |_| open_permission_settings(),
    );
}

fn show_settings(app: &AppHandle) {
    window::show(app, Page::Settings);
}

impl Report {
    fn new(action: Action, outcome: Outcome) -> Self {
        let (zone, message) = match outcome {
            Outcome::Placed { placement, .. } => (Some(Zone::of(placement)), None),
            Outcome::Maximized => (Some(Zone::full()), None),
            Outcome::Restored => (None, Some("Vuelve a donde estaba")),
            Outcome::Ignored => (None, Some("No hay ninguna ventana que mover")),
            Outcome::Refused(Refusal::AccessDenied) => (None, Some(ACCESS_DENIED)),
            Outcome::Refused(Refusal::Failed) => (None, Some("Esa ventana no se deja mover")),
        };
        Self {
            action,
            zone,
            message,
        }
    }
}

/// Muestra un aviso del sistema que se puede pulsar. En otro hilo, porque puede tardar y
/// nada debe retrasar la siguiente flecha.
fn warn(app: &AppHandle, title: &'static str, text: String, on_click: fn(&AppHandle)) {
    let app = app.clone();
    thread::spawn(move || {
        let id = app.config().identifier.clone();
        // Si el programa no está instalado, el sistema no lo enseña. En Ajustes sí se ve.
        let _ = notify(&id, title, &text, move || on_click(&app));
    });
}

const SYSTEM: &str = if cfg!(target_os = "macos") {
    "macOS"
} else {
    "Windows"
};

const ACCESS_DENIED: &str = if cfg!(target_os = "macos") {
    "macOS la protege: falta tu permiso"
} else {
    "Windows la protege: es de un programa de administrador"
};

const MODIFIERS: [&str; 4] = if cfg!(target_os = "macos") {
    ["⌃", "⌥", "⇧", "⌘"]
} else {
    ["Ctrl", "Alt", "Mayús", "Windows"]
};

fn keys(shortcut: &Shortcut) -> Vec<String> {
    let pressed = [shortcut.ctrl, shortcut.alt, shortcut.shift, shortcut.meta];
    MODIFIERS
        .into_iter()
        .zip(pressed)
        .filter(|(_, pressed)| *pressed)
        .map(|(name, _)| name.to_owned())
        .chain([label(shortcut.key)])
        .collect()
}

fn label(key: Key) -> String {
    match key {
        // Así la escribe macOS en sus menús.
        Key::Enter if cfg!(target_os = "macos") => "↩".into(),
        _ => key.label(),
    }
}

/// Como en los menús de cada sistema: «Ctrl + Alt + ←» o «⌃⌥←».
fn describe(shortcut: &Shortcut) -> String {
    let separator = if cfg!(target_os = "macos") { "" } else { " + " };
    keys(shortcut).join(separator)
}

fn name(action: Action) -> &'static str {
    match action {
        Action::Left => "Izquierda",
        Action::Right => "Derecha",
        Action::Up => "Arriba",
        Action::Down => "Abajo",
        Action::Maximize => "Maximizar y volver",
    }
}

fn explain(error: ShortcutError) -> String {
    match error {
        ShortcutError::NeedsModifier => format!(
            "Añade {}, {} o {}: sola, esa tecla dejaría de servir para escribir.",
            MODIFIERS[0], MODIFIERS[1], MODIFIERS[3]
        ),
        ShortcutError::UnsupportedKey(_) => format!(
            "Esa tecla no se puede usar. Prueba con una letra, un número, una flecha o F1 a F{}.",
            // Ningún teclado de Mac tiene más.
            if cfg!(target_os = "macos") { 20 } else { 24 }
        ),
        ShortcutError::UsedBy(action) => format!("Ya la usas para «{}».", name(action)),
    }
}
