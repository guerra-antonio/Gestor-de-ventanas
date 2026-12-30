//! Ventana de laboratorio para las pruebas con ventanas reales. Se ejecuta en otro
//! proceso, como cualquier programa, y cuenta por la salida estándar lo que le pasa.
//!
//! ```text
//! ventana_prueba [estilo=normal|fija|sinmarco|completa|capa] [rect=X,Y,AN,AL]
//!                [min=AN,AL] [celda=AN,AL] [maximizada=si] [cuelgue=MS]
//! ```

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    laboratory::run();
}

#[cfg(windows)]
mod laboratory {
    use std::cell::Cell;
    use std::io::{BufRead, Write};
    use std::time::Duration;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    /// `wParam` milisegundos sin atender mensajes.
    const WM_BUSY: u32 = WM_APP + 1;
    /// Ajuste tardío al tamaño de celda, como hacen algunas terminales.
    const WM_SNAP: u32 = WM_APP + 2;

    thread_local! {
        static MINIMUM: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
        static CELL: Cell<(i32, i32)> = const { Cell::new((1, 1)) };
        /// Milisegundos que se cuelga en el próximo cambio de tamaño.
        static HANG: Cell<u64> = const { Cell::new(0) };
    }

    fn say(text: &str) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{text}");
        let _ = out.flush();
    }

    pub fn run() {
        let option = |name: &str| {
            std::env::args().skip(1).find_map(|argument| {
                argument
                    .strip_prefix(name)?
                    .strip_prefix('=')
                    .map(str::to_owned)
            })
        };
        let numbers = |name: &str| -> Vec<i32> {
            option(name)
                .map(|text| text.split(',').map(|n| n.parse().unwrap()).collect())
                .unwrap_or_default()
        };
        if let [width, height] = numbers("min")[..] {
            MINIMUM.set((width, height));
        }
        if let [width, height] = numbers("celda")[..] {
            CELL.set((width, height));
        }
        let style = match option("estilo").as_deref() {
            None | Some("normal") => WS_OVERLAPPEDWINDOW,
            Some("fija") => WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            Some("sinmarco") => WS_POPUP | WS_THICKFRAME,
            Some("completa" | "capa") => WS_POPUP,
            Some(other) => panic!("estilo desconocido: {other}"),
        };
        // Encima de todo, sin dibujar nada y dejando pasar el ratón.
        let extended = if option("estilo").as_deref() == Some("capa") {
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT
        } else {
            WINDOW_EX_STYLE(0)
        };
        let [x, y, width, height] = match numbers("rect")[..] {
            [x, y, width, height] => [x, y, width, height],
            _ => [400, 200, 900, 700],
        };

        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                lpszClassName: w!("GestorVentanaPrueba"),
                hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as *mut _),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&class), 0);
            let hwnd = CreateWindowExW(
                extended,
                class.lpszClassName,
                w!("Ventana de prueba de Gestor de Ventanas"),
                style,
                x,
                y,
                width,
                height,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let command = if option("maximizada").is_some() {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOWNORMAL
            };
            let _ = ShowWindow(hwnd, command);
            HANG.set(option("cuelgue").map_or(0, |ms| ms.parse().unwrap()));
            say(&format!("hwnd {}", hwnd.0 as isize));

            // La ventana se cierra cuando la prueba cierra la entrada estándar.
            let raw = hwnd.0 as isize;
            std::thread::spawn(move || {
                for _ in std::io::stdin().lock().lines() {}
                let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            });

            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    }

    unsafe extern "system" fn procedure(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_GETMINMAXINFO => {
                let (width, height) = MINIMUM.get();
                if width > 0 {
                    let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                    info.ptMinTrackSize = POINT {
                        x: width,
                        y: height,
                    };
                }
                LRESULT(0)
            }
            WM_WINDOWPOSCHANGED => {
                let position = unsafe { &*(lparam.0 as *const WINDOWPOS) };
                if !position.flags.contains(SWP_NOSIZE) {
                    std::thread::sleep(Duration::from_millis(HANG.replace(0)));
                }
                let mut rect = RECT::default();
                unsafe {
                    let _ = GetWindowRect(hwnd, &mut rect);
                }
                say(&format!(
                    "pos {} {} {} {}",
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top
                ));
                if CELL.get() != (1, 1) {
                    unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_SNAP, WPARAM(0), LPARAM(0));
                    }
                }
                LRESULT(0)
            }
            WM_SNAP => {
                let (cell_width, cell_height) = CELL.get();
                let mut rect = RECT::default();
                unsafe {
                    let _ = GetWindowRect(hwnd, &mut rect);
                }
                let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
                let snapped = (
                    width / cell_width * cell_width,
                    height / cell_height * cell_height,
                );
                if snapped != (width, height) {
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            0,
                            0,
                            snapped.0,
                            snapped.1,
                            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                say(&format!("tecla {}", wparam.0));
                unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
            }
            WM_SYSCOMMAND => {
                say(&format!("orden {:x}", wparam.0 & 0xfff0));
                unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
            }
            WM_BUSY => {
                std::thread::sleep(Duration::from_millis(wparam.0 as u64));
                LRESULT(0)
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        }
    }
}
