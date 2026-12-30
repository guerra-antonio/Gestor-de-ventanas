//! Arranque con la sesión y permisos de administrador.
//!
//! Sin esos permisos, Windows no deja mover las ventanas de los programas que sí los
//! tienen (el Administrador de tareas, una consola de administrador…). Para no pedir
//! confirmación en cada arranque se usa una tarea programada, que se crea una vez.
//!
//! La tarea ejecuta el programa con todos los permisos, así que solo se ofrece si está
//! instalado en Archivos de programa, donde ningún otro puede cambiarlo sin permiso.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::{env, io, ptr};

use windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HANDLE,
    HLOCAL, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER,
    TokenElevationType, TokenElevationTypeFull, TokenElevationTypeLimited, TokenUser,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::Win32::System::TaskScheduler::{
    ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TaskScheduler,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{BSTR, HSTRING, PCWSTR, PWSTR, Result, w};

use super::shell::escape_xml;

/// Se abrió al iniciar la sesión: no debe mostrar ninguna ventana.
pub const AT_LOGIN: &str = "--inicio";
/// Lo abrió la tarea programada.
pub const FROM_TASK: &str = "--desde-tarea";
/// Orden para la copia con permisos que solo crea o quita la tarea, y para quién. Al dar
/// permiso, Windows puede ejecutarla con otra cuenta.
const TASK_ORDER: &str = "--tarea=";
const TASK_USER: &str = "--usuario=";

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Aquí anota el Administrador de tareas los programas de inicio que se desactivan.
const APPROVED: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");

/// Forma en que arranca el programa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartupMode {
    pub at_login: bool,
    pub administrator: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupError {
    /// El usuario no dio permiso.
    Cancelled,
    Failed,
}

pub struct Startup {
    name: String,
    program: PathBuf,
}

impl Startup {
    pub fn new(name: &str) -> io::Result<Self> {
        Ok(Self {
            name: name.to_owned(),
            program: env::current_exe()?,
        })
    }

    pub fn mode(&self) -> StartupMode {
        match self.task() {
            Some(at_login) => StartupMode {
                at_login,
                administrator: true,
            },
            None => StartupMode {
                at_login: self.runs_at_login(),
                administrator: false,
            },
        }
    }

    /// Cambia la forma de arrancar. Pide permiso de administrador solo si hay que tocar
    /// la tarea programada.
    pub fn set_mode(&self, mode: StartupMode) -> std::result::Result<(), StartupError> {
        let wanted = mode.administrator.then_some(mode.at_login);
        if self.task() != wanted {
            let user = current_user().map_err(|_| StartupError::Failed)?;
            if is_administrator() {
                self.write_task(wanted, &user)
                    .map_err(|_| StartupError::Failed)?;
            } else {
                self.ask_for_task(wanted, &user)?;
            }
        }
        self.set_runs_at_login(mode.at_login && !mode.administrator)
            .map_err(|_| StartupError::Failed)
    }

    /// `true` si tiene sentido ofrecer los permisos de administrador: el programa está
    /// en una carpeta protegida y el usuario los tiene.
    pub fn can_be_administrator(&self) -> bool {
        let rights = elevation();
        self.is_protected()
            && (rights == Some(TokenElevationTypeLimited) || rights == Some(TokenElevationTypeFull))
    }

    /// Cumple la orden de crear o quitar la tarea, si es para lo que se abrió esta
    /// copia del programa. Devuelve su código de salida.
    pub fn obey(&self, arguments: impl Iterator<Item = String>) -> Option<u8> {
        let arguments: Vec<String> = arguments.collect();
        let value = |option: &str| {
            arguments
                .iter()
                .find_map(|argument| argument.strip_prefix(option))
        };
        let task = match value(TASK_ORDER)? {
            "no" => None,
            "manual" => Some(false),
            "inicio" => Some(true),
            _ => return Some(2),
        };
        let user = value(TASK_USER).unwrap_or_default();
        Some(self.write_task(task, user).is_err().into())
    }

    /// Abre otra copia con permisos de administrador, si está configurado así.
    pub fn launch_as_administrator(&self) -> bool {
        self.task().is_some()
            && with_tasks(|folder| unsafe {
                folder
                    .GetTask(&BSTR::from(&self.name))?
                    .Run(&VARIANT::default())?;
                Ok(())
            })
            .is_ok()
    }

    /// Si existe la tarea de este programa, y si se abre con la sesión.
    fn task(&self) -> Option<bool> {
        let xml = with_tasks(|folder| unsafe { folder.GetTask(&BSTR::from(&self.name))?.Xml() })
            .ok()?
            .to_string();
        xml.contains(&format!("<Command>{}</Command>", self.escaped_program()))
            .then(|| xml.contains("<LogonTrigger>"))
    }

    /// Crea la tarea, con o sin arranque automático, o la quita.
    fn write_task(&self, task: Option<bool>, user: &str) -> Result<()> {
        let name = BSTR::from(&self.name);
        let Some(at_login) = task else {
            return with_tasks(|folder| unsafe { folder.DeleteTask(&name, 0) });
        };
        if !self.is_protected() || !is_user(user) {
            return Err(E_ACCESSDENIED.into());
        }
        let xml = BSTR::from(self.task_xml(at_login, user, "HighestAvailable"));
        with_tasks(|folder| self.register(folder, &name, &xml))
    }

    fn register(&self, folder: &ITaskFolder, name: &BSTR, xml: &BSTR) -> Result<()> {
        let none = VARIANT::default();
        unsafe {
            folder.RegisterTask(
                name,
                xml,
                TASK_CREATE_OR_UPDATE.0,
                &none,
                &none,
                TASK_LOGON_INTERACTIVE_TOKEN,
                &none,
            )
        }
        .map(|_| ())
    }

    fn task_xml(&self, at_login: bool, user: &str, level: &str) -> String {
        let trigger = if at_login {
            format!("<LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger>")
        } else {
            String::new()
        };
        // Sin límite de duración, también con batería y con prioridad normal: las que
        // trae una tarea por defecto harían lento o cerrarían un programa residente.
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>{trigger}</Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>{level}</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{}</Command>
      <Arguments>{AT_LOGIN} {FROM_TASK}</Arguments>
    </Exec>
  </Actions>
</Task>"#,
            self.escaped_program()
        )
    }

    fn escaped_program(&self) -> String {
        escape_xml(&self.program.to_string_lossy())
    }

    /// Repite el programa con permisos de administrador, solo para cambiar la tarea.
    fn ask_for_task(
        &self,
        task: Option<bool>,
        user: &str,
    ) -> std::result::Result<(), StartupError> {
        let order = match task {
            None => "no",
            Some(false) => "manual",
            Some(true) => "inicio",
        };
        let file = HSTRING::from(self.program.as_path());
        let parameters = HSTRING::from(format!("{TASK_ORDER}{order} {TASK_USER}{user}"));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(parameters.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        if let Err(error) = unsafe { ShellExecuteExW(&mut info) } {
            return Err(if error.code() == ERROR_CANCELLED.to_hresult() {
                StartupError::Cancelled
            } else {
                StartupError::Failed
            });
        }
        let mut code = 1;
        unsafe {
            if WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0 {
                let _ = GetExitCodeProcess(info.hProcess, &mut code);
            }
            let _ = CloseHandle(info.hProcess);
        }
        if code == 0 {
            Ok(())
        } else {
            Err(StartupError::Failed)
        }
    }

    fn is_protected(&self) -> bool {
        program_files().is_some_and(|folder| self.program.starts_with(folder))
    }

    fn runs_at_login(&self) -> bool {
        let name = HSTRING::from(&self.name);
        let mut size = 0;
        let exists = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                &name,
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut size),
            )
        } == ERROR_SUCCESS;
        // Un primer byte impar significa desactivado.
        let mut approved = [0_u8; 12];
        let mut size = approved.len() as u32;
        let disabled = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                APPROVED,
                &name,
                RRF_RT_REG_BINARY,
                None,
                Some(approved.as_mut_ptr().cast::<c_void>()),
                Some(&mut size),
            )
        } == ERROR_SUCCESS
            && approved[0] % 2 == 1;
        exists && !disabled
    }

    fn set_runs_at_login(&self, enabled: bool) -> Result<()> {
        let name = HSTRING::from(&self.name);
        let forget =
            |key: PCWSTR| match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, &name) } {
                ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
                error => error.ok(),
            };
        forget(APPROVED)?;
        if !enabled {
            return forget(RUN);
        }
        let command = format!("\"{}\" {AT_LOGIN}", self.program.display());
        let command: Vec<u16> = command.encode_utf16().chain([0]).collect();
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                &name,
                REG_SZ.0,
                Some(command.as_ptr().cast::<c_void>()),
                size_of_val(command.as_slice()) as u32,
            )
        }
        .ok()
    }
}

/// `true` si este proceso tiene permisos de administrador.
pub fn is_administrator() -> bool {
    elevation() == Some(TokenElevationTypeFull)
}

fn elevation() -> Option<TOKEN_ELEVATION_TYPE> {
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut size = 0;
    with_token(|token| unsafe {
        GetTokenInformation(
            token,
            TokenElevationType,
            Some((&raw mut kind).cast()),
            size_of_val(&kind) as u32,
            &mut size,
        )
    })
    .ok()
    .map(|()| kind)
}

/// Identificador del usuario (`S-1-5-…`).
fn current_user() -> Result<String> {
    let class: TOKEN_INFORMATION_CLASS = TokenUser;
    // Alineado como los punteros que contiene, y con sitio de sobra para el SID.
    let mut buffer = [0_u64; 16];
    let mut size = 0;
    with_token(|token| unsafe {
        GetTokenInformation(
            token,
            class,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut size,
        )
    })?;
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut text = PWSTR(ptr::null_mut());
    unsafe {
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let user = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(user?)
    }
}

/// Comprueba la forma del identificador antes de escribirlo en la tarea.
fn is_user(text: &str) -> bool {
    text.strip_prefix("S-1-").is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '-')
    })
}

fn with_token<T>(action: impl FnOnce(HANDLE) -> Result<T>) -> Result<T> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let result = action(token);
        let _ = CloseHandle(token);
        result
    }
}

fn program_files() -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()?;
        let folder = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        folder.map(|folder| Path::new(&folder).to_owned())
    }
}

/// Da acceso a la carpeta principal del Programador de tareas.
fn with_tasks<T>(action: impl FnOnce(&ITaskFolder) -> Result<T>) -> Result<T> {
    // Si el hilo ya usa COM de otra forma, sirve igual.
    let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let result = (|| unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        service.Connect(&none, &none, &none, &none)?;
        action(&service.GetFolder(&BSTR::from("\\"))?)
    })();
    if initialized {
        unsafe { CoUninitialize() };
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn startup(name: &str) -> Startup {
        Startup {
            name: format!("Gestor prueba {name} {}", std::process::id()),
            program: r"C:\Carpeta & cía\programa.exe".into(),
        }
    }

    #[test]
    fn abrir_al_iniciar_sesion_se_activa_y_se_desactiva() {
        let startup = startup("inicio");
        assert!(!startup.runs_at_login());
        startup.set_runs_at_login(true).unwrap();
        assert!(startup.runs_at_login());

        // Desactivado desde el Administrador de tareas, y vuelto a activar aquí.
        let disabled = [3_u8, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                APPROVED,
                &HSTRING::from(&startup.name),
                windows::Win32::System::Registry::REG_BINARY.0,
                Some(disabled.as_ptr().cast()),
                12,
            )
        }
        .ok()
        .unwrap();
        assert!(!startup.runs_at_login());
        startup.set_runs_at_login(true).unwrap();
        assert!(startup.runs_at_login());

        startup.set_runs_at_login(false).unwrap();
        assert!(!startup.runs_at_login());
        // Quitarlo dos veces no es un error.
        startup.set_runs_at_login(false).unwrap();
    }

    /// Windows acepta la definición de la tarea. Se registra sin permisos especiales y
    /// se borra al momento.
    #[test]
    fn la_tarea_programada_es_valida() {
        let startup = startup("tarea");
        assert_eq!(startup.task(), None);
        let name = BSTR::from(&startup.name);
        let user = current_user().unwrap();
        assert!(is_user(&user), "{user}");
        let xml = startup.task_xml(false, &user, "LeastPrivilege");
        with_tasks(|folder| startup.register(folder, &name, &BSTR::from(xml))).unwrap();
        let found = startup.task();
        with_tasks(|folder| unsafe { folder.DeleteTask(&name, 0) }).unwrap();
        assert_eq!(found, Some(false));
        assert_eq!(startup.task(), None);
    }

    #[test]
    fn fuera_de_archivos_de_programa_no_se_ofrecen_mas_permisos() {
        let mut startup = startup("carpeta");
        assert!(!startup.can_be_administrator());
        assert!(
            startup
                .write_task(Some(true), "S-1-5-21-1-2-3-1001")
                .is_err()
        );
        startup.program = program_files().unwrap().join("Gestor").join("programa.exe");
        assert!(startup.is_protected());
        for wrong in ["", "S-1-", "Pepe", "S-1-5</UserId>"] {
            assert!(startup.write_task(Some(true), wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn solo_obedece_las_ordenes_que_conoce() {
        let startup = startup("ordenes");
        let obey = |arguments: &[&str]| startup.obey(arguments.iter().map(|a| (*a).to_owned()));
        assert_eq!(obey(&["programa.exe", AT_LOGIN]), None);
        assert_eq!(obey(&["programa.exe", "--tarea=todo"]), Some(2));
        // Fuera de Archivos de programa no la cumple.
        assert_eq!(obey(&["programa.exe", "--tarea=inicio"]), Some(1));
        // Quitar una tarea que no existe tampoco es un éxito.
        assert_eq!(obey(&["programa.exe", "--tarea=no"]), Some(1));
    }
}
