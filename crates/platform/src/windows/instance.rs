//! Una sola copia en marcha. Al abrir el programa otra vez, la segunda pide a la
//! primera que se muestre y termina. El instalador le pide que se cierre.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForMultipleObjects,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::{HSTRING, PCWSTR, w};

/// Acceso total para Windows, los administradores y el dueño. El usuario de la sesión
/// solo puede avisar (0x100002), y desde un programa normal (`ML…ME`): hace falta cuando
/// la copia en marcha tiene permisos de administrador y la nueva no.
const ACCESS: PCWSTR =
    w!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;0x100002;;;IU)S:(ML;;NW;;;ME)");

/// Lo que se le puede pedir a la copia en marcha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Show,
    Quit,
}

const ORDERS: [Order; 2] = [Order::Show, Order::Quit];

/// Marca de que esta es la copia que está en marcha. Tiene un evento por orden.
pub struct Instance([HANDLE; 2]);

// Un evento de Windows se puede usar desde cualquier hilo.
unsafe impl Send for Instance {}
unsafe impl Sync for Instance {}

impl Instance {
    /// Declara esta copia como la única de la sesión. Es `None` si ya hay otra.
    pub fn claim(name: &str) -> Option<Self> {
        let first = create_event(name, ORDERS[0])?;
        let Some(second) = create_event(name, ORDERS[1]) else {
            let _ = unsafe { CloseHandle(first) };
            return None;
        };
        Some(Self([first, second]))
    }

    /// Espera la próxima orden de otra copia. Es `None` si ya no se puede esperar más.
    pub fn wait_for_order(&self) -> Option<Order> {
        let result = unsafe { WaitForMultipleObjects(&self.0, false, INFINITE) };
        let index = result.0.checked_sub(WAIT_OBJECT_0.0)?;
        ORDERS.get(index as usize).copied()
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        for event in self.0 {
            let _ = unsafe { CloseHandle(event) };
        }
    }
}

/// Manda una orden a la copia en marcha, y le cede el derecho a ponerse delante. Es
/// `false` si no hay ninguna.
pub fn send_order(name: &str, order: Order) -> bool {
    unsafe {
        let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name(name, order)) else {
            return false;
        };
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let sent = SetEvent(event).is_ok();
        let _ = CloseHandle(event);
        sent
    }
}

/// Es `None` si ya existía.
fn create_event(name: &str, order: Order) -> Option<HANDLE> {
    let name = event_name(name, order);
    unsafe {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            ACCESS,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
        .ok()?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            ..Default::default()
        };
        let event = CreateEventW(Some(&attributes), false, false, &name);
        let existed = GetLastError() == ERROR_ALREADY_EXISTS;
        LocalFree(Some(HLOCAL(descriptor.0)));
        let event = event.ok()?;
        if existed {
            let _ = CloseHandle(event);
            return None;
        }
        Some(event)
    }
}

/// `Local\` limita el nombre a la sesión: cada usuario conectado tiene la suya.
fn event_name(name: &str, order: Order) -> HSTRING {
    HSTRING::from(format!(r"Local\{name}.{order:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn solo_hay_una_copia_y_la_segunda_le_da_ordenes() {
        let name = format!("GestorPrueba{}", std::process::id());
        assert!(!send_order(&name, Order::Show));
        let first = Arc::new(Instance::claim(&name).unwrap());
        assert!(Instance::claim(&name).is_none());

        let (sender, received) = mpsc::channel();
        let waiting = first.clone();
        let waiter = thread::spawn(move || {
            for _ in 0..3 {
                sender.send(waiting.wait_for_order()).unwrap();
            }
        });
        assert!(received.recv_timeout(Duration::from_millis(50)).is_err());
        for order in [Order::Show, Order::Quit, Order::Show] {
            assert!(send_order(&name, order));
            let got = received.recv_timeout(Duration::from_secs(5));
            assert_eq!(got, Ok(Some(order)));
        }
        waiter.join().unwrap();

        // Al cerrarse la primera, el sitio queda libre.
        drop(first);
        assert!(Instance::claim(&name).is_some());
    }
}
