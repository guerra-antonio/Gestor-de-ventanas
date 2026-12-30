//! Gestor de Ventanas: el programa que se instala. Vive en la bandeja, atiende los
//! atajos y abre Ajustes cuando se le pide.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod guide;
#[cfg_attr(target_os = "macos", path = "tray_mac.rs")]
mod tray;
mod window;

use std::process::ExitCode;
use std::thread;
#[cfg(windows)]
use std::{env, thread::sleep, time::Duration};

use gestor_platform::Startup;
#[cfg(windows)]
use gestor_platform::{AT_LOGIN, FROM_TASK, Instance, Order, is_administrator, send_order};
#[cfg(target_os = "macos")]
use gestor_platform::{has_permission, opened_at_login, watch_permission};
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};

use crate::app::App;
use crate::window::Page;

const NAME: &str = "Gestor de Ventanas";
/// Lo abre la copia anterior justo antes de cerrarse.
#[cfg(windows)]
const RESTART: &str = "--reinicio";
/// Cierra la copia en marcha y espera a que termine. Lo usa el instalador.
#[cfg(windows)]
const QUIT: &str = "--salir";

#[cfg(windows)]
fn main() -> ExitCode {
    let startup = match Startup::new(NAME) {
        Ok(startup) => startup,
        Err(_) => return ExitCode::FAILURE,
    };
    if let Some(code) = startup.obey(env::args()) {
        return ExitCode::from(code);
    }
    let has = |option: &str| env::args().any(|argument| argument == option);
    if has(QUIT) {
        send_order(NAME, Order::Quit);
        return ExitCode::from(u8::from(claim(true).is_none()));
    }
    let hidden = has(AT_LOGIN);

    let Some(mut instance) = claim(has(RESTART) || has(FROM_TASK)) else {
        // Abrirlo otra vez es la forma más natural de volver a Ajustes.
        if !hidden {
            send_order(NAME, Order::Show);
        }
        return ExitCode::SUCCESS;
    };
    if !has(FROM_TASK) && !is_administrator() && startup.mode().administrator {
        // La copia con permisos ocupa el sitio de esta.
        drop(instance);
        if hand_over(&startup, !hidden) {
            return ExitCode::SUCCESS;
        }
        // Si no se pudo, mejor funcionar sin ellos que no funcionar.
        match claim(false) {
            Some(again) => instance = again,
            None => return ExitCode::SUCCESS,
        }
    }
    run(startup, move |app| {
        let ordered = app.clone();
        thread::spawn(move || {
            while let Some(order) = instance.wait_for_order() {
                match order {
                    Order::Show => window::show(&ordered, Page::Settings),
                    Order::Quit => ordered.exit(0),
                }
            }
        });
        hidden
    })
}

/// macOS ya se ocupa de que haya una sola copia en marcha.
#[cfg(target_os = "macos")]
fn main() -> ExitCode {
    let Ok(startup) = Startup::new(NAME) else {
        return ExitCode::FAILURE;
    };
    run(startup, |app| {
        let watched = app.clone();
        watch_permission(move |permitted| {
            let _ = tray::show_permission(&watched, permitted);
            window::tell(&watched, "permission", permitted);
            if permitted {
                window::come_back(&watched);
            }
        });
        // Sin el permiso no funcionaría nada: mejor decirlo que arrancar en silencio.
        opened_at_login() && has_permission()
    })
}

/// Ocupa el sitio de la única copia en marcha. Puede esperar unos segundos a que
/// termine de cerrarse la anterior.
#[cfg(windows)]
fn claim(wait: bool) -> Option<Instance> {
    repeat(if wait { 100 } else { 1 }, || Instance::claim(NAME))
}

/// Abre la copia con permisos de administrador y, si se pide, hace que se muestre.
#[cfg(windows)]
fn hand_over(startup: &Startup, show: bool) -> bool {
    startup.launch_as_administrator()
        && (!show || repeat(100, || send_order(NAME, Order::Show).then_some(())).is_some())
}

/// Lo intenta cada décima de segundo hasta que hay resultado.
#[cfg(windows)]
fn repeat<T>(times: u32, attempt: impl Fn() -> Option<T>) -> Option<T> {
    (0..times).find_map(|time| {
        if time > 0 {
            sleep(Duration::from_millis(100));
        }
        attempt()
    })
}

/// `prepare` se llama con todo ya en marcha. Devuelve `true` si no hay que mostrar ninguna
/// ventana.
fn run(startup: Startup, prepare: impl FnOnce(&AppHandle) -> bool + Send + 'static) -> ExitCode {
    let builder = tauri::Builder::default();
    // Al abrirse con la sesión no debe quitar el foco. Ajustes ya se pone delante él solo.
    #[cfg(target_os = "macos")]
    let builder = builder.activate_ignoring_other_apps(false);
    let result = builder
        .invoke_handler(tauri::generate_handler![
            app::info,
            app::view,
            app::screen,
            app::ready,
            app::set_timeout,
            app::set_grid_mode,
            app::set_animated,
            app::pause_shortcuts,
            app::resume_shortcuts,
            app::set_shortcut,
            app::reset_shortcuts,
            app::set_startup,
            #[cfg(target_os = "macos")]
            app::ask_for_permission,
        ])
        .setup(move |tauri| {
            let handle = tauri.handle();
            let app = App::start(handle, startup)?;
            let welcomed = app.is_welcomed();
            tauri.manage(app);
            tray::create(handle)?;
            tauri.state::<App>().warn_about_taken_shortcuts();

            let hidden = prepare(handle);
            if !hidden {
                let page = if welcomed {
                    Page::Settings
                } else {
                    Page::Guide
                };
                window::show(handle, page);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Destroyed = event {
                let app = window.app_handle().clone();
                // Al ocultarse, macOS devuelve el foco al programa que lo tenía antes.
                #[cfg(target_os = "macos")]
                let _ = app.hide();
                // Por si se cerró mientras se grababa un atajo. En otro hilo, porque una orden
                // a medias podría estar esperando a este.
                thread::spawn(move || app.state::<App>().resume_shortcuts());
            }
        })
        .build(tauri::generate_context!());
    let Ok(tauri) = result else {
        return ExitCode::FAILURE;
    };
    #[cfg(target_os = "macos")]
    let tauri = without_dock_icon(tauri);
    tauri.run(|_app, event| match event {
        // Cerrar Ajustes no cierra el programa: sigue en la bandeja.
        RunEvent::ExitRequested {
            api, code: None, ..
        } => api.prevent_exit(),
        // Abrirlo otra vez es la forma más natural de volver a Ajustes.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::show(_app, Page::Settings),
        _ => {}
    });
    ExitCode::SUCCESS
}

/// Hay que pedirlo antes de arrancar. Si no, el icono asoma un instante en el Dock.
#[cfg(target_os = "macos")]
fn without_dock_icon(mut app: tauri::App) -> tauri::App {
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    app
}
