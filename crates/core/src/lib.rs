//! Lógica común a Windows y macOS.
//!
//! Aquí se decide qué significa cada pulsación y a qué rectángulo lleva. Nada de
//! este crate llama al sistema operativo: cada plataforma implementa [`Desktop`]
//! y el [`Engine`] hace el resto. Así la misma secuencia da el mismo resultado en
//! los dos sistemas, y todo se puede probar con un reloj y un escritorio simulados.

mod engine;
mod geometry;
mod glide;
mod placement;
mod settings;
mod shortcut;

pub use engine::{Desktop, Engine, Outcome, Press, Refusal, Request, WindowState, Work};
pub use geometry::{Align, Anchor, Monitor, Rect, Zone, monitor_for, settle_into};
pub use placement::{Action, Arrow, Column, Grid, GridMode, Placement, Row};
pub use settings::{
    DEFAULT_TIMEOUT_MS, MAX_TIMEOUT_MS, MIN_TIMEOUT_MS, Settings, SettingsStore, clamp_timeout_ms,
};
pub use shortcut::{Key, Shortcut, ShortcutError, Shortcuts};
