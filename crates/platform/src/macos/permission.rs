//! Permiso de Accesibilidad. Sin él, macOS no deja mover las ventanas de otros programas.
//! Solo lo puede dar el usuario, en Ajustes del Sistema.
//!
//! macOS 27.3 lo cambió de nombre y de apartado: «Anular protección del sistema y de las
//! apps». Desde entonces se puede dar para todas las aplicaciones o solo para algunas.

use std::ffi::c_void;
use std::ptr::null;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use dispatch2::run_on_main;
use objc2_app_kit::NSWorkspace;
use objc2_application_services::{
    AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNotificationCenter, CFNotificationName,
    CFNotificationSuspensionBehavior, CFString,
};
use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo, NSURL, ns_string};

/// Despierta a quien vigila el permiso.
static NOTICES: OnceLock<Sender<()>> = OnceLock::new();

/// El permiso está dado, al menos para alguna aplicación.
pub fn has_permission() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// macOS 27.3 o posterior: el permiso está en el apartado nuevo.
pub fn permission_is_override() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 27,
        minorVersion: 3,
        patchVersion: 0,
    })
}

/// Pide el permiso. La primera vez, macOS apunta el programa entre los que lo quieren y lo
/// explica con un mensaje suyo, que lleva a Ajustes del Sistema. Después se abre
/// directamente. Desde la versión 27.3, ese mensaje solo sale con las aplicaciones que
/// Apple considera de asistencia.
pub fn request_permission() {
    static ASKED: AtomicBool = AtomicBool::new(false);
    let first_time = !ASKED.swap(true, Ordering::Relaxed);
    if first_time {
        let options = unsafe {
            CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)])
        };
        unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
    }
    if !first_time || permission_is_override() {
        open_permission_settings();
    }
}

/// Abre Ajustes del Sistema por la lista de programas con este permiso. La dirección sirve
/// también en macOS 27.3.
pub fn open_permission_settings() {
    let address =
        ns_string!("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
    if let Some(address) = NSURL::URLWithString(address) {
        NSWorkspace::sharedWorkspace().openURL(&address);
    }
}

/// Llama a `on_change` cada vez que el usuario da o quita el permiso.
pub fn watch_permission(on_change: impl Fn(bool) + Send + 'static) {
    /// macOS avisa, pero el aviso no está documentado. Por si no llega, se mira también
    /// cada poco, que no cuesta nada.
    const WHILE_MISSING: Duration = Duration::from_secs(1);
    const WHILE_GRANTED: Duration = Duration::from_secs(10);
    /// Veces que se mira después de un aviso, que puede llegar antes que el cambio.
    const LOOKS: u32 = 5;

    let (sender, notices) = mpsc::channel();
    let _ = NOTICES.set(sender);
    run_on_main(|_| subscribe());
    thread::spawn(move || {
        let mut granted = has_permission();
        let mut looks = 0;
        loop {
            let wait = if granted && looks == 0 {
                WHILE_GRANTED
            } else {
                WHILE_MISSING
            };
            looks = match notices.recv_timeout(wait) {
                Ok(()) => LOOKS,
                Err(RecvTimeoutError::Timeout) => looks.saturating_sub(1),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if has_permission() != granted {
                granted = !granted;
                on_change(granted);
            }
        }
    });
}

/// Hace mirar ya si el permiso ha cambiado, sin esperar a que lo diga macOS.
pub fn check_permission() {
    if let Some(notices) = NOTICES.get() {
        let _ = notices.send(());
    }
}

/// Recibe el aviso de macOS durante el resto del programa.
fn subscribe() {
    unsafe extern "C-unwind" fn on_notice(
        _: *mut CFNotificationCenter,
        _: *mut c_void,
        _: *const CFNotificationName,
        _: *const c_void,
        _: *const CFDictionary,
    ) {
        check_permission();
    }

    let Some(center) = CFNotificationCenter::distributed_center() else {
        return;
    };
    unsafe {
        center.add_observer(
            null(),
            Some(on_notice),
            Some(&CFString::from_static_str("com.apple.accessibility.api")),
            null(),
            // Llega en el momento, aunque este programa no sea el activo.
            CFNotificationSuspensionBehavior::DeliverImmediately,
        );
    }
}
