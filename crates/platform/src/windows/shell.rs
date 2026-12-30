//! Lo que hace falta del escritorio de Windows: el tema de la barra de tareas, los
//! avisos y los mensajes.

use std::ffi::c_void;
use std::thread;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::{ERROR_SUCCESS, POINT};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD, RegCloseKey,
    RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MessageBoxW, SM_CXSMICON, USER_DEFAULT_SCREEN_DPI,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

const PERSONALIZE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");

/// `true` si la barra de tareas es clara. No depende del tema de las aplicaciones: en
/// Windows se eligen por separado.
pub fn taskbar_is_light() -> bool {
    let mut value = 0_u32;
    let mut size = size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PERSONALIZE,
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast::<c_void>()),
            Some(&mut size),
        )
    };
    result == ERROR_SUCCESS && value != 0
}

/// Lado en píxeles de los iconos de la bandeja, según la escala de la pantalla
/// principal.
pub fn small_icon_size() -> u32 {
    let (mut dpi, mut same) = (0, 0);
    unsafe {
        let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        if GetDpiForMonitor(primary, MDT_EFFECTIVE_DPI, &mut dpi, &mut same).is_err() {
            dpi = USER_DEFAULT_SCREEN_DPI;
        }
        GetSystemMetricsForDpi(SM_CXSMICON, dpi).unsigned_abs()
    }
}

/// Llama a `on_change` cada vez que se cambian los colores de Windows.
pub fn watch_taskbar_theme(on_change: impl Fn() + Send + 'static) {
    thread::spawn(move || {
        let mut key = HKEY::default();
        let opened =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PERSONALIZE, None, KEY_NOTIFY, &mut key) };
        if opened != ERROR_SUCCESS {
            return;
        }
        while unsafe {
            RegNotifyChangeKeyValue(key, false, REG_NOTIFY_CHANGE_LAST_SET, None, false)
        } == ERROR_SUCCESS
        {
            on_change();
        }
        let _ = unsafe { RegCloseKey(key) };
    });
}

/// Muestra un aviso de Windows. `app_id` es el del acceso directo del menú Inicio: sin
/// él, como al ejecutar el programa sin instalar, Windows no lo enseña.
pub fn notify(
    app_id: &str,
    title: &str,
    text: &str,
    on_click: impl Fn() + Send + 'static,
) -> Result<()> {
    let content = XmlDocument::new()?;
    content.LoadXml(&HSTRING::from(format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text>\
         </binding></visual></toast>",
        escape_xml(title),
        escape_xml(text)
    )))?;
    let toast = ToastNotification::CreateToastNotification(&content)?;
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        on_click();
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))?.Show(&toast)?;
    // Windows solo avisa del clic mientras el aviso siga existiendo aquí. Hay muy
    // pocos en toda la sesión.
    std::mem::forget(toast);
    Ok(())
}

/// Muestra un mensaje y espera a que se cierre. Para cuando no queda otra forma de
/// explicar qué pasó.
pub fn alert(title: &str, text: &str) {
    let style = MB_OK | MB_ICONWARNING | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), style) };
}

pub(super) fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
