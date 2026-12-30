//! Windows 10 y 11.

mod desktop;
mod hotkeys;
mod instance;
mod service;
mod shell;
mod startup;

pub use desktop::{WindowId, WindowsDesktop, active_window, monitors, system_wants_animations};
pub use hotkeys::typed_text;
pub use instance::{Instance, Order, send_order};
pub use service::Service;
pub use shell::{alert, notify, small_icon_size, taskbar_is_light, watch_taskbar_theme};
pub use startup::{AT_LOGIN, FROM_TASK, Startup, StartupError, StartupMode, is_administrator};

use ::windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};

/// Hace que este hilo trabaje siempre en píxeles físicos, sea cual sea la escala de
/// cada monitor. Sin esto, Windows falsea las coordenadas.
pub fn use_physical_pixels() {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}
