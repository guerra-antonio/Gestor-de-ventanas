//! Icono de la bandeja y su menú.

use gestor_platform::{small_icon_size, taskbar_is_light, watch_taskbar_theme};
use tauri::image::Image;
use tauri::menu::MenuBuilder;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, include_image};

use crate::NAME;
use crate::window::{self, Page};

const ID: &str = "bandeja";

/// Lado en píxeles, para la barra oscura y para la clara. Con el tamaño justo, Windows
/// no tiene que reducirlo y se ve nítido.
static ICONS: [(u32, Image<'static>, Image<'static>); 7] = [
    (
        16,
        include_image!("icons/bandeja/oscura-16.png"),
        include_image!("icons/bandeja/clara-16.png"),
    ),
    (
        20,
        include_image!("icons/bandeja/oscura-20.png"),
        include_image!("icons/bandeja/clara-20.png"),
    ),
    (
        24,
        include_image!("icons/bandeja/oscura-24.png"),
        include_image!("icons/bandeja/clara-24.png"),
    ),
    (
        28,
        include_image!("icons/bandeja/oscura-28.png"),
        include_image!("icons/bandeja/clara-28.png"),
    ),
    (
        32,
        include_image!("icons/bandeja/oscura-32.png"),
        include_image!("icons/bandeja/clara-32.png"),
    ),
    (
        40,
        include_image!("icons/bandeja/oscura-40.png"),
        include_image!("icons/bandeja/clara-40.png"),
    ),
    (
        48,
        include_image!("icons/bandeja/oscura-48.png"),
        include_image!("icons/bandeja/clara-48.png"),
    ),
];

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let menu = MenuBuilder::new(app)
        .text("ajustes", "Ajustes")
        .text("guia", "Guía de atajos")
        .separator()
        .text("salir", "Salir")
        .build()?;
    TrayIconBuilder::with_id(ID)
        .icon(icon())
        .tooltip(NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "ajustes" => window::show(app, Page::Settings),
            "guia" => window::show(app, Page::Guide),
            "salir" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::show(tray.app_handle(), Page::Settings);
            }
        })
        .build(app)?;

    let app = app.clone();
    watch_taskbar_theme(move || {
        if let Some(tray) = app.tray_by_id(ID) {
            let _ = tray.set_icon(Some(icon()));
        }
    });
    Ok(())
}

/// El que corresponde al color de la barra de tareas y a la escala de la pantalla.
fn icon() -> Image<'static> {
    let size = small_icon_size();
    let (_, on_dark, on_light) = ICONS
        .iter()
        .find(|(side, ..)| *side >= size)
        .unwrap_or(&ICONS[ICONS.len() - 1]);
    if taskbar_is_light() {
        on_light.clone()
    } else {
        on_dark.clone()
    }
}
