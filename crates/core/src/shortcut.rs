//! Combinaciones de teclas, con independencia del sistema.
//!
//! Se guardan como texto (`Ctrl+Alt+ArrowLeft`) con los nombres de tecla del
//! estándar web. `Alt` es Opción en Mac y `Meta` es Windows o Comando.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::placement::Action;

/// Teclas que admite un atajo. Se dejan fuera las que cambian de una distribución
/// de teclado a otra (ñ, acentos, signos) y las que se usan para moverse por
/// Ajustes (Tab, Escape).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Enter,
    Space,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// De `A` a `Z`.
    Letter(char),
    /// Fila superior, de 0 a 9.
    Digit(u8),
    /// Teclado numérico, de 0 a 9.
    Numpad(u8),
    /// De F1 a F24.
    Function(u8),
}

const NAMED: [(Key, &str, &str); 12] = [
    (Key::Left, "ArrowLeft", "←"),
    (Key::Right, "ArrowRight", "→"),
    (Key::Up, "ArrowUp", "↑"),
    (Key::Down, "ArrowDown", "↓"),
    (Key::Enter, "Enter", "Enter"),
    (Key::Space, "Space", "Espacio"),
    (Key::Home, "Home", "Inicio"),
    (Key::End, "End", "Fin"),
    (Key::PageUp, "PageUp", "Re Pág"),
    (Key::PageDown, "PageDown", "Av Pág"),
    (Key::Insert, "Insert", "Insert"),
    (Key::Delete, "Delete", "Supr"),
];

impl Key {
    /// Texto para mostrar.
    pub fn label(self) -> String {
        match self {
            Key::Letter(letter) => letter.to_string(),
            Key::Digit(digit) => digit.to_string(),
            Key::Numpad(digit) => format!("Num {digit}"),
            Key::Function(number) => format!("F{number}"),
            named => NAMED
                .iter()
                .find(|(key, ..)| *key == named)
                .map(|(_, _, label)| (*label).to_owned())
                .unwrap_or_default(),
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::Letter(letter) => write!(f, "Key{letter}"),
            Key::Digit(digit) => write!(f, "Digit{digit}"),
            Key::Numpad(digit) => write!(f, "Numpad{digit}"),
            Key::Function(number) => write!(f, "F{number}"),
            named => {
                let name = NAMED.iter().find(|(key, ..)| key == named);
                f.write_str(name.map_or("", |(_, code, _)| code))
            }
        }
    }
}

impl FromStr for Key {
    type Err = ShortcutError;

    fn from_str(code: &str) -> Result<Self, Self::Err> {
        if let Some((key, ..)) = NAMED.iter().find(|(_, name, _)| *name == code) {
            return Ok(*key);
        }
        let unsupported = || ShortcutError::UnsupportedKey(code.to_owned());
        let digit = |text: &str| match text.as_bytes() {
            [digit @ b'0'..=b'9'] => Ok(digit - b'0'),
            _ => Err(unsupported()),
        };
        if let Some(letter) = code.strip_prefix("Key") {
            return match letter.as_bytes() {
                [letter @ b'A'..=b'Z'] => Ok(Key::Letter(char::from(*letter))),
                _ => Err(unsupported()),
            };
        }
        if let Some(number) = code.strip_prefix("Digit") {
            return digit(number).map(Key::Digit);
        }
        if let Some(number) = code.strip_prefix("Numpad") {
            return digit(number).map(Key::Numpad);
        }
        code.strip_prefix('F')
            .and_then(|number| number.parse().ok())
            .filter(|number| (1..=24).contains(number))
            .map(Key::Function)
            .ok_or_else(unsupported)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutError {
    UnsupportedKey(String),
    /// Sin Ctrl, Alt ni Windows, la tecla dejaría de funcionar al escribir.
    NeedsModifier,
    /// Otra acción ya usa la combinación.
    UsedBy(Action),
}

impl fmt::Display for ShortcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShortcutError::UnsupportedKey(key) => write!(f, "tecla no admitida: {key}"),
            ShortcutError::NeedsModifier => f.write_str("falta un modificador"),
            ShortcutError::UsedBy(action) => write!(f, "ya la usa otra acción: {action:?}"),
        }
    }
}

impl std::error::Error for ShortcutError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Tecla Windows o Comando.
    pub meta: bool,
    pub key: Key,
}

impl Shortcut {
    /// Los modificadores iniciales son los mismos en los dos sistemas.
    const fn ctrl_alt(key: Key) -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            meta: false,
            key,
        }
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (pressed, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.meta, "Meta"),
        ] {
            if pressed {
                write!(f, "{name}+")?;
            }
        }
        self.key.fmt(f)
    }
}

impl FromStr for Shortcut {
    type Err = ShortcutError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut parts: Vec<&str> = text.split('+').collect();
        let key = parts.pop().unwrap_or_default().parse()?;
        let mut shortcut = Self {
            ctrl: false,
            alt: false,
            shift: false,
            meta: false,
            key,
        };
        for modifier in parts {
            match modifier {
                "Ctrl" => shortcut.ctrl = true,
                "Alt" => shortcut.alt = true,
                "Shift" => shortcut.shift = true,
                "Meta" => shortcut.meta = true,
                other => return Err(ShortcutError::UnsupportedKey(other.to_owned())),
            }
        }
        if shortcut.ctrl || shortcut.alt || shortcut.meta {
            Ok(shortcut)
        } else {
            Err(ShortcutError::NeedsModifier)
        }
    }
}

impl TryFrom<String> for Shortcut {
    type Error = ShortcutError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Shortcut> for String {
    fn from(shortcut: Shortcut) -> Self {
        shortcut.to_string()
    }
}

/// Un atajo por acción, sin repetidos.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shortcuts {
    left: Shortcut,
    right: Shortcut,
    up: Shortcut,
    down: Shortcut,
    maximize: Shortcut,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            left: Shortcut::ctrl_alt(Key::Left),
            right: Shortcut::ctrl_alt(Key::Right),
            up: Shortcut::ctrl_alt(Key::Up),
            down: Shortcut::ctrl_alt(Key::Down),
            maximize: Shortcut::ctrl_alt(Key::Enter),
        }
    }
}

impl Shortcuts {
    pub fn get(&self, action: Action) -> Shortcut {
        match action {
            Action::Left => self.left,
            Action::Right => self.right,
            Action::Up => self.up,
            Action::Down => self.down,
            Action::Maximize => self.maximize,
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (Action, Shortcut)> + '_ {
        Action::ALL
            .into_iter()
            .map(|action| (action, self.get(action)))
    }

    /// Los mismos atajos con uno cambiado, si no coincide con ningún otro.
    pub fn with(&self, action: Action, shortcut: Shortcut) -> Result<Self, ShortcutError> {
        let mut changed = self.clone();
        *changed.slot(action) = shortcut;
        match changed.repeated(action) {
            Some(other) => Err(ShortcutError::UsedBy(other)),
            None => Ok(changed),
        }
    }

    /// Lee los atajos de un fichero de ajustes. Uno que falta o no se entiende
    /// conserva su valor inicial; si el resultado tiene repetidos, vuelven todos.
    pub(crate) fn from_json(value: &serde_json::Value) -> Self {
        let mut shortcuts = Self::default();
        for action in Action::ALL {
            let saved = serde_json::to_value(action)
                .ok()
                .and_then(|name| value.get(name.as_str()?)?.as_str()?.parse().ok());
            if let Some(shortcut) = saved {
                *shortcuts.slot(action) = shortcut;
            }
        }
        let repeated = Action::ALL
            .into_iter()
            .any(|action| shortcuts.repeated(action).is_some());
        if repeated { Self::default() } else { shortcuts }
    }

    fn slot(&mut self, action: Action) -> &mut Shortcut {
        match action {
            Action::Left => &mut self.left,
            Action::Right => &mut self.right,
            Action::Up => &mut self.up,
            Action::Down => &mut self.down,
            Action::Maximize => &mut self.maximize,
        }
    }

    /// Otra acción con la misma combinación.
    fn repeated(&self, action: Action) -> Option<Action> {
        let shortcut = self.get(action);
        self.iter()
            .find(|(other, used)| *other != action && *used == shortcut)
            .map(|(other, _)| other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_de_ida_y_vuelta() {
        for text in [
            "Ctrl+Alt+ArrowLeft",
            "Ctrl+Alt+Enter",
            "Alt+KeyK",
            "Ctrl+Shift+Digit7",
            "Meta+Numpad4",
            "Ctrl+Alt+Shift+Meta+F24",
        ] {
            assert_eq!(text.parse::<Shortcut>().unwrap().to_string(), text);
        }
    }

    #[test]
    fn rechaza_lo_que_no_sirve_como_atajo_global() {
        let error = |text: &str| text.parse::<Shortcut>().unwrap_err();
        assert_eq!(error("ArrowLeft"), ShortcutError::NeedsModifier);
        assert_eq!(error("Shift+KeyA"), ShortcutError::NeedsModifier);
        for text in [
            "",
            "Ctrl+",
            "Ctrl+Escape",
            "Ctrl+F25",
            "Ctrl+F0",
            "Ctrl+Keyñ",
            "Hyper+KeyA",
        ] {
            assert!(
                matches!(error(text), ShortcutError::UnsupportedKey(_)),
                "{text}"
            );
        }
    }

    #[test]
    fn no_admite_combinaciones_repetidas() {
        let shortcuts = Shortcuts::default();
        let taken = "Ctrl+Alt+Enter".parse().unwrap();
        assert_eq!(
            shortcuts.with(Action::Left, taken),
            Err(ShortcutError::UsedBy(Action::Maximize))
        );
        // Dejarlo como estaba no es repetirlo.
        assert_eq!(shortcuts.with(Action::Maximize, taken), Ok(shortcuts));
    }

    #[test]
    fn etiquetas() {
        assert_eq!(Key::Left.label(), "←");
        assert_eq!(Key::PageDown.label(), "Av Pág");
        assert_eq!(Key::Letter('K').label(), "K");
        assert_eq!(Key::Numpad(4).label(), "Num 4");
    }
}
