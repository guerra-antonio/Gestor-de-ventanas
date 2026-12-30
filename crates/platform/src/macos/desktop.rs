//! Lectura y movimiento de las ventanas.
//!
//! Se trabaja en puntos enteros con el origen arriba a la izquierda de la pantalla
//! principal, como Accesibilidad. AppKit cuenta desde abajo.

use std::ffi::c_void;
use std::process;
use std::ptr::{NonNull, null, null_mut};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use dispatch2::run_on_main;
use gestor_core::{
    Desktop, Monitor, Rect, Refusal, Request, WindowState, Zone, monitor_for, settle_into,
};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSScreen, NSWindow, NSWindowStyleMask, NSWorkspace};
use objc2_core_foundation::{
    CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo,
    CGWindowListCreateDescriptionFromArray, CGWindowListOption, kCGWindowAlpha, kCGWindowBounds,
    kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerPID,
};
use objc2_core_video::{CVDisplayLink, CVOptionFlags, CVReturn, CVTimeStamp, kCVReturnSuccess};
use objc2_foundation::{NSNumber, NSRect, ns_string};

use super::element::{Element, Facts, Failure, PATIENCE};
use super::permission::has_permission;

/// Lo que se espera a una aplicación que dejó de responder a mitad de un cambio.
const STUCK: Duration = Duration::from_secs(2);

/// Lo más que se pasa del tamaño pedido una ventana que se ajusta a filas y columnas. Si
/// se pasa de más, es que no admite uno menor.
const CELL: i32 = 48;

/// Ventanas de las que se recuerda cómo llegar a ellas y su tamaño mínimo.
const MAX_KNOWN: usize = 64;

/// Por debajo de esta opacidad, una ventana deja ver lo que tiene detrás.
const OPAQUE: f64 = 0.5;

/// Lo más que cambia de alto una ventana al aparecer su barra de pestañas.
const TAB_BAR: i32 = 48;

/// Ventana de cualquier programa. Es solo su número en el sistema, así que puede pasar
/// de un hilo a otro. Si la ventana se cierra, las consultas fallan sin más.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(u32);

impl WindowId {
    /// Ninguna ventana. Sirve para avisar de que la anterior dejó de estar activa.
    pub(super) const NONE: Self = Self(0);

    pub fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    pub(super) fn of(element: &Element) -> Option<Self> {
        element.number().map(Self)
    }

    /// De este mismo programa. Las que no están a la vista no tienen número.
    pub(super) fn own(window: &NSWindow) -> Option<Self> {
        let number = u32::try_from(window.windowNumber()).ok()?;
        (number != 0).then_some(Self(number))
    }
}

/// Forma de llegar a una ventana.
#[derive(Clone)]
enum Handle {
    Foreign(Element),
    /// De este mismo programa. Se maneja desde el hilo principal: por Accesibilidad, la
    /// interfaz se tocaría desde otro.
    Own(WindowId),
}

/// `false` si en Ajustes del Sistema está activado «Reducir movimiento».
pub fn system_wants_animations() -> bool {
    !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Ventana que tiene el foco en este momento.
pub fn active_window() -> Option<WindowId> {
    Some(focus()?.0)
}

/// La ventana activa y la forma de llegar a ella. Esta falta si la aplicación no contesta
/// o si no hay permiso: entonces cuenta la que el sistema tiene delante.
fn focus() -> Option<(WindowId, Option<Handle>)> {
    let pid = front_application()?;
    if pid == own_pid() {
        let window = run_on_main(|mtm| {
            let window = NSApplication::sharedApplication(mtm).keyWindow()?;
            WindowId::own(&window)
        })?;
        return Some((window, Some(Handle::Own(window))));
    }
    match Element::application(pid).focused_window() {
        Ok(element) => {
            let element = element?;
            Some((WindowId::of(&element)?, Some(Handle::Foreign(element))))
        }
        Err(_) => {
            let front = listed_windows().into_iter().find(|w| w.pid == pid)?;
            Some((front.window, None))
        }
    }
}

pub(super) fn front_application() -> Option<i32> {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(front.processIdentifier())
}

pub(super) fn own_pid() -> i32 {
    process::id() as i32
}

/// Lo que había al pulsar un atajo. Se anota en el hilo principal, el único desde el que
/// macOS deja mirar las pantallas, y se usa en el de ventanas.
pub(super) struct Scene {
    window: Option<WindowId>,
    handle: Option<Handle>,
    monitors: Vec<Monitor>,
}

impl Scene {
    pub fn now() -> Self {
        let (window, handle) = focus().unzip();
        Self {
            window,
            handle: handle.flatten(),
            monitors: monitors(),
        }
    }

    pub fn window(&self) -> Option<WindowId> {
        self.window
    }
}

/// Las pantallas, con la principal delante. Hay que mirarlas cada vez: el área útil cambia
/// con el Dock y con la barra de menús.
pub fn monitors() -> Vec<Monitor> {
    run_on_main(|mtm| {
        let height = primary_height(mtm);
        NSScreen::screens(mtm)
            .iter()
            .filter_map(|screen| {
                let description = screen.deviceDescription();
                let number = description.objectForKey(ns_string!("NSScreenNumber"))?;
                Some(Monitor {
                    id: number.downcast::<NSNumber>().ok()?.as_u64(),
                    bounds: flip(screen.frame(), height),
                    area: usable_area(&screen, height),
                })
            })
            .collect()
    })
}

/// Lo que dejan libre la barra de menús y el Dock.
fn usable_area(screen: &NSScreen, primary_height: f64) -> Rect {
    let mut area = flip(screen.visibleFrame(), primary_height);
    // Con el Dock abajo, macOS no deja crecer una ventana hasta tocarlo: guarda un punto.
    if area.bottom() < flip(screen.frame(), primary_height).bottom() {
        area.height -= 1;
    }
    area
}

fn primary_height(mtm: MainThreadMarker) -> f64 {
    NSScreen::screens(mtm)
        .firstObject()
        .map_or(0.0, |screen| screen.frame().size.height)
}

/// De las coordenadas de AppKit a las nuestras.
fn flip(rect: NSRect, height: f64) -> Rect {
    let NSRect { origin, size } = rect;
    Rect::from_edges(
        origin.x.round() as i32,
        (height - origin.y - size.height).round() as i32,
        (origin.x + size.width).round() as i32,
        (height - origin.y).round() as i32,
    )
}

/// Lo que el propio sistema sabe de una ventana, sin preguntar a su aplicación.
struct Listed {
    window: WindowId,
    pid: i32,
    frame: Rect,
    opacity: f64,
}

/// Ventanas a la vista, de delante atrás. Solo las corrientes: ni menús ni avisos.
fn listed_windows() -> Vec<Listed> {
    let options =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    read(CGWindowListCopyWindowInfo(options, 0))
}

/// Una ventana, aunque no esté a la vista.
fn listed_window(window: WindowId) -> Option<Listed> {
    // La lista lleva los números tal cual, en el sitio de los punteros.
    let mut number = window.0 as usize as *const c_void;
    let numbers = unsafe { CFArray::new(None, &mut number, 1, null()) };
    read(unsafe { CGWindowListCreateDescriptionFromArray(numbers.as_deref()) }).pop()
}

fn read(list: Option<CFRetained<CFArray>>) -> Vec<Listed> {
    let Some(list) = list else {
        return Vec::new();
    };
    // SAFETY: es una lista de diccionarios con texto como clave.
    let list: CFRetained<CFArray<CFDictionary<CFString, CFType>>> =
        unsafe { CFRetained::cast_unchecked(list) };
    list.iter()
        .filter_map(|entry| {
            let value = |key: &CFString| entry.get(key)?.downcast::<CFNumber>().ok();
            let number = |key| value(key)?.as_i32();
            if number(unsafe { kCGWindowLayer })? != 0 {
                return None;
            }
            let bounds = entry.get(unsafe { kCGWindowBounds })?;
            let bounds = bounds.downcast::<CFDictionary>().ok()?;
            let mut frame = CGRect::default();
            let read = unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut frame) };
            read.then_some(Listed {
                window: WindowId(number(unsafe { kCGWindowNumber })? as u32),
                pid: number(unsafe { kCGWindowOwnerPID })?,
                frame: Rect::new(
                    frame.origin.x.round() as i32,
                    frame.origin.y.round() as i32,
                    frame.size.width.round() as i32,
                    frame.size.height.round() as i32,
                ),
                opacity: value(unsafe { kCGWindowAlpha })?.as_f64()?,
            })
        })
        .collect()
}

/// Ventana que ya se ha manejado.
struct Known {
    window: WindowId,
    handle: Handle,
    /// Menor ancho y menor alto que admite, por lo visto hasta ahora. macOS no los dice.
    minimum: (i32, i32),
    /// Cuándo la cambió este programa por última vez.
    touched: Option<Instant>,
}

pub struct MacDesktop {
    clock: Instant,
    /// La que tenía el foco al pulsar.
    active: Option<WindowId>,
    monitors: Vec<Monitor>,
    known: Vec<Known>,
    calmed: Vec<Calmed>,
    frames: Frames,
}

impl MacDesktop {
    pub fn new() -> Self {
        Self {
            clock: Instant::now(),
            active: None,
            monitors: monitors(),
            known: Vec::new(),
            calmed: Vec::new(),
            frames: Frames::default(),
        }
    }

    /// Pone al día las pantallas y la forma de llegar a la ventana activa.
    pub(super) fn enter(&mut self, scene: Scene) {
        self.active = scene.window;
        self.monitors = scene.monitors;
        let (Some(window), Some(handle)) = (scene.window, scene.handle) else {
            return;
        };
        match self.known.iter_mut().find(|known| known.window == window) {
            Some(known) => known.handle = handle,
            None => self.remember(window, handle),
        }
    }

    /// Espera a que la pantalla muestre los últimos cambios. Marca el ritmo de las
    /// animaciones, sea cual sea la frecuencia del monitor.
    pub(super) fn wait_for_next_frame(&mut self) {
        self.frames.wait();
    }

    /// Ya no queda nada por mover.
    pub(super) fn rest(&mut self) {
        self.frames.stop();
        self.calmed.clear();
    }

    /// Cuándo cambió este programa la ventana por última vez.
    pub(super) fn touched(&self, window: WindowId) -> Option<Instant> {
        let known = self.known.iter().find(|known| known.window == window)?;
        known.touched
    }

    fn remember(&mut self, window: WindowId, handle: Handle) {
        if self.known.len() == MAX_KNOWN {
            self.known.remove(0);
        }
        self.known.push(Known {
            window,
            handle,
            minimum: (0, 0),
            touched: None,
        });
    }

    fn known(&mut self, window: WindowId) -> Result<&mut Known, Failure> {
        let index = match self.known.iter().position(|known| known.window == window) {
            Some(index) => index,
            None => {
                self.remember(window, find(window)?);
                self.known.len() - 1
            }
        };
        Ok(&mut self.known[index])
    }

    /// Dónde está la ventana activa, o `None` si no se puede gestionar.
    fn active_frame(&mut self, window: WindowId) -> Option<Rect> {
        let facts = self.known(window).and_then(|known| known.handle.facts());
        match facts {
            Ok(facts) => facts.manageable.then_some(facts.frame),
            Err(Failure::Failed) if has_permission() => None,
            // Sin respuesta o sin permiso, lo que sabe el propio sistema. Al ir a moverla
            // se verá qué hacer.
            Err(_) => {
                let mut listed = listed_windows().into_iter();
                Some(listed.find(|w| w.window == window)?.frame)
            }
        }
    }

    /// Ventanas a la vista y, entre ellas, el puesto de una que no es la activa. No se le
    /// pregunta a su aplicación, porque podría hacer esperar a la flecha.
    fn in_sight(&self, window: WindowId) -> Option<(Vec<Listed>, usize)> {
        let mut listed = listed_windows();
        // Las transparentes no cuentan, ni las que se acaban de cerrar, que tardan un
        // instante en desvanecerse.
        listed.retain(|w| w.opacity >= OPAQUE);
        let position = listed.iter().position(|w| w.window == window).or_else(|| {
            // Cada pestaña es una ventana distinta. Si se cambió de una a otra, cuenta la
            // que se ve, salvo que sea la que se va a mover.
            let hidden = listed_window(window)?;
            listed.iter().position(|w| {
                w.pid == hidden.pid
                    && w.frame.is_near(&hidden.frame, TAB_BAR)
                    && Some(w.window) != self.active
            })
        })?;
        Some((listed, position))
    }

    /// Ventana corriente de un programa, como las que se pueden mover. Las capas con las que
    /// algunas utilidades cubren la pantalla no lo son, y dejan ver lo que hay debajo.
    fn is_app_window(&self, listed: &Listed) -> bool {
        if self.known.iter().any(|known| known.window == listed.window) {
            return true;
        }
        match reach(listed).and_then(|handle| handle.facts()) {
            Ok(facts) => facts.manageable,
            Err(failure) => failure != Failure::Failed,
        }
    }

    fn place(&mut self, window: WindowId, mut zone: Zone) -> Result<Rect, Failure> {
        let start = Instant::now();
        let handle = self.known(window)?.handle.clone();
        // La primera consulta dice si la aplicación responde. A partir de ahí se la espera.
        let mut current = handle.frame()?;
        if !handle.is_resizable()? {
            zone.target = zone.fit(current.width, current.height);
        }
        self.calm(&handle);
        let room = Room::new(zone.area, &self.monitors);
        let known = self.known(window)?;
        let _patience = Patience::extend(&handle);
        let mut ignored = false;
        let frame = settle_into(&zone, known.minimum, |rect| {
            if start.elapsed() > STUCK {
                return Err(Failure::Busy);
            }
            let before = current;
            handle.set_frame(&before, &rect, &room, ignored)?;
            current = handle.frame()?;
            ignored = current.size() == before.size() && current.size() != rect.size();
            Ok(current)
        });
        known.touched = Some(Instant::now());
        let frame = frame?;
        known.minimum = (
            smallest(known.minimum.0, zone.target.width, frame.width),
            smallest(known.minimum.1, zone.target.height, frame.height),
        );
        Ok(frame)
    }

    /// Impide, hasta que termine el movimiento, que la aplicación lo anime por su cuenta.
    fn calm(&mut self, handle: &Handle) {
        let Handle::Foreign(element) = handle else {
            return;
        };
        let Some(pid) = element.pid() else { return };
        if self.calmed.iter().all(|calmed| calmed.pid != pid) {
            self.calmed.push(Calmed::new(pid));
        }
    }
}

impl Default for MacDesktop {
    fn default() -> Self {
        Self::new()
    }
}

impl Desktop for MacDesktop {
    type Window = WindowId;

    fn now(&self) -> Duration {
        self.clock.elapsed()
    }

    fn inspect(&mut self, window: WindowId) -> Option<WindowState> {
        let is_other = self.active.is_some_and(|active| active != window);
        let frame = if is_other {
            let (listed, position) = self.in_sight(window)?;
            listed[position].frame
        } else {
            self.active_frame(window)?
        };
        let monitor = monitor_for(&frame, &self.monitors)?;
        if is_full_screen(&frame, &monitor) {
            return None;
        }
        if !is_other {
            self.frames.display = monitor.id as u32;
        }
        Some(WindowState {
            frame,
            monitor,
            // Lo más parecido en macOS es la pantalla completa, que la llevaría a otro
            // escritorio. Se llena el área útil y el tamaño anterior lo recuerda el motor.
            maximized: false,
            can_maximize: false,
        })
    }

    fn above(&mut self, window: WindowId) -> Vec<(WindowId, Rect)> {
        let Some((mut listed, position)) = self.in_sight(window) else {
            return Vec::new();
        };
        let frame = listed[position].frame;
        listed.truncate(position);
        // Lo último es preguntar a las aplicaciones, y solo por las que importan.
        listed.retain(|w| w.frame.overlap(&frame) > 0 && self.is_app_window(w));
        listed.into_iter().map(|w| (w.window, w.frame)).collect()
    }

    fn apply(&mut self, window: WindowId, request: Request) -> Result<Option<Rect>, Refusal> {
        // También con las propias, que se podrían mover sin permiso. Si no, parecería que el
        // programa funciona.
        if !has_permission() {
            return Err(Refusal::AccessDenied);
        }
        let Request::Place(zone) = request else {
            return Err(Refusal::Failed);
        };
        match self.place(window, zone) {
            Ok(frame) => Ok(Some(frame)),
            Err(Failure::Busy) => Ok(None),
            Err(Failure::Denied) => Err(Refusal::AccessDenied),
            Err(Failure::Failed) => Err(Refusal::Failed),
        }
    }
}

/// Un vídeo, una presentación o un juego que cubre el monitor entero sin usar la pantalla
/// completa de macOS.
fn is_full_screen(frame: &Rect, monitor: &Monitor) -> bool {
    let covers = frame.overlap(&monitor.bounds) == monitor.bounds.surface();
    // Sin barra de menús ni Dock a la vista, una ventana maximizada también lo cubre todo.
    covers && monitor.area != monitor.bounds
}

/// Lo que se sabe del tamaño mínimo de una ventana después de pedirle uno.
fn smallest(known: i32, wanted: i32, got: i32) -> i32 {
    if got > wanted + CELL {
        got
    } else if got < known {
        0
    } else {
        known
    }
}

fn find(window: WindowId) -> Result<Handle, Failure> {
    let listed = listed_windows().into_iter().find(|w| w.window == window);
    reach(&listed.ok_or(Failure::Failed)?)
}

/// Busca una ventana entre las de su aplicación.
fn reach(listed: &Listed) -> Result<Handle, Failure> {
    if listed.pid == own_pid() {
        return Ok(Handle::Own(listed.window));
    }
    let windows = Element::application(listed.pid).windows()?;
    let element = windows
        .into_iter()
        .find(|element| WindowId::of(element) == Some(listed.window));
    element.map(Handle::Foreign).ok_or(Failure::Failed)
}

impl Handle {
    fn facts(&self) -> Result<Facts, Failure> {
        match self {
            Handle::Foreign(element) => element.facts(),
            Handle::Own(id) => own_window(*id, |window, height| Facts {
                frame: flip(window.frame(), height),
                manageable: !window.isMiniaturized()
                    && !window.styleMask().contains(NSWindowStyleMask::FullScreen),
            }),
        }
    }

    fn frame(&self) -> Result<Rect, Failure> {
        match self {
            Handle::Foreign(element) => element.frame(),
            Handle::Own(id) => own_window(*id, |window, height| flip(window.frame(), height)),
        }
    }

    fn is_resizable(&self) -> Result<bool, Failure> {
        match self {
            Handle::Foreign(element) => element.is_resizable(),
            Handle::Own(id) => own_window(*id, |window, _| {
                window.styleMask().contains(NSWindowStyleMask::Resizable)
            }),
        }
    }

    /// Lleva la ventana de un rectángulo a otro, con los mensajes justos.
    fn set_frame(&self, from: &Rect, to: &Rect, room: &Room, insist: bool) -> Result<(), Failure> {
        match self {
            Handle::Foreign(element) => {
                let mut now = *from;
                for next in path(from, to, room, insist) {
                    if now.size() != next.size() {
                        element.resize(next.width, next.height)?;
                    }
                    if (now.x, now.y) != (next.x, next.y) {
                        element.move_to(next.x, next.y)?;
                    }
                    now = next;
                }
                Ok(())
            }
            Handle::Own(id) => {
                let to = *to;
                own_window(*id, move |window, height| {
                    let smallest = window.minSize();
                    let size = CGSize::new(
                        f64::from(to.width).max(smallest.width),
                        f64::from(to.height).max(smallest.height),
                    );
                    let bottom = height - f64::from(to.y) - size.height;
                    let frame = NSRect::new(CGPoint::new(to.x.into(), bottom), size);
                    window.setFrame_display(frame, true);
                })
            }
        }
    }
}

/// Sitio que hay alrededor de una ventana.
struct Room {
    /// Área útil de su monitor.
    area: Rect,
    /// A la derecha no hay nada, ni el Dock ni otra pantalla: lo que asome no se ve.
    open: bool,
}

impl Room {
    fn new(area: Rect, monitors: &[Monitor]) -> Self {
        let right = area.right();
        let beyond = Rect { x: right, ..area };
        let ends_there = |m: &Monitor| m.area == area && m.bounds.right() == right;
        Self {
            area,
            open: monitors.iter().any(ends_there)
                && monitors.iter().all(|m| m.bounds.overlap(&beyond) == 0),
        }
    }
}

/// Rectángulos por los que pasa una ventana al ir de uno a otro. El tamaño y la posición se
/// cambian con mensajes distintos, y entre los dos se la ve a medias. Moverla es inmediato
/// y cambiarla de tamaño puede costar un par de fotogramas, así que se mueve al final.
///
/// Sin embargo, macOS no deja que una ventana crezca más allá del área útil, salvo por la
/// derecha si ya asoma por ahí. Y cerca de un borde no hace caso de los cambios de tamaño
/// pequeños: con `insist` se pasa antes por uno menor.
fn path(from: &Rect, to: &Rect, room: &Room, insist: bool) -> Vec<Rect> {
    let Room { area, open } = room;
    let moved = |rect: &Rect, x, y| Rect { x, y, ..*rect };
    let sized = |width, height| Rect {
        width,
        height,
        ..*from
    };
    let resized = sized(to.width, to.height);
    let fits_below = resized.bottom() <= area.bottom();
    // Apoyada en el borde derecho, y ahí va a seguir.
    let leans = *open && from.right() >= area.right() && to.right() >= area.right();

    if insist {
        let small = sized(
            from.width.min(to.width) - CELL,
            from.height.min(to.height) - CELL,
        );
        vec![small, moved(&small, to.x, to.y), *to]
    } else if leans && to.width < from.width && to.y + from.height <= area.bottom() {
        // Al revés, para que no se separe del borde ni un momento.
        vec![moved(from, to.x, to.y), *to]
    } else if fits_below && resized.right() <= area.right() {
        vec![resized, *to]
    } else if fits_below && leans {
        let out = from.x + 1;
        vec![moved(from, out, from.y), moved(&resized, out, from.y), *to]
    } else {
        let small = sized(from.width.min(to.width), from.height.min(to.height));
        vec![small, moved(&small, to.x, to.y), *to]
    }
}

/// Hace algo con una ventana de este programa. Le pasa también la altura de la pantalla
/// principal, para convertir coordenadas.
fn own_window<T: Send>(
    id: WindowId,
    action: impl FnOnce(&NSWindow, f64) -> T + Send,
) -> Result<T, Failure> {
    run_on_main(|mtm| {
        let application = NSApplication::sharedApplication(mtm);
        let window = application.windowWithWindowNumber(id.0 as isize)?;
        Some(action(&window, primary_height(mtm)))
    })
    .ok_or(Failure::Failed)
}

/// Mientras dura un cambio se espera más a la aplicación, porque puede tardar en
/// redibujarse. Después vuelve a contar como ocupada si no contesta enseguida.
struct Patience<'a>(&'a Handle);

impl<'a> Patience<'a> {
    fn extend(handle: &'a Handle) -> Self {
        let patience = Self(handle);
        patience.set(STUCK);
        patience
    }

    fn set(&self, patience: Duration) {
        if let Handle::Foreign(element) = self.0 {
            element.set_patience(patience);
        }
    }
}

impl Drop for Patience<'_> {
    fn drop(&mut self) {
        self.set(PATIENCE);
    }
}

/// Aplicación a la que se le quitó el modo con el que anima sus propios cambios, si lo
/// tenía. Lo recupera al terminar.
struct Calmed {
    pid: i32,
    was_enhanced: bool,
}

impl Calmed {
    fn new(pid: i32) -> Self {
        let application = Element::application(pid);
        let was_enhanced = application.is_enhanced().unwrap_or(false);
        if was_enhanced {
            application.set_enhanced(false);
        }
        Self { pid, was_enhanced }
    }
}

impl Drop for Calmed {
    fn drop(&mut self) {
        if self.was_enhanced {
            Element::application(self.pid).set_enhanced(true);
        }
    }
}

/// Refrescos de la pantalla contados hasta ahora. Solo avanza mientras algo se mueve.
static TICKS: Mutex<u64> = Mutex::new(0);
static TICKED: Condvar = Condvar::new();

/// El refresco de la pantalla en la que se mueve la ventana.
#[derive(Default)]
struct Frames {
    display: u32,
    /// En marcha, con la pantalla a la que sigue.
    running: Option<(u32, CFRetained<CVDisplayLink>)>,
}

impl Frames {
    fn wait(&mut self) {
        /// Más de lo que tarda cualquier pantalla. Si está apagada, no avisa.
        const LONGEST: Duration = Duration::from_millis(40);
        if self
            .running
            .as_ref()
            .is_none_or(|(display, _)| *display != self.display)
        {
            self.stop();
            self.running = start_ticking(self.display).map(|link| (self.display, link));
        }
        let ticks = TICKS.lock().unwrap_or_else(PoisonError::into_inner);
        let seen = *ticks;
        drop(TICKED.wait_timeout_while(ticks, LONGEST, |ticks| *ticks == seen));
    }

    #[expect(
        deprecated,
        reason = "la alternativa pide macOS 14 y una ventana propia"
    )]
    fn stop(&mut self) {
        if let Some((_, link)) = self.running.take() {
            link.stop();
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        self.stop();
    }
}

#[expect(
    deprecated,
    reason = "la alternativa pide macOS 14 y una ventana propia"
)]
fn start_ticking(display: u32) -> Option<CFRetained<CVDisplayLink>> {
    unsafe extern "C-unwind" fn tick(
        _: NonNull<CVDisplayLink>,
        _: NonNull<CVTimeStamp>,
        _: NonNull<CVTimeStamp>,
        _: CVOptionFlags,
        _: NonNull<CVOptionFlags>,
        _: *mut c_void,
    ) -> CVReturn {
        *TICKS.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        TICKED.notify_all();
        kCVReturnSuccess
    }

    let mut link: *mut CVDisplayLink = null_mut();
    unsafe { CVDisplayLink::create_with_cg_display(display, NonNull::from(&mut link)) };
    let link = unsafe { CFRetained::from_raw(NonNull::new(link)?) };
    unsafe { link.set_output_callback(Some(tick), null_mut()) };
    (link.start() == kCVReturnSuccess).then_some(link)
}

#[cfg(test)]
mod tests {
    use gestor_core::{Column, Placement, Row};

    use super::*;

    const AREA: Rect = Rect::new(0, 30, 3440, 1351);
    const COLUMNS: [Column; 12] = [
        Column::LeftQuarter,
        Column::MidLeftQuarter,
        Column::MidRightQuarter,
        Column::RightQuarter,
        Column::LeftThird,
        Column::CenterThird,
        Column::RightThird,
        Column::LeftHalf,
        Column::RightHalf,
        Column::LeftTwoThirds,
        Column::RightTwoThirds,
        Column::Full,
    ];

    fn row(row: Row) -> impl Iterator<Item = Rect> {
        COLUMNS
            .into_iter()
            .map(move |column| Placement { column, row }.rect(AREA))
    }

    fn places() -> Vec<Rect> {
        let loose = Rect::new(300, 150, 800, 600);
        [Row::Full, Row::Top, Row::Bottom]
            .into_iter()
            .flat_map(row)
            .chain([loose])
            .collect()
    }

    /// Lo que macOS admite: cada mensaje cambia una cosa, y nada crece fuera del área útil si
    /// no asomaba ya.
    #[test]
    fn todos_los_recorridos_llegan_sin_que_macos_los_recorte() {
        for open in [true, false] {
            let room = Room { area: AREA, open };
            for (from, to) in places()
                .iter()
                .flat_map(|from| places().into_iter().map(move |to| (*from, to)))
            {
                let mut now = from;
                for next in path(&from, &to, &room, false) {
                    let resized = now.size() != next.size();
                    assert!(!resized || (now.x, now.y) == (next.x, next.y));
                    assert!(next.bottom() <= AREA.bottom());
                    assert!(next.right() <= AREA.right() || open);
                    if next.width > now.width {
                        assert!(next.right() <= AREA.right() || now.right() > AREA.right());
                    }
                    now = next;
                }
                assert_eq!(now, to);
            }
        }
    }

    #[test]
    fn el_borde_en_el_que_se_apoya_no_retrocede() {
        let room = Room {
            area: AREA,
            open: true,
        };
        for height in [Row::Full, Row::Top, Row::Bottom] {
            let right = |rect: &Rect| rect.right() == AREA.right();
            for from in row(height).filter(right) {
                for to in row(height).filter(right) {
                    let path = path(&from, &to, &room, false);
                    assert!(path.iter().all(|rect| rect.right() >= AREA.right()));
                }
            }
        }
    }

    #[test]
    fn solo_asoma_donde_no_hay_nada() {
        let monitor = |id, bounds, area| Monitor { id, bounds, area };
        let screen = Rect::new(0, 0, 3440, 1440);
        let main = monitor(1, screen, AREA);
        let open = |monitors: &[Monitor]| Room::new(AREA, monitors).open;
        assert!(open(&[main]));
        let at = |x, y| monitor(2, Rect::new(x, y, 1135, 789), Rect::new(x, y, 1135, 789));
        assert!(open(&[main, at(1152, 1440)]));
        assert!(!open(&[main, at(3440, 300)]));
        // Con el Dock a la derecha se vería por debajo de él.
        let with_dock = Rect::new(0, 30, 3360, 1351);
        assert!(!Room::new(with_dock, &[monitor(1, screen, with_dock)]).open);
    }
}
