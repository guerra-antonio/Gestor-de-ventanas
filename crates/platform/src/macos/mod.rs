//! macOS 13 o posterior.

mod carbon;
mod desktop;
mod element;
mod hotkeys;
mod permission;
mod service;
mod shell;
mod startup;

pub use desktop::{MacDesktop, WindowId, active_window, monitors, system_wants_animations};
pub use hotkeys::typed_text;
pub use permission::{
    check_permission, has_permission, open_permission_settings, permission_is_override,
    request_permission, watch_permission,
};
pub use service::Service;
pub use shell::{alert, notify, system_settings_name};
pub use startup::{Startup, StartupError, StartupMode, opened_at_login};
