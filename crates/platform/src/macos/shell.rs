//! Avisos y mensajes.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use block2::{DynBlock, RcBlock};
use dispatch2::run_on_main;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_app_kit::{NSAlert, NSApplication};
use objc2_foundation::{NSBundle, NSError, NSFileManager, NSString, ns_string};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

/// Muestra un aviso de macOS, en lugar del anterior con el mismo título. La primera vez, macOS
/// pregunta al usuario si los quiere. Devuelve `false` si el programa no está en una
/// aplicación: entonces no puede mostrar ninguno.
pub fn notify(
    _app_id: &str,
    title: &str,
    text: &str,
    on_click: impl Fn() + Send + Sync + 'static,
) -> bool {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return false;
    }
    // macOS solo guarda una referencia débil a quien atiende los clics.
    static CLICKS: OnceLock<Retained<Clicks>> = OnceLock::new();
    let clicks = CLICKS.get_or_init(Clicks::new);
    clicks.add(title, Box::new(on_click));
    let center = UNUserNotificationCenter::currentNotificationCenter();
    center.setDelegate(Some(ProtocolObject::from_ref(&**clicks)));

    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(text));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(title),
        &content,
        None,
    );
    let show = RcBlock::new(move |granted: Bool, _: *mut NSError| {
        if granted.as_bool() {
            let center = UNUserNotificationCenter::currentNotificationCenter();
            center.addNotificationRequest_withCompletionHandler(&request, None);
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &show);
    true
}

type OnClick = Box<dyn Fn() + Send + Sync>;

/// Lo que hace el clic en cada aviso, por su título.
type Actions = Mutex<HashMap<String, OnClick>>;

define_class!(
    // SAFETY: NSObject no pide nada especial a sus subclases.
    #[unsafe(super(NSObject))]
    #[ivars = Actions]
    struct Clicks;

    unsafe impl NSObjectProtocol for Clicks {}

    unsafe impl UNUserNotificationCenterDelegate for Clicks {
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let title = response.notification().request().identifier();
            self.run(&title.to_string());
            done.call(());
        }
    }
);

impl Clicks {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(Actions::default());
        unsafe { msg_send![super(this), init] }
    }

    fn add(&self, title: &str, on_click: OnClick) {
        let mut actions = self.ivars().lock().unwrap_or_else(PoisonError::into_inner);
        actions.insert(title.to_owned(), on_click);
    }

    fn run(&self, title: &str) {
        let actions = self.ivars().lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(on_click) = actions.get(title) {
            on_click();
        }
    }
}

/// Muestra un mensaje y espera a que se cierre. Para cuando no queda otra forma de explicar
/// qué pasó.
pub fn alert(title: &str, text: &str) {
    run_on_main(|mtm| {
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(text));
        #[expect(deprecated, reason = "la alternativa pide macOS 14")]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        alert.runModal();
    });
}

/// Ajustes del Sistema, con el nombre que tiene en este Mac: en español cambia de un país a
/// otro.
pub fn system_settings_name() -> String {
    let path = ns_string!("/System/Applications/System Settings.app");
    NSFileManager::defaultManager()
        .displayNameAtPath(path)
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn cada_aviso_hace_lo_suyo_al_pulsarlo() {
        let (sender, clicked) = mpsc::channel();
        let clicks = Clicks::new();
        for title in ["atajos", "permiso"] {
            let sender = sender.clone();
            clicks.add(title, Box::new(move || sender.send(title).unwrap()));
        }
        for title in ["permiso", "de otro día", "atajos"] {
            clicks.run(title);
        }
        drop((sender, clicks));
        assert_eq!(clicked.iter().collect::<Vec<_>>(), ["permiso", "atajos"]);
    }
}
