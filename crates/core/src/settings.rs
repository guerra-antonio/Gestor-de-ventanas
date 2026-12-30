//! Preferencias del usuario. Es lo único que sobrevive a un reinicio.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::placement::GridMode;
use crate::shortcut::Shortcuts;

pub const MIN_TIMEOUT_MS: u32 = 100;
pub const MAX_TIMEOUT_MS: u32 = 3000;
pub const DEFAULT_TIMEOUT_MS: u32 = 1000;

pub fn clamp_timeout_ms(milliseconds: u32) -> u32 {
    milliseconds.clamp(MIN_TIMEOUT_MS, MAX_TIMEOUT_MS)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Tiempo entre pulsaciones.
    pub timeout_ms: u32,
    /// Cuadrículas que se usan.
    pub grid_mode: GridMode,
    pub shortcuts: Shortcuts,
    /// Las ventanas se deslizan hasta su sitio en lugar de saltar.
    pub animated: bool,
    /// Ya se mostró la bienvenida.
    pub welcomed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timeout_ms: DEFAULT_TIMEOUT_MS,
            grid_mode: GridMode::default(),
            shortcuts: Shortcuts::default(),
            animated: true,
            welcomed: false,
        }
    }
}

impl Settings {
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.into())
    }

    /// Lee los ajustes campo a campo: uno dañado, ausente o de otra versión vuelve
    /// a su valor inicial sin arrastrar a los demás.
    fn from_json(value: &Value) -> Self {
        let default = Self::default();
        Self {
            timeout_ms: value["timeoutMs"]
                .as_u64()
                .map_or(default.timeout_ms, |ms| {
                    clamp_timeout_ms(ms.try_into().unwrap_or(u32::MAX))
                }),
            grid_mode: GridMode::deserialize(&value["gridMode"]).unwrap_or(default.grid_mode),
            shortcuts: Shortcuts::from_json(&value["shortcuts"]),
            animated: value["animated"].as_bool().unwrap_or(default.animated),
            welcomed: value["welcomed"].as_bool().unwrap_or(default.welcomed),
        }
    }
}

/// Fichero de ajustes.
#[derive(Clone, Debug)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Nunca falla: sin fichero, o si no se entiende, se usan los valores
    /// iniciales. Un fichero ilegible se aparta en vez de sobrescribirlo.
    pub fn load(&self) -> Settings {
        let Ok(text) = fs::read_to_string(&self.path) else {
            return Settings::default();
        };
        match serde_json::from_str(&text) {
            Ok(value) => Settings::from_json(&value),
            Err(_) => {
                let _ = fs::rename(&self.path, self.path.with_extension("json.bak"));
                Settings::default()
            }
        }
    }

    /// Escribe en un fichero aparte y lo cambia por el anterior, para que un corte
    /// a medias no deje unos ajustes incompletos.
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let temporary = self.path.with_extension("json.tmp");
        let mut file = fs::File::create(&temporary)?;
        serde_json::to_writer_pretty(&mut file, settings)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::Action;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("gestor-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn store(&self) -> SettingsStore {
            SettingsStore::new(self.0.join("ajustes").join("settings.json"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn read(text: &str) -> Settings {
        Settings::from_json(&serde_json::from_str(text).unwrap())
    }

    #[test]
    fn sin_fichero_se_usan_los_valores_iniciales() {
        let folder = Folder::new("inicial");
        let settings = folder.store().load();
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.timeout_ms, 1000);
    }

    /// Prueba 15: 637 ms sobrevive a cerrar y abrir. Prueba 49: también un atajo.
    #[test]
    fn los_cambios_sobreviven_a_un_reinicio() {
        let folder = Folder::new("reinicio");
        let shortcut = "Ctrl+Meta+KeyJ".parse().unwrap();
        let settings = Settings {
            timeout_ms: 637,
            grid_mode: GridMode::Quadrants,
            shortcuts: Shortcuts::default().with(Action::Left, shortcut).unwrap(),
            animated: false,
            welcomed: true,
        };
        folder.store().save(&settings).unwrap();
        assert_eq!(folder.store().load(), settings);

        // Guardar otra vez sustituye el fichero anterior.
        let settings = Settings {
            timeout_ms: 500,
            ..settings
        };
        folder.store().save(&settings).unwrap();
        assert_eq!(folder.store().load(), settings);
    }

    #[test]
    fn un_campo_danado_no_arrastra_a_los_demas() {
        let settings = read(
            r#"{ "timeoutMs": "mucho", "welcomed": true, "futuro": 1,
                 "shortcuts": { "left": "Alt+KeyH", "right": "ArrowRight", "up": 7 } }"#,
        );
        assert_eq!(settings.timeout_ms, 1000);
        // Unos ajustes de antes de que existiera la animación la estrenan activada.
        assert!(settings.animated);
        assert!(settings.welcomed);
        let expected = Shortcuts::default()
            .with(Action::Left, "Alt+KeyH".parse().unwrap())
            .unwrap();
        assert_eq!(settings.shortcuts, expected);
    }

    #[test]
    fn la_cuadricula_elegida_se_guarda_con_un_nombre_estable() {
        for (mode, name) in [
            (GridMode::Auto, "auto"),
            (GridMode::Ultrawide, "ultrawide"),
            (GridMode::Quadrants, "quadrants"),
        ] {
            let settings = Settings {
                grid_mode: mode,
                ..Settings::default()
            };
            let json = serde_json::to_value(&settings).unwrap();
            assert_eq!(json["gridMode"], name);
            assert_eq!(Settings::from_json(&json).grid_mode, mode);
        }
        // Sin elegir, o con una que no existe, decide el monitor.
        assert_eq!(read("{}").grid_mode, GridMode::Auto);
        assert_eq!(
            read(r#"{ "gridMode": "hexágonos" }"#).grid_mode,
            GridMode::Auto
        );
        assert_eq!(read(r#"{ "gridMode": 4 }"#).grid_mode, GridMode::Auto);
    }
    #[test]
    fn el_tiempo_siempre_queda_dentro_de_los_limites() {
        assert_eq!(read(r#"{ "timeoutMs": 5 }"#).timeout_ms, 100);
        assert_eq!(read(r#"{ "timeoutMs": 99999999999 }"#).timeout_ms, 3000);
        assert_eq!(read(r#"{ "timeoutMs": 1234 }"#).timeout_ms, 1234);
    }

    #[test]
    fn unos_atajos_repetidos_vuelven_a_los_iniciales() {
        let settings = read(r#"{ "shortcuts": { "left": "Ctrl+Alt+ArrowRight" } }"#);
        assert_eq!(settings.shortcuts, Shortcuts::default());
    }

    #[test]
    fn un_fichero_ilegible_se_aparta() {
        let folder = Folder::new("ilegible");
        let store = folder.store();
        store.save(&Settings::default()).unwrap();
        fs::write(store.path(), "{ a medias").unwrap();
        assert_eq!(store.load(), Settings::default());
        let backup = store.path().with_extension("json.bak");
        assert_eq!(fs::read_to_string(backup).unwrap(), "{ a medias");
    }
}
