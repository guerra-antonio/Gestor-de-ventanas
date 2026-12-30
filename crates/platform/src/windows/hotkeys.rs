//! Registro de los atajos en el sistema.
//!
//! Se usa `RegisterHotKey`: Windows avisa solo de las combinaciones pedidas. El
//! programa no ve ninguna otra tecla.

use gestor_core::{Action, Key, Shortcut, Shortcuts};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayoutList, HKL, HOT_KEY_MODIFIERS, MAPVK_VK_TO_VSC, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MapVirtualKeyExW, RegisterHotKey, ToUnicodeEx,
    UnregisterHotKey, VIRTUAL_KEY, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_F1, VK_HOME,
    VK_INSERT, VK_LEFT, VK_MENU, VK_NEXT, VK_NUMPAD0, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT,
    VK_SPACE, VK_UP,
};

/// Atajos registrados por el hilo que los crea. Windows entrega los avisos a ese
/// mismo hilo, así que no debe salir de él.
#[derive(Default)]
pub(super) struct Hotkeys {
    registered: Vec<Action>,
}

impl Hotkeys {
    /// Sustituye los atajos por otros. Devuelve las acciones cuya combinación ya
    /// está ocupada por otro programa.
    pub fn replace(&mut self, shortcuts: Option<&Shortcuts>) -> Vec<Action> {
        for action in self.registered.drain(..) {
            let _ = unsafe { UnregisterHotKey(None, id(action)) };
        }
        let mut taken = Vec::new();
        for (action, shortcut) in shortcuts.into_iter().flat_map(Shortcuts::iter) {
            let result = unsafe {
                RegisterHotKey(
                    None,
                    id(action),
                    modifiers(&shortcut),
                    virtual_key(shortcut.key).0.into(),
                )
            };
            match result {
                Ok(()) => self.registered.push(action),
                Err(_) => taken.push(action),
            }
        }
        taken
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.replace(None);
    }
}

fn id(action: Action) -> i32 {
    action as i32 + 1
}

/// Acción que corresponde al identificador de un aviso.
pub(super) fn action(id: usize) -> Option<Action> {
    Action::ALL.get(id.checked_sub(1)?).copied()
}

/// `MOD_NOREPEAT` hace que mantener la tecla cuente como un solo toque.
fn modifiers(shortcut: &Shortcut) -> HOT_KEY_MODIFIERS {
    [
        (shortcut.ctrl, MOD_CONTROL),
        (shortcut.alt, MOD_ALT),
        (shortcut.shift, MOD_SHIFT),
        (shortcut.meta, MOD_WIN),
    ]
    .into_iter()
    .filter(|(pressed, _)| *pressed)
    .fold(MOD_NOREPEAT, |all, (_, modifier)| all | modifier)
}

fn virtual_key(key: Key) -> VIRTUAL_KEY {
    match key {
        Key::Left => VK_LEFT,
        Key::Right => VK_RIGHT,
        Key::Up => VK_UP,
        Key::Down => VK_DOWN,
        Key::Enter => VK_RETURN,
        Key::Space => VK_SPACE,
        Key::Home => VK_HOME,
        Key::End => VK_END,
        Key::PageUp => VK_PRIOR,
        Key::PageDown => VK_NEXT,
        Key::Insert => VK_INSERT,
        Key::Delete => VK_DELETE,
        // El código de una letra o un dígito es su propio carácter.
        Key::Letter(letter) => VIRTUAL_KEY(letter as u16),
        Key::Digit(digit) => VIRTUAL_KEY(u16::from(b'0' + digit)),
        Key::Numpad(digit) => VIRTUAL_KEY(VK_NUMPAD0.0 + u16::from(digit)),
        Key::Function(number) => VIRTUAL_KEY(VK_F1.0 + u16::from(number) - 1),
    }
}

/// Lo que escribe una combinación con alguno de los teclados instalados. Para Windows,
/// AltGr es Ctrl + Alt: un atajo como Ctrl + Alt + 2 impediría escribir la arroba.
pub fn typed_text(shortcut: &Shortcut) -> Option<String> {
    if !(shortcut.ctrl && shortcut.alt) || shortcut.meta {
        return None;
    }
    let mut layouts = [HKL::default(); 32];
    let count = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) } as usize;
    layouts[..count]
        .iter()
        .find_map(|layout| typed_with(shortcut, *layout))
}

fn typed_with(shortcut: &Shortcut, layout: HKL) -> Option<String> {
    /// Consulta sin alterar el acento que se esté escribiendo en otro programa.
    const KEEP_STATE: u32 = 1 << 2;
    let mut pressed = [0_u8; 256];
    pressed[usize::from(VK_CONTROL.0)] = 0x80;
    pressed[usize::from(VK_MENU.0)] = 0x80;
    if shortcut.shift {
        pressed[usize::from(VK_SHIFT.0)] = 0x80;
    }
    let key = u32::from(virtual_key(shortcut.key).0);
    let mut text = [0_u16; 8];
    let length = unsafe {
        let scan = MapVirtualKeyExW(key, MAPVK_VK_TO_VSC, Some(layout));
        ToUnicodeEx(key, scan, &pressed, &mut text, KEEP_STATE, Some(layout))
    };
    // Un valor negativo es una tecla muerta, como un acento.
    let text = String::from_utf16_lossy(&text[..(length.unsigned_abs() as usize).min(8)]);
    (!text.is_empty() && !text.contains(char::is_control)).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        KLF_NOTELLSHELL, LoadKeyboardLayoutW, UnloadKeyboardLayout, VK_9, VK_F24, VK_K, VK_NUMPAD9,
    };
    use windows::core::w;

    #[test]
    fn codigos_de_tecla() {
        assert_eq!(virtual_key(Key::Letter('K')), VK_K);
        assert_eq!(virtual_key(Key::Digit(9)), VK_9);
        assert_eq!(virtual_key(Key::Numpad(9)), VK_NUMPAD9);
        assert_eq!(virtual_key(Key::Function(24)), VK_F24);
    }

    #[test]
    fn cada_aviso_corresponde_a_su_accion() {
        for expected in Action::ALL {
            assert_eq!(action(id(expected) as usize), Some(expected));
        }
        assert_eq!(action(0), None);
        assert_eq!(action(6), None);
    }

    /// Con un teclado español, AltGr + 2 es la arroba y AltGr + E, el euro.
    #[test]
    fn se_reconoce_lo_que_escribe_altgr() {
        let mut installed = [HKL::default(); 32];
        let count = unsafe { GetKeyboardLayoutList(Some(&mut installed)) } as usize;
        let spanish = unsafe { LoadKeyboardLayoutW(w!("0000040a"), KLF_NOTELLSHELL) }.unwrap();
        let typed = |text: &str| typed_with(&text.parse().unwrap(), spanish);
        assert_eq!(typed("Ctrl+Alt+Digit2").as_deref(), Some("@"));
        assert_eq!(typed("Ctrl+Alt+KeyE").as_deref(), Some("€"));
        for free in ["ArrowLeft", "Enter", "KeyJ", "F9", "Home", "Numpad4"] {
            assert_eq!(typed(&format!("Ctrl+Alt+{free}")), None, "{free}");
        }
        if !installed[..count].contains(&spanish) {
            let _ = unsafe { UnloadKeyboardLayout(spanish) };
        }
        // Sin Ctrl + Alt a la vez no hay AltGr que valga.
        assert_eq!(typed_text(&"Alt+Digit2".parse().unwrap()), None);
    }
}
