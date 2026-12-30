//! Memoria de la secuencia y orden de procesamiento (secciones 2, 4, 5 y 6).

use std::mem;
use std::time::Duration;

use crate::geometry::{Align, Anchor, Monitor, Rect, Zone};
use crate::glide::Glide;
use crate::placement::{Action, Arrow, Grid, GridMode, Placement};

/// Cuánto puede alejarse un borde sin que se considere que alguien movió la
/// ventana. Cubre las terminales que, un instante después de cambiar de tamaño, se
/// ajustan a filas y columnas enteras. Los arrastres con el ratón no dependen de
/// este margen: el sistema los avisa con [`Engine::window_moved_by_user`].
const DRIFT: i32 = 64;

/// Ventanas de las que se recuerda algo: su tamaño antes de llenar la pantalla, que
/// ocupan la mitad, o que les cuesta redibujarse.
const MAX_REMEMBERED: usize = 32;

/// Una ventana está a la vista si se ve al menos una de cada tantas partes de ella. Una
/// rendija entre otras dos no cuenta.
const IN_SIGHT: i64 = 10;

/// Veces seguidas que se vuelve a pedir un cambio a una aplicación ocupada antes de
/// darlo por perdido.
const MAX_ATTEMPTS: u32 = 300;

/// Lo más que puede tardar una ventana en cambiar de tamaño para que hacerlo en cada
/// fotograma se vea fluido. Los retrasos se suman a lo largo del recorrido, y juntos
/// tampoco pueden pasar de aquí: un tropiezo se perdona, ir a tirones no.
const SMOOTH: Duration = Duration::from_millis(20);

/// Cambios rápidos que hacen falta para dejar de tratar como pesada a una ventana. Así
/// un mal momento del equipo no la marca para siempre.
const PROBATION: u32 = 4;

/// Una pulsación ya identificada.
#[derive(Clone, Copy, Debug)]
pub struct Press<W> {
    pub action: Action,
    /// Instante en que se pulsó, según un reloj monotónico. No es el instante en
    /// que se procesa: lo que tarde el sistema en mover una ventana no debe cambiar
    /// el significado del gesto.
    pub at: Duration,
    /// Ventana activa en ese instante.
    pub window: Option<W>,
}

/// Lo que se sabe de una ventana justo antes de actuar sobre ella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowState {
    /// Rectángulo visible, sin márgenes invisibles.
    pub frame: Rect,
    /// El que contiene la mayor parte de la ventana.
    pub monitor: Monitor,
    /// Maximizada con el estado nativo del sistema.
    pub maximized: bool,
    /// El sistema puede maximizarla de forma nativa y recordar su tamaño anterior.
    pub can_maximize: bool,
}

/// Motivo por el que el sistema no dejó actuar sobre una ventana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Pertenece a un programa con más privilegios, o falta un permiso.
    AccessDenied,
    /// Se cerró o rechazó el cambio.
    Failed,
}

/// Cambio que se pide al sistema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Llevar la ventana a una zona. Si está maximizada, deja de estarlo.
    Place(Zone),
    /// Maximizar con el estado nativo del sistema.
    Maximize,
    /// Deshacer la maximización nativa.
    Restore,
}

/// Lo que cada sistema operativo sabe hacer con las ventanas.
pub trait Desktop {
    type Window: Copy + Eq;

    /// Reloj monotónico, para las animaciones.
    fn now(&self) -> Duration;

    /// Estado de la ventana, o `None` si no se puede gestionar (escritorio, barra
    /// de tareas, pantalla completa, minimizada, en otro escritorio virtual…).
    fn inspect(&mut self, window: Self::Window) -> Option<WindowState>;

    /// Ventanas de programas que están por encima de esta, con su rectángulo visible.
    /// Solo las que de verdad la tapan: ni minimizadas, ni ocultas, ni capas que dejan
    /// pasar el ratón.
    fn above(&mut self, window: Self::Window) -> Vec<(Self::Window, Rect)>;

    /// Aplica un cambio, sin alterar el foco, y devuelve el rectángulo visible que
    /// queda. Que la ventana imponga su tamaño no es un error.
    ///
    /// Devuelve `None` si la aplicación está ocupada. En ese caso no debe dejar nada
    /// encolado en el sistema: el [`Engine`] recuerda el último cambio y vuelve a
    /// pedirlo. Así uno antiguo nunca se aplica encima de otro posterior.
    fn apply(&mut self, window: Self::Window, request: Request) -> Result<Option<Rect>, Refusal>;
}

/// Qué pasó con una pulsación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// No había una ventana que se pudiera gestionar.
    Ignored,
    Placed {
        placement: Placement,
        /// Dónde quedó, o `None` si va de camino o su aplicación está ocupada.
        frame: Option<Rect>,
        /// `false` si esta flecha empezó una secuencia nueva.
        continued: bool,
    },
    Maximized,
    Restored,
    Refused(Refusal),
}

/// Lo que queda por hacer entre dos pulsaciones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    None,
    /// Hay una ventana en movimiento: conviene seguir en el próximo fotograma.
    Moving,
    /// Solo queda esperar a una aplicación ocupada.
    Waiting,
}

struct Sequence<W> {
    window: W,
    /// Se elige al empezar y vale hasta el final.
    grid: Grid,
    last_press: Duration,
}

/// Último lugar al que las flechas llevaron una ventana.
struct Spot<W> {
    window: W,
    monitor: Monitor,
    placement: Placement,
    /// Dónde se pidió que fuera y dónde quedó, si ya se sabe.
    target: Rect,
    frame: Option<Rect>,
}

impl<W> Spot<W> {
    /// `true` si la ventana sigue donde se la dejó.
    fn holds(&self, state: &WindowState) -> bool {
        self.monitor == state.monitor
            && match &self.frame {
                Some(frame) => {
                    state.frame.is_near(frame, DRIFT) || state.frame.is_near(&self.target, DRIFT)
                }
                // De camino, o con la aplicación ocupada, puede estar en cualquier punto
                // entre el inicio y el último destino. Cuenta el último destino pedido.
                None => true,
            }
    }
}

/// Ventana que llena el área útil sin estar maximizada para el sistema.
struct Filled<W> {
    window: W,
    before: Zone,
    frame: Rect,
}

/// Ventana a la que le cuesta cambiar de tamaño.
struct Heavy<W> {
    window: W,
    /// Cambios rápidos que le faltan para volver a tratarla como a las demás.
    remaining: u32,
}

/// Cambio que aún no ha terminado. Hay uno por ventana como mucho: el último.
struct Pending<W> {
    window: W,
    /// Lugar que debe ocupar antes de maximizarse, para que al deshacerlo vuelva a él.
    first: Option<Zone>,
    request: Request,
    glide: Option<Glide>,
    /// Lo que se ha retrasado por el camino.
    lag: Duration,
    /// Veces seguidas que la aplicación no respondió.
    ignored: u32,
}

impl<W> Pending<W> {
    fn is_moving(&self) -> bool {
        self.glide.is_some() && self.ignored == 0
    }
}

/// Interpreta las pulsaciones. Mantiene una única secuencia activa.
pub struct Engine<W> {
    timeout: Duration,
    animated: bool,
    mode: GridMode,
    sequence: Option<Sequence<W>>,
    spots: Vec<Spot<W>>,
    filled: Vec<Filled<W>>,
    pending: Vec<Pending<W>>,
    heavy: Vec<Heavy<W>>,
}

impl<W: Copy + Eq> Engine<W> {
    pub fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            animated: false,
            mode: GridMode::default(),
            sequence: None,
            spots: Vec::new(),
            filled: Vec::new(),
            pending: Vec::new(),
            heavy: Vec::new(),
        }
    }

    /// Cambia el tiempo entre pulsaciones y cierra la secuencia pendiente.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
        self.reset();
    }

    /// Cambia las cuadrículas que se usan y cierra la secuencia pendiente.
    pub fn set_grid_mode(&mut self, mode: GridMode) {
        self.mode = mode;
        self.reset();
    }

    /// Lleva las ventanas a su sitio poco a poco en lugar de golpe. No cambia dónde
    /// acaban, y la siguiente tecla no tiene que esperar a que lleguen.
    pub fn set_animated(&mut self, animated: bool) {
        self.animated = animated;
    }

    /// Olvida la secuencia. La ventana se queda donde está, o termina de llegar.
    pub fn reset(&mut self) {
        self.sequence = None;
    }

    /// Otra ventana pasó a primer plano. Volver a la anterior no recupera su
    /// secuencia, aunque no se haya pulsado nada en medio.
    pub fn window_activated(&mut self, window: W) {
        self.sequence.take_if(|sequence| sequence.window != window);
    }

    /// El usuario movió o redimensionó la ventana a mano.
    pub fn window_moved_by_user(&mut self, window: W) {
        self.sequence.take_if(|sequence| sequence.window == window);
        self.take_pending(window);
    }

    /// Mientras no sea [`Work::None`], hay que llamar a [`Engine::advance`] cada poco.
    pub fn work(&self) -> Work {
        if self.pending.iter().any(Pending::is_moving) {
            Work::Moving
        } else if self.pending.is_empty() {
            Work::None
        } else {
            Work::Waiting
        }
    }

    /// Da el siguiente paso de las ventanas que van de camino y vuelve a intentarlo con
    /// las aplicaciones que estaban ocupadas.
    pub fn advance<D>(&mut self, desktop: &mut D)
    where
        D: Desktop<Window = W>,
    {
        // Preguntar a una aplicación ocupada lleva un rato, y entrecortaría a la que se
        // está moviendo.
        let moving = self.work() == Work::Moving;
        for pending in mem::take(&mut self.pending) {
            if moving && !pending.is_moving() {
                self.pending.push(pending);
                continue;
            }
            let window = pending.window;
            if self.perform(desktop, pending).is_err() {
                self.sequence.take_if(|sequence| sequence.window == window);
                self.stopped(window);
            }
        }
    }

    pub fn press<D>(&mut self, desktop: &mut D, press: Press<W>) -> Outcome
    where
        D: Desktop<Window = W>,
    {
        // Se retira la secuencia de entrada: solo sobrevive si esta pulsación la
        // continúa y el sistema acepta el cambio.
        let sequence = self.sequence.take();

        let Some(window) = press.window else {
            return Outcome::Ignored;
        };
        let Some(state) = desktop.inspect(window) else {
            return Outcome::Ignored;
        };
        match press.action.arrow() {
            Some(arrow) => self.place(desktop, sequence, window, &state, arrow, press.at),
            None => self.toggle_maximize(desktop, window, &state),
        }
    }

    fn place<D>(
        &mut self,
        desktop: &mut D,
        previous: Option<Sequence<W>>,
        window: W,
        state: &WindowState,
        arrow: Arrow,
        at: Duration,
    ) -> Outcome
    where
        D: Desktop<Window = W>,
    {
        let in_time = |sequence: &Sequence<W>| {
            sequence.window == window && at.saturating_sub(sequence.last_press) < self.timeout
        };
        // Lo que esta flecha continúa: la secuencia, desde donde quedó la ventana.
        let previous = previous
            .filter(in_time)
            .zip(self.spot(window).filter(|spot| spot.holds(state)));
        let continued = previous.is_some();
        let (grid, placement) = match previous {
            Some((sequence, spot)) => {
                let grid = sequence.grid;
                (grid, spot.placement.next(arrow, grid))
            }
            None => {
                let grid = self.grid_for(desktop, window, &state.monitor);
                (grid, Placement::start(arrow, grid))
            }
        };
        let zone = placement.zone(state.monitor.area);
        match self.request(desktop, window, state, None, Request::Place(zone)) {
            Ok(frame) => {
                self.sequence = Some(Sequence {
                    window,
                    grid,
                    last_press: at,
                });
                self.record(Spot {
                    window,
                    monitor: state.monitor,
                    placement,
                    target: zone.target,
                    frame,
                });
                Outcome::Placed {
                    placement,
                    frame,
                    continued,
                }
            }
            Err(refusal) => Outcome::Refused(refusal),
        }
    }

    /// Cuadrícula con la que empieza una secuencia sobre `window`.
    fn grid_for<D>(&self, desktop: &mut D, window: W, monitor: &Monitor) -> Grid
    where
        D: Desktop<Window = W>,
    {
        if !self.mode.is_ultrawide(&monitor.bounds) {
            return Grid::Quadrants;
        }
        // Junto a una ventana que ocupa la mitad no caben tercios, pero sí dos cuartos.
        let beside_a_half = self
            .spots
            .iter()
            .filter(|spot| spot.window != window && spot.monitor == *monitor)
            .filter(|spot| spot.placement.column.is_half())
            .any(|spot| is_in_sight(desktop, spot, window));
        if beside_a_half {
            Grid::Octants
        } else {
            Grid::Sextants
        }
    }

    fn spot(&self, window: W) -> Option<&Spot<W>> {
        self.spots.iter().find(|spot| spot.window == window)
    }

    /// Recuerda dónde queda la ventana. De las demás solo interesan las que ocupan la
    /// mitad, porque deciden la cuadrícula de las siguientes.
    fn record(&mut self, spot: Spot<W>) {
        self.spots
            .retain(|old| old.window != spot.window && old.placement.column.is_half());
        remember(&mut self.spots, spot);
    }

    /// La ventana ya no va de camino a su sitio: desde ahora cuenta dónde esté.
    fn stopped(&mut self, window: W) {
        let mut spots = self.spots.iter_mut();
        if let Some(spot) = spots.find(|spot| spot.window == window) {
            spot.frame.get_or_insert(spot.target);
        }
    }

    fn toggle_maximize<D>(&mut self, desktop: &mut D, window: W, state: &WindowState) -> Outcome
    where
        D: Desktop<Window = W>,
    {
        // Si el cambio anterior no ha terminado, cuenta a dónde va la ventana y no por
        // dónde pasa.
        let (maximized, heading) = match self.take_pending(window) {
            None => (state.maximized, None),
            Some(pending) => match pending.request {
                Request::Place(zone) => (false, Some(zone)),
                Request::Maximize => (true, pending.first),
                Request::Restore => (false, None),
            },
        };
        let area = state.monitor.area;
        let current = heading.unwrap_or_else(|| loose_zone(state.frame, area));

        let (first, request, outcome) = if maximized {
            let request = heading.map_or(Request::Restore, Request::Place);
            (None, request, Outcome::Restored)
        } else if let Some(before) = self.take_filled(window, &current.target) {
            (None, Request::Place(before), Outcome::Restored)
        } else if state.can_maximize {
            (heading, Request::Maximize, Outcome::Maximized)
        } else {
            let zone = loose_zone(area, area);
            (None, Request::Place(zone), Outcome::Maximized)
        };
        let frame = match self.request(desktop, window, state, first, request) {
            Ok(frame) => frame,
            Err(refusal) => return Outcome::Refused(refusal),
        };
        if let (Request::Place(zone), Outcome::Maximized) = (request, outcome) {
            remember(
                &mut self.filled,
                Filled {
                    window,
                    before: current,
                    frame: frame.unwrap_or(zone.target),
                },
            );
        }
        outcome
    }

    /// Lugar anterior de una ventana que sigue llenando el área útil. Si ya no la
    /// llena, lo recordado no sirve y se olvida.
    fn take_filled(&mut self, window: W, frame: &Rect) -> Option<Zone> {
        let index = self.filled.iter().position(|f| f.window == window)?;
        let filled = self.filled.remove(index);
        filled.frame.is_near(frame, DRIFT).then_some(filled.before)
    }

    fn take_pending(&mut self, window: W) -> Option<Pending<W>> {
        let index = self.pending.iter().position(|p| p.window == window)?;
        self.stopped(window);
        Some(self.pending.remove(index))
    }

    /// Pide un cambio, que sustituye al que la ventana tuviera pendiente. Devuelve
    /// dónde quedó, o `None` si todavía no ha terminado.
    fn request<D>(
        &mut self,
        desktop: &mut D,
        window: W,
        state: &WindowState,
        first: Option<Zone>,
        request: Request,
    ) -> Result<Option<Rect>, Refusal>
    where
        D: Desktop<Window = W>,
    {
        self.take_pending(window);
        let glide = match request {
            // La entrada y la salida de maximizada ya las anima el propio sistema.
            Request::Place(zone) if self.animated && !state.maximized => {
                let rigid = self.heavy.iter().any(|heavy| heavy.window == window);
                Glide::new(zone, state.frame, rigid, desktop.now())
            }
            _ => None,
        };
        self.perform(
            desktop,
            Pending {
                window,
                first,
                request,
                glide,
                lag: Duration::ZERO,
                ignored: 0,
            },
        )
    }

    /// Da el siguiente paso de un cambio. Si no es el último, lo guarda para seguir
    /// después y devuelve `None`.
    fn perform<D>(
        &mut self,
        desktop: &mut D,
        mut pending: Pending<W>,
    ) -> Result<Option<Rect>, Refusal>
    where
        D: Desktop<Window = W>,
    {
        let start = desktop.now();
        let step = pending.glide.and_then(|glide| glide.at(start));
        if step.is_none() {
            pending.glide = None;
        }
        let request = match step.or(pending.first) {
            Some(zone) => Request::Place(zone),
            None => pending.request,
        };
        let Some(frame) = desktop.apply(pending.window, request)? else {
            pending.ignored += 1;
            if pending.ignored < MAX_ATTEMPTS {
                self.pending.push(pending);
            } else {
                self.stopped(pending.window);
            }
            return Ok(None);
        };
        pending.ignored = 0;

        let cost = desktop.now().saturating_sub(start);
        if step.is_some() {
            pending.lag += cost.saturating_sub(SMOOTH);
            if pending.lag > SMOOTH {
                // Mejor llegar ya. La próxima vez no cambiará de tamaño por el camino.
                pending.glide = None;
                self.mark_heavy(pending.window);
            }
            self.pending.push(pending);
            return Ok(None);
        }
        if pending.first.take().is_some() {
            return self.perform(desktop, pending);
        }
        if cost <= SMOOTH {
            self.rehabilitate(pending.window);
        }
        self.settled(pending.window, &request, frame);
        Ok(Some(frame))
    }

    /// La ventana llegó a su destino, o a lo más cerca que admite.
    fn settled(&mut self, window: W, request: &Request, frame: Rect) {
        let Request::Place(zone) = request else {
            return;
        };
        let mut spots = self.spots.iter_mut();
        if let Some(spot) = spots.find(|s| s.window == window && s.target == zone.target) {
            spot.frame = Some(frame);
        }
        let mut filled = self.filled.iter_mut();
        if let Some(filled) = filled.find(|f| f.window == window && f.frame == zone.target) {
            filled.frame = frame;
        }
    }

    /// A esta ventana le cuesta cambiar de tamaño.
    fn mark_heavy(&mut self, window: W) {
        self.heavy.retain(|heavy| heavy.window != window);
        remember(
            &mut self.heavy,
            Heavy {
                window,
                remaining: PROBATION,
            },
        );
    }

    /// Esta ventana acaba de cambiar deprisa.
    fn rehabilitate(&mut self, window: W) {
        self.heavy.retain_mut(|heavy| {
            if heavy.window == window {
                heavy.remaining -= 1;
            }
            heavy.remaining > 0
        });
    }
}

fn remember<T>(list: &mut Vec<T>, item: T) {
    if list.len() == MAX_REMEMBERED {
        list.remove(0);
    }
    list.push(item);
}

/// `true` si la ventana sigue en su sitio y las que tiene encima dejan verla. La que se
/// va a mover no cuenta: en un instante estará en otro lugar.
fn is_in_sight<D: Desktop>(desktop: &mut D, spot: &Spot<D::Window>, moving: D::Window) -> bool {
    let state = desktop.inspect(spot.window);
    let Some(WindowState { frame, .. }) = state.filter(|state| spot.holds(state)) else {
        return false;
    };
    let covers = desktop
        .above(spot.window)
        .into_iter()
        .filter(|(window, _)| *window != moving)
        .map(|(_, cover)| cover);
    frame.surface_beneath(covers) * IN_SIGHT >= frame.surface()
}

/// Zona para un rectángulo que no pertenece a ninguna grilla.
fn loose_zone(target: Rect, area: Rect) -> Zone {
    Zone {
        target,
        anchor: Anchor {
            horizontal: Align::Center,
            vertical: Align::Start,
        },
        area,
    }
}
