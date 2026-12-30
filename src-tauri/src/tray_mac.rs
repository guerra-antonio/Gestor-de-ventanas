//! Icono de la barra de menús de un Mac.

use gestor_platform::has_permission;
use tauri::image::Image;
use tauri::menu::{Menu, MenuBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Wry, include_image};

use crate::NAME;
use crate::window::{self, Page};

const ID: &str = "barra";

/// Solo cuenta la forma: el color lo pone macOS según el fondo.
static ICON: Image<'static> = include_image!("icons/bandeja/mac.png");
/// Sin ninguna columna destacada, porque no puede mover nada.
static ICON_WITHOUT_PERMISSION: Image<'static> =
    include_image!("icons/bandeja/mac-sin-permiso.png");

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let permitted = has_permission();
    TrayIconBuilder::with_id(ID)
        .icon_templated(icon(permitted))
        .tooltip(NAME)
        .menu(&menu(app, permitted)?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "permiso" | "ajustes" => window::show(app, Page::Settings),
            "guia" => window::show(app, Page::Guide),
            "salir" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/// Mientras falta el permiso, el icono está apagado y el menú lo dice.
pub fn show_permission(app: &AppHandle, permitted: bool) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id(ID) else {
        return Ok(());
    };
    tray.set_icon_templated(Some(icon(permitted)))?;
    tray.set_menu(Some(menu(app, permitted)?))
}

fn icon(permitted: bool) -> Image<'static> {
    if permitted {
        ICON.clone()
    } else {
        ICON_WITHOUT_PERMISSION.clone()
    }
}

fn menu(app: &AppHandle, permitted: bool) -> tauri::Result<Menu<Wry>> {
    let mut menu = MenuBuilder::new(app);
    if !permitted {
        menu = menu.text("permiso", "Falta un permiso…").separator();
    }
    menu.text("ajustes", "Ajustes")
        .text("guia", "Guía de atajos")
        .separator()
        .text("salir", "Salir")
        .build()
}
