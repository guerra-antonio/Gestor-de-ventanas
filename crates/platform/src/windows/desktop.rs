//! Lectura y movimiento de ventanas de otros programas.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use gestor_core::{
    Desktop, Monitor, Rect, Refusal, Request, WindowState, Zone, monitor_for, settle_into,
};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INVALID_WINDOW_HANDLE, GetLastError, HWND, LPARAM, POINT, RECT,
    SetLastError, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmFlush, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, IsIconic, IsWindow, IsWindowArranged,
    IsWindowVisible, IsZoomed, MINMAXINFO, SHOW_WINDOW_CMD, SMTO_ABORTIFHUNG,
    SPI_GETCLIENTAREAANIMATION, SW_MAXIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
    SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageTimeoutW, SetWindowPlacement,
    SetWindowPos, ShowWindow, SystemParametersInfoW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WINDOWPLACEMENT, WM_GETMINMAXINFO, WS_CAPTION, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_MAXIMIZEBOX, WS_THICKFRAME,
};
use windows::core::BOOL;

use super::use_physical_pixels;

/// Lo que se espera a una aplicación antes de darla por ocupada. En una que
/// responde, la consulta tarda décimas de milisegundo.
const PATIENCE_MS: u32 = 50;

/// Lo que se espera a una aplicación que dejó de responder a mitad de un cambio.
const STUCK: Duration = Duration::from_secs(2);

/// Superficies del propio Windows que pueden tener el foco sin ser una ventana del
/// usuario: escritorio, barra de tareas, Inicio, búsqueda, vista de tareas…
const SHELL_CLASSES: [&str; 11] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "Windows.UI.Core.CoreWindow",
    "ControlCenterWindow",
    "XamlExplorerHostIslandWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
];

/// Ventana de cualquier programa. Es solo un número, así que puede pasar de un hilo
/// a otro. Si la ventana se cierra, las llamadas del sistema fallan sin más.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(isize);

impl WindowId {
    pub fn from_raw(raw: isize) -> Self {
        Self(raw)
    }

    /// Ventana principal a la que pertenece `hwnd`.
    pub(crate) fn root_of(hwnd: HWND) -> Option<Self> {
        let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
        (!root.is_invalid()).then_some(Self(root.0 as isize))
    }

    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }
}

/// `false` si en Windows están desactivados los efectos de animación.
pub fn system_wants_animations() -> bool {
    let mut enabled = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    enabled.as_bool()
}

/// Espera a que la pantalla muestre los últimos cambios. Marca el ritmo de las
/// animaciones, sea cual sea la frecuencia del monitor.
pub(super) fn wait_for_next_frame() {
    if unsafe { DwmFlush() }.is_err() {
        thread::sleep(Duration::from_millis(8));
    }
}

/// Ventana que tiene el foco en este momento.
pub fn active_window() -> Option<WindowId> {
    WindowId::root_of(unsafe { GetForegroundWindow() })
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(handle: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(handle, &mut info) }.as_bool() {
            list.push(Monitor {
                id: handle.0 as u64,
                bounds: to_rect(info.rcMonitor),
                area: to_rect(info.rcWork),
            });
        }
        true.into()
    }

    let mut list: Vec<Monitor> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut list as isize)) };
    list
}

/// Todas las ventanas principales que están delante de esta, sea lo que sean.
fn in_front_of(window: WindowId) -> Vec<WindowId> {
    struct Search {
        end: HWND,
        found: Vec<WindowId>,
    }

    unsafe extern "system" fn add(hwnd: HWND, search: LPARAM) -> BOOL {
        let search = unsafe { &mut *(search.0 as *mut Search) };
        if hwnd == search.end {
            return false.into();
        }
        search.found.push(WindowId(hwnd.0 as isize));
        true.into()
    }

    let mut search = Search {
        end: window.hwnd(),
        found: Vec::new(),
    };
    // Windows las recorre de delante hacia atrás. Pararlo a mitad cuenta como un error.
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut search as isize)) };
    search.found
}

pub struct WindowsDesktop {
    clock: Instant,
    hands: Hands,
}

impl WindowsDesktop {
    pub fn new() -> Self {
        Self {
            clock: Instant::now(),
            hands: Hands::new(),
        }
    }
}

impl Default for WindowsDesktop {
    fn default() -> Self {
        Self::new()
    }
}

impl Desktop for WindowsDesktop {
    type Window = WindowId;

    fn now(&self) -> Duration {
        self.clock.elapsed()
    }

    fn inspect(&mut self, window: WindowId) -> Option<WindowState> {
        let hwnd = window.hwnd();
        if !is_app_window(hwnd) {
            return None;
        }
        let frame = visible_frame(hwnd).ok()?;
        let monitor = monitor_for(&frame, &monitors())?;
        if is_full_screen(hwnd, &frame, &monitor) {
            return None;
        }
        Some(WindowState {
            frame,
            monitor,
            maximized: is_maximized(hwnd),
            can_maximize: has_style(hwnd, WS_MAXIMIZEBOX),
        })
    }

    fn above(&mut self, window: WindowId) -> Vec<(WindowId, Rect)> {
        in_front_of(window)
            .into_iter()
            .filter(|other| is_app_window(other.hwnd()) && !is_click_through(other.hwnd()))
            .filter_map(|other| Some((other, visible_frame(other.hwnd()).ok()?)))
            .collect()
    }

    fn apply(&mut self, window: WindowId, request: Request) -> Result<Option<Rect>, Refusal> {
        self.hands.apply(window, request).unwrap_or_else(|| {
            self.hands = Hands::new();
            Ok(None)
        })
    }
}

/// Hilo que hace los cambios.
///
/// Windows no vuelve de una de estas llamadas hasta que la aplicación la atiende. Si
/// se cuelga justo entonces, el hilo se abandona y se crea otro, para que los atajos
/// sigan funcionando con las demás ventanas.
struct Hands {
    jobs: Sender<(WindowId, Request)>,
    results: Receiver<Result<Option<Rect>, Refusal>>,
    abandoned: Arc<AtomicBool>,
}

impl Hands {
    fn new() -> Self {
        let (jobs, orders) = mpsc::channel::<(WindowId, Request)>();
        let (reply, results) = mpsc::channel();
        let abandoned = Arc::new(AtomicBool::new(false));
        let stop = abandoned.clone();
        thread::spawn(move || {
            use_physical_pixels();
            for (window, request) in orders {
                if reply.send(change(window.hwnd(), &request, &stop)).is_err() {
                    break;
                }
            }
        });
        Self {
            jobs,
            results,
            abandoned,
        }
    }

    /// `None` si la aplicación se quedó colgada.
    fn apply(&self, window: WindowId, request: Request) -> Option<Result<Option<Rect>, Refusal>> {
        self.jobs.send((window, request)).ok()?;
        self.results.recv_timeout(STUCK).ok()
    }
}

impl Drop for Hands {
    fn drop(&mut self) {
        // Si el hilo vuelve más tarde, no debe seguir con un cambio ya antiguo.
        self.abandoned.store(true, Ordering::Relaxed);
    }
}

fn change(hwnd: HWND, request: &Request, stop: &AtomicBool) -> Result<Option<Rect>, Refusal> {
    // Pudo cerrarse o minimizarse mientras se esperaba.
    if !is_app_window(hwnd) {
        return Err(Refusal::Failed);
    }
    let Some(minimum) = minimum_size(hwnd)? else {
        return Ok(None);
    };
    match request {
        Request::Place(zone) => place(hwnd, zone, minimum, stop)?,
        Request::Maximize => {
            // Al restaurar una ventana que estaba acoplada, Windows la llevaría a
            // donde estuvo antes de acoplarla. Dejarla suelta en el mismo sitio hace
            // que vuelva a él.
            if is_arranged(hwnd) {
                let frame = visible_frame(hwnd)?;
                leave_special_state(hwnd, &frame)?;
                set_frame(hwnd, &frame)?;
            }
            show(hwnd, SW_MAXIMIZE, true)?;
        }
        Request::Restore => show(hwnd, SW_RESTORE, false)?,
    }
    visible_frame(hwnd).map(Some)
}

fn place(hwnd: HWND, zone: &Zone, minimum: (i32, i32), stop: &AtomicBool) -> Result<(), Refusal> {
    let mut zone = *zone;
    if !has_style(hwnd, WS_THICKFRAME) {
        // De tamaño fijo: solo se mueve.
        let frame = visible_frame(hwnd)?;
        zone.target = zone.fit(frame.width, frame.height);
    }
    leave_special_state(hwnd, &zone.target)?;
    settle_into(&zone, minimum, |rect| {
        if stop.load(Ordering::Relaxed) {
            return Err(Refusal::Failed);
        }
        set_frame(hwnd, &rect)?;
        visible_frame(hwnd)
    })
    .map(|_| ())
}

/// Cambia entre maximizada y normal, y comprueba que ocurrió.
fn show(hwnd: HWND, command: SHOW_WINDOW_CMD, maximized: bool) -> Result<(), Refusal> {
    let _ = unsafe { ShowWindow(hwnd, command) };
    if is_maximized(hwnd) == maximized {
        Ok(())
    } else {
        Err(Refusal::Failed)
    }
}

/// `true` si es una ventana normal de un programa: visible, no minimizada y ajena a
/// la interfaz de Windows.
fn is_app_window(hwnd: HWND) -> bool {
    let usable = unsafe {
        IsWindow(Some(hwnd)).as_bool()
            && IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
    };
    usable && !is_cloaked(hwnd) && !is_shell_surface(hwnd)
}

fn is_shell_surface(hwnd: HWND) -> bool {
    // Menús, paneles y avisos flotantes. Las paletas de un programa tienen título.
    let floating = has_extended_style(hwnd, WS_EX_TOOLWINDOW);
    if floating && !has_style(hwnd, WS_CAPTION) {
        return true;
    }
    let mut buffer = [0; 64];
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) } as usize;
    let class = String::from_utf16_lossy(&buffer[..length]);
    SHELL_CLASSES.contains(&class.as_str())
}

/// Capa que deja pasar el ratón a lo que tiene debajo, como la de un medidor de
/// rendimiento. Se ve lo que hay detrás.
fn is_click_through(hwnd: HWND) -> bool {
    has_extended_style(hwnd, WS_EX_TRANSPARENT)
}

/// Ventanas que Windows mantiene ocultas aunque se declaren visibles, como las de
/// otro escritorio virtual o las aplicaciones suspendidas.
fn is_cloaked(hwnd: HWND) -> bool {
    dwm_attribute::<u32>(hwnd, DWMWA_CLOAKED).is_some_and(|cloaked| cloaked != 0)
}

/// Un vídeo, una presentación o un juego que cubre el monitor entero. Moverlo lo
/// dejaría a medias: con otro tamaño, pero todavía en modo de pantalla completa.
fn is_full_screen(hwnd: HWND, frame: &Rect, monitor: &Monitor) -> bool {
    let covers = frame.overlap(&monitor.bounds) == monitor.bounds.surface();
    // Sin barra de tareas a la vista, una ventana maximizada también lo cubre todo.
    let just_maximized = is_maximized(hwnd) && monitor.area == monitor.bounds;
    covers && !has_style(hwnd, WS_CAPTION) && !just_maximized
}

fn is_maximized(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd) }.as_bool()
}

/// Acoplada por Windows a un lado o a una esquina.
fn is_arranged(hwnd: HWND) -> bool {
    unsafe { IsWindowArranged(hwnd) }.as_bool()
}

fn has_style(hwnd: HWND, style: WINDOW_STYLE) -> bool {
    let current = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
    WINDOW_STYLE(current as u32).contains(style)
}

fn has_extended_style(hwnd: HWND, style: WINDOW_EX_STYLE) -> bool {
    let current = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    WINDOW_EX_STYLE(current as u32).contains(style)
}

fn dwm_attribute<T: Default>(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            attribute,
            (&raw mut value).cast(),
            size_of::<T>() as u32,
        )
    }
    .ok()
    .map(|()| value)
}

/// Rectángulo que maneja el sistema, con los márgenes invisibles incluidos.
fn outer_frame(hwnd: HWND) -> Result<Rect, Refusal> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.map_err(refusal)?;
    Ok(to_rect(rect))
}

/// Rectángulo que se ve en pantalla.
fn visible_frame(hwnd: HWND) -> Result<Rect, Refusal> {
    match dwm_attribute::<RECT>(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS) {
        Some(rect) => Ok(to_rect(rect)),
        None => outer_frame(hwnd),
    }
}

/// Pregunta a la ventana su tamaño mínimo visible. La misma consulta sirve para
/// saber si responde y si se tiene permiso para manejarla.
///
/// Devuelve `None` si la aplicación está ocupada.
fn minimum_size(hwnd: HWND) -> Result<Option<(i32, i32)>, Refusal> {
    let mut info = MINMAXINFO::default();
    let answered = unsafe {
        SetLastError(WIN32_ERROR(0));
        SendMessageTimeoutW(
            hwnd,
            WM_GETMINMAXINFO,
            WPARAM(0),
            LPARAM(&raw mut info as isize),
            SMTO_ABORTIFHUNG,
            PATIENCE_MS,
            None,
        )
    };
    if answered.0 == 0 {
        return match unsafe { GetLastError() } {
            ERROR_ACCESS_DENIED => Err(Refusal::AccessDenied),
            ERROR_INVALID_WINDOW_HANDLE => Err(Refusal::Failed),
            _ => Ok(None),
        };
    }
    let POINT { x, y } = info.ptMinTrackSize;
    let outer = outer_frame(hwnd)?;
    let visible = visible_frame(hwnd)?;
    Ok(Some((
        x - (outer.width - visible.width),
        y - (outer.height - visible.height),
    )))
}

/// Devuelve al estado normal una ventana maximizada o acoplada por Windows, ya en
/// su destino, para que no se vea pasar por su tamaño anterior.
fn leave_special_state(hwnd: HWND, target: &Rect) -> Result<(), Refusal> {
    if !is_maximized(hwnd) && !is_arranged(hwnd) {
        return Ok(());
    }
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(hwnd, &mut placement) }.map_err(refusal)?;
    placement.showCmd = SW_RESTORE.0 as u32;
    placement.flags = Default::default();
    placement.rcNormalPosition = to_workspace(target);
    unsafe { SetWindowPlacement(hwnd, &placement) }.map_err(refusal)
}

/// Las coordenadas de una posición guardada no cuentan el espacio de una barra de
/// tareas situada arriba o a la izquierda. El ajuste posterior corrige el resto.
fn to_workspace(rect: &Rect) -> RECT {
    let (dx, dy) = monitor_for(rect, &monitors()).map_or((0, 0), |monitor| {
        (
            monitor.area.x - monitor.bounds.x,
            monitor.area.y - monitor.bounds.y,
        )
    });
    RECT {
        left: rect.x - dx,
        top: rect.y - dy,
        right: rect.right() - dx,
        bottom: rect.bottom() - dy,
    }
}

/// Coloca el rectángulo visible, compensando los márgenes invisibles que tenga la
/// ventana en este momento.
fn set_frame(hwnd: HWND, rect: &Rect) -> Result<(), Refusal> {
    let outer = outer_frame(hwnd)?;
    let visible = visible_frame(hwnd)?;
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            rect.x - (visible.x - outer.x),
            rect.y - (visible.y - outer.y),
            rect.width + (outer.width - visible.width),
            rect.height + (outer.height - visible.height),
            SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
        )
    }
    .map_err(refusal)
}

fn refusal(error: windows::core::Error) -> Refusal {
    if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
        Refusal::AccessDenied
    } else {
        Refusal::Failed
    }
}

fn to_rect(rect: RECT) -> Rect {
    Rect::from_edges(rect.left, rect.top, rect.right, rect.bottom)
}
