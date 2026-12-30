//! La ventana de Ajustes y de la guía. Se crea al abrirla y se destruye al cerrarla,
//! para no ocupar memoria mientras no se usa.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use gestor_core::{Monitor, Rect};
use gestor_platform::alert;
#[cfg(windows)]
use gestor_platform::is_administrator;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::NAME;

const LABEL: &str = "main";

const CANNOT_OPEN: &str = if cfg!(target_os = "macos") {
    "No se pudo abrir la ventana de Ajustes. Si vuelve a pasar, reinicia el equipo.\n\n\
     Mientras tanto, los atajos siguen funcionando."
} else {
    "No se pudo abrir la ventana de Ajustes.\n\nLa dibuja WebView2, un componente \
     de Microsoft que viene con Windows 11. Si vuelve a pasar, reinicia el equipo \
     o instala WebView2 otra vez desde la página de Microsoft.\n\nMientras tanto, \
     los atajos siguen funcionando."
};

/// Hay una ventana a medio crear. Si se pide otra vez mientras tanto, por ejemplo con
/// dos clics seguidos en el acceso directo, no debe aparecer una segunda.
static OPENING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
pub enum Page {
    Settings,
    Guide,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Page::Settings => "ajustes",
            Page::Guide => "guia",
        }
    }
}

pub fn show(app: &AppHandle, page: Page) {
    if OPENING.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        OPENING.store(false, Ordering::Release);
        let _ = window.emit("page", page.name());
        // Si todavía se está dibujando, se mostrará ella misma.
        if window.is_visible().unwrap_or(true) {
            bring_to_front(&window);
        }
        return;
    }
    // Crearla desde el hilo principal lo bloquearía.
    let app = app.clone();
    thread::spawn(move || {
        let created = create(&app, page);
        if created.is_err() {
            alert(NAME, CANNOT_OPEN);
        }
        OPENING.store(false, Ordering::Release);
        // La muestra la propia página cuando ya está dibujada. Si algo falla, al menos
        // que se vea.
        thread::sleep(Duration::from_secs(4));
        if let Ok(window) = created
            && !window.is_visible().unwrap_or(true)
        {
            bring_to_front(&window);
        }
    });
}

fn create(app: &AppHandle, page: Page) -> tauri::Result<WebviewWindow> {
    let url = WebviewUrl::App(format!("index.html#{}", page.name()).into());
    let builder = WebviewWindowBuilder::new(app, LABEL, url)
        .title(NAME)
        // Todo Ajustes a la vista, si cabe en la pantalla.
        .inner_size(760.0, 1250.0)
        .prevent_overflow()
        // Debe caber en un tercio de una pantalla corriente.
        .min_inner_size(400.0, 360.0)
        .center()
        .browser_accelerator_keys(false)
        .visible(false);
    #[cfg(windows)]
    let builder = if is_administrator() {
        // WebView2 no deja compartir su carpeta de datos con una copia sin permisos, y la
        // anterior puede tardar un momento en soltarla.
        builder.data_directory(app.path().app_local_data_dir()?.join("administrador"))
    } else {
        builder
    };
    // La página no guarda nada, así que tampoco hace falta dejar carpetas en el disco.
    #[cfg(target_os = "macos")]
    let builder = builder.incognito(true);
    builder.build()
}

pub fn bring_to_front(window: &WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

/// Vuelve a ponerla delante, si está abierta.
#[cfg(target_os = "macos")]
pub fn come_back(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        bring_to_front(&window);
    }
}

/// Pantalla en la que está la ventana.
pub fn monitor(app: &AppHandle) -> Monitor {
    let window = app.get_webview_window(LABEL);
    let monitor = window.and_then(|window| window.current_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        // Ya se cerró. No se va a dibujar nada, pero hay que contestar algo.
        let usual = Rect::new(0, 0, 1920, 1080);
        return Monitor {
            id: 0,
            bounds: usual,
            area: usual,
        };
    };
    let rect = |position: &PhysicalPosition<i32>, size: &PhysicalSize<u32>| {
        Rect::new(
            position.x,
            position.y,
            size.width as i32,
            size.height as i32,
        )
    };
    let area = monitor.work_area();
    Monitor {
        id: 0,
        bounds: rect(monitor.position(), monitor.size()),
        area: rect(&area.position, &area.size),
    }
}

/// Cuenta algo a la página, si está abierta.
pub fn tell<T: serde::Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.emit(event, payload);
    }
}
