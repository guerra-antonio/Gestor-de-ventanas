//! Registro de los atajos en el sistema.
//!
//! Se usa `RegisterEventHotKey`: macOS avisa solo de las combinaciones pedidas. El
//! programa no ve ninguna otra tecla.

use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};

use dispatch2::run_on_main;
use gestor_core::{Action, Key, Shortcut, Shortcuts};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};

use super::carbon::*;

/// Atajos registrados. macOS entrega los avisos al hilo principal, y solo desde él se
/// pueden cambiar.
#[derive(Default)]
pub(super) struct Hotkeys {
    registered: Vec<EventHotKeyRef>,
}

impl Hotkeys {
    /// Sustituye los atajos por otros. Devuelve las acciones cuya combinación ya está
    /// ocupada por macOS o por otro programa.
    pub fn replace(&mut self, shortcuts: Option<&Shortcuts>) -> Vec<Action> {
        for hotkey in self.registered.drain(..) {
            let _ = unsafe { UnregisterEventHotKey(hotkey) };
        }
        let Some(shortcuts) = shortcuts else {
            return Vec::new();
        };
        let system = used_by_system();
        shortcuts
            .iter()
            .filter(|(action, shortcut)| !self.register(*action, shortcut, &system))
            .map(|(action, _)| action)
            .collect()
    }

    /// `false` si la combinación está ocupada.
    fn register(&mut self, action: Action, shortcut: &Shortcut, system: &[(u32, u32)]) -> bool {
        let modifiers = modifiers(shortcut);
        let codes = key_codes(shortcut.key);
        let Some((&main, others)) = codes.split_first() else {
            return false;
        };
        if listed_modifiers(shortcut).is_some_and(|listed| system.contains(&(main, listed))) {
            return false;
        }
        let Some(hotkey) = register(action, main, modifiers) else {
            return false;
        };
        self.registered.push(hotkey);
        let others = others.iter().copied();
        self.registered
            .extend(others.filter_map(|code| register(action, code, modifiers)));
        true
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.replace(None);
    }
}

/// En exclusiva, para que se sepa si la combinación ya es de otro programa. Solo se detecta
/// si él también la pidió así.
fn register(action: Action, code: u32, modifiers: u32) -> Option<EventHotKeyRef> {
    let id = EventHotKeyID {
        signature: u32::from_be_bytes(*b"gest"),
        id: id(action),
    };
    let mut hotkey = null_mut();
    let status = unsafe {
        RegisterEventHotKey(
            code,
            modifiers,
            id,
            GetEventDispatcherTarget(),
            kEventHotKeyExclusive,
            &mut hotkey,
        )
    };
    (status == noErr).then_some(hotkey)
}

fn id(action: Action) -> u32 {
    action as u32 + 1
}

/// Acción que corresponde al identificador de un aviso.
pub(super) fn action(id: u32) -> Option<Action> {
    let index = usize::try_from(id.checked_sub(1)?).ok()?;
    Action::ALL.get(index).copied()
}

/// Atajos que usa el propio macOS. Al registrarlos solo se detectan unos pocos: los demás
/// se admiten, pero luego no llegan.
fn used_by_system() -> Vec<(u32, u32)> {
    let mut list: *mut CFArray = null_mut();
    if unsafe { CopySymbolicHotKeys(&mut list) } != noErr {
        return Vec::new();
    }
    let Some(list) = NonNull::new(list) else {
        return Vec::new();
    };
    // SAFETY: es una lista de diccionarios con texto como clave.
    let list: CFRetained<CFArray<CFDictionary<CFString, CFType>>> =
        unsafe { CFRetained::cast_unchecked(CFRetained::from_raw(list)) };
    list.iter()
        .filter_map(|entry| {
            let value = |name| entry.get(&CFString::from_static_str(name));
            let number = |name| value(name)?.downcast::<CFNumber>().ok()?.as_i32();
            let enabled = value("kHISymbolicHotKeyEnabled")?;
            enabled
                .downcast::<CFBoolean>()
                .is_ok_and(|enabled| enabled.as_bool())
                .then_some((
                    number("kHISymbolicHotKeyCode")? as u32,
                    number("kHISymbolicHotKeyModifiers")? as u32,
                ))
        })
        .collect()
}

fn modifiers(shortcut: &Shortcut) -> u32 {
    [
        (shortcut.ctrl, controlKey),
        (shortcut.alt, optionKey),
        (shortcut.shift, shiftKey),
        (shortcut.meta, cmdKey),
    ]
    .into_iter()
    .filter(|(pressed, _)| *pressed)
    .fold(0, |all, (_, modifier)| all | modifier)
}

/// Modificadores con los que macOS apuntaría esta combinación en la lista de los suyos, si
/// sirve para saber que está ocupada.
fn listed_modifiers(shortcut: &Shortcut) -> Option<u32> {
    match shortcut.key {
        // Apunta igual las que llevan la tecla del globo, que no estorban. Las que estorban,
        // como Control + flecha, se detectan al registrarlas.
        Key::Left | Key::Right | Key::Up | Key::Down => None,
        Key::Letter(_) | Key::Digit(_) | Key::Numpad(_) | Key::Enter | Key::Space => {
            Some(modifiers(shortcut))
        }
        // Las demás cuentan como si se pulsaran siempre con `fn`.
        _ => Some(modifiers(shortcut) | kEventKeyModifierFnMask),
    }
}

/// Códigos de las teclas que sirven para lo mismo, con la principal delante. Vacío si
/// ningún teclado de Mac la tiene.
fn key_codes(key: Key) -> Vec<u32> {
    const DIGITS: [u32; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
    const NUMPAD: [u32; 10] = [82, 83, 84, 85, 86, 87, 88, 89, 91, 92];
    const FUNCTIONS: [u32; 20] = [
        122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90,
    ];
    let code = match key {
        Key::Left => 123,
        Key::Right => 124,
        Key::Down => 125,
        Key::Up => 126,
        // La grande y la del teclado numérico, como en Windows.
        Key::Enter => return vec![36, 76],
        Key::Space => 49,
        Key::Home => 115,
        Key::End => 119,
        Key::PageUp => 116,
        Key::PageDown => 121,
        // En un teclado de PC. En los de Mac, esa tecla era Ayuda y ya no existe.
        Key::Insert => 114,
        Key::Delete => 117,
        Key::Letter(letter) => return letter_code(letter).into_iter().collect(),
        Key::Digit(digit) => DIGITS[usize::from(digit)],
        Key::Numpad(digit) => NUMPAD[usize::from(digit)],
        Key::Function(number) => {
            let index = usize::from(number) - 1;
            return FUNCTIONS.get(index).copied().into_iter().collect();
        }
    };
    vec![code]
}

/// Las letras cambian de sitio de un teclado a otro. Con uno que no escribe letras latinas,
/// cuenta el que macOS usa entonces para los atajos.
fn letter_code(letter: char) -> Option<u32> {
    let source = unsafe { TISCopyCurrentASCIICapableKeyboardLayoutInputSource() };
    let source = unsafe { CFRetained::from_raw(NonNull::new(source)?) };
    let layout = Layout::of(&source)?;
    let letter = letter.to_lowercase().to_string();
    (0..128).find(|code| layout.text(*code, 0).as_deref() == Some(letter.as_str()))
}

/// Lo que escribe una combinación con alguno de los teclados activados. En un Mac, Opción
/// sirve para escribir: con el teclado español, Opción + 2 es la arroba. Con Control o con
/// Comando no se escribe nada.
pub fn typed_text(shortcut: &Shortcut) -> Option<String> {
    if !shortcut.alt || shortcut.ctrl || shortcut.meta {
        return None;
    }
    run_on_main(|_| {
        let code = *key_codes(shortcut.key).first()?;
        let shift = if shortcut.shift { shiftKey } else { 0 };
        Layout::enabled().iter().find_map(|layout| {
            let typed = layout.text(code, optionKey | shift)?;
            // Un número del teclado numérico se escribe igual sin Opción.
            (Some(&typed) != layout.text(code, shift).as_ref()).then_some(typed)
        })
    })
}

/// Distribución de teclado.
struct Layout(CFRetained<CFData>);

impl Layout {
    /// Las que el usuario tiene activadas en Ajustes del Sistema.
    fn enabled() -> Vec<Self> {
        let list = unsafe {
            let kind = CFDictionary::from_slices(
                &[kTISPropertyInputSourceType],
                &[kTISTypeKeyboardLayout],
            );
            TISCreateInputSourceList(kind.as_opaque(), 0)
        };
        let Some(list) = NonNull::new(list) else {
            return Vec::new();
        };
        // SAFETY: es una lista de fuentes de entrada, que son objetos de Core Foundation.
        let list: CFRetained<CFArray<CFType>> =
            unsafe { CFRetained::cast_unchecked(CFRetained::from_raw(list)) };
        list.iter().filter_map(|source| Self::of(&source)).collect()
    }

    fn of(source: &CFType) -> Option<Self> {
        let data = unsafe { TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) };
        let data = unsafe { CFRetained::retain(NonNull::new(data)?) };
        data.downcast().ok().map(Self)
    }

    /// Texto que escribe una tecla con esos modificadores, si se ve algo.
    fn text(&self, code: u32, modifiers: u32) -> Option<String> {
        let (mut dead, mut length, mut text) = (0, 0, [0_u16; 8]);
        let status = unsafe {
            UCKeyTranslate(
                self.0.byte_ptr().cast::<c_void>(),
                code as u16,
                kUCKeyActionDown,
                modifiers >> 8,
                LMGetKbdType().into(),
                kUCKeyTranslateNoDeadKeysMask,
                &mut dead,
                text.len(),
                &mut length,
                text.as_mut_ptr(),
            )
        };
        let text = String::from_utf16_lossy(&text[..length.min(8)]);
        let visible = !text.trim().is_empty() && !text.contains(char::is_control);
        (status == noErr && visible).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codigos_de_tecla() {
        assert_eq!(key_codes(Key::Left), [123]);
        assert_eq!(key_codes(Key::Enter), [36, 76]);
        assert_eq!(key_codes(Key::Digit(0)), [29]);
        assert_eq!(key_codes(Key::Digit(9)), [25]);
        assert_eq!(key_codes(Key::Numpad(9)), [92]);
        assert_eq!(key_codes(Key::Function(1)), [122]);
        assert_eq!(key_codes(Key::Function(20)), [90]);
        assert!(key_codes(Key::Function(24)).is_empty());
    }

    #[test]
    fn cada_aviso_corresponde_a_su_accion() {
        for expected in Action::ALL {
            assert_eq!(action(id(expected)), Some(expected));
        }
        assert_eq!(action(0), None);
        assert_eq!(action(6), None);
    }

    #[test]
    fn modificadores() {
        let modifiers = |text: &str| modifiers(&text.parse().unwrap());
        assert_eq!(modifiers("Ctrl+Alt+ArrowLeft"), controlKey | optionKey);
        assert_eq!(modifiers("Shift+Meta+KeyA"), shiftKey | cmdKey);
    }
}
