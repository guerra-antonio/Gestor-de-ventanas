//! Implementación de [`gestor_core::Desktop`] y del resto de servicios que dependen
//! del sistema operativo. Cada sistema tiene su módulo, con la misma interfaz en lo que
//! comparten.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub use crate::macos::*;
#[cfg(windows)]
pub use crate::windows::*;
