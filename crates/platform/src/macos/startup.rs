//! Abrir el programa al iniciar la sesión.
//!
//! De eso se encarga macOS. Lo muestra en Ajustes del Sistema, General, Ítems de inicio,
//! y allí también se puede desactivar.

use std::io;
use std::time::{Duration, UNIX_EPOCH};

use objc2::msg_send;
use objc2::rc::Retained;
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};
use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// Forma en que arranca el programa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartupMode {
    pub at_login: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupError {
    /// El usuario lo desactivó en Ajustes del Sistema, y solo él puede volver a activarlo.
    Cancelled,
    Failed,
}

pub struct Startup;

impl Startup {
    pub fn new(_: &str) -> io::Result<Self> {
        Ok(Self)
    }

    pub fn mode(&self) -> StartupMode {
        StartupMode {
            at_login: status() == SMAppServiceStatus::Enabled,
        }
    }

    pub fn set_mode(&self, mode: StartupMode) -> Result<(), StartupError> {
        if self.mode() == mode {
            return Ok(());
        }
        let service = unsafe { SMAppService::mainAppService() };
        let changed = unsafe {
            if mode.at_login {
                service.registerAndReturnError()
            } else {
                service.unregisterAndReturnError()
            }
        };
        if mode.at_login && status() == SMAppServiceStatus::RequiresApproval {
            unsafe { SMAppService::openSystemSettingsLoginItems() };
            return Err(StartupError::Cancelled);
        }
        changed.map_err(|_| StartupError::Failed)
    }
}

fn status() -> SMAppServiceStatus {
    unsafe { SMAppService::mainAppService().status() }
}

/// `true` si lo abrió macOS al iniciar la sesión: no debe mostrar ninguna ventana. Hay que
/// llamarla desde el hilo principal, mientras el programa termina de abrirse.
pub fn opened_at_login() -> bool {
    /// Más de lo que tardan en abrirse los programas de inicio.
    const JUST_STARTED: Duration = Duration::from_secs(60);
    // Lo dice el propio aviso de apertura. Por si algún día faltara, cuenta también que la
    // sesión acabe de empezar.
    says_at_login()
        || status() == SMAppServiceStatus::Enabled
            && session_age().is_some_and(|age| age < JUST_STARTED)
}

fn says_at_login() -> bool {
    const OPEN_APPLICATION: u32 = u32::from_be_bytes(*b"oapp");
    const PROPERTIES: u32 = u32::from_be_bytes(*b"prdt");
    const AT_LOGIN: u32 = u32::from_be_bytes(*b"lgit");
    let manager = NSAppleEventManager::sharedAppleEventManager();
    let Some(event) = manager.currentAppleEvent() else {
        return false;
    };
    let (kind, properties): (u32, Option<Retained<NSAppleEventDescriptor>>) = unsafe {
        (
            msg_send![&event, eventID],
            msg_send![&event, paramDescriptorForKeyword: PROPERTIES],
        )
    };
    kind == OPEN_APPLICATION && properties.is_some_and(|value| value.enumCodeValue() == AT_LOGIN)
}

/// Tiempo desde que el usuario inició la sesión.
fn session_age() -> Option<Duration> {
    let mut started = None;
    unsafe {
        libc::setutxent();
        while let Some(entry) = libc::getutxent().as_ref() {
            let line = entry.ut_line.map(|character| character as u8);
            if entry.ut_type == libc::USER_PROCESS && line.starts_with(b"console\0") {
                started = Some(entry.ut_tv.tv_sec);
            }
        }
        libc::endutxent();
    }
    let started = UNIX_EPOCH + Duration::from_secs(started?.try_into().ok()?);
    started.elapsed().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Las pruebas se lanzan con la sesión abierta, y no al iniciarla.
    #[test]
    fn se_sabe_cuando_empezo_la_sesion() {
        assert!(session_age().is_some_and(|age| age > Duration::ZERO));
        assert!(!says_at_login());
    }
}
