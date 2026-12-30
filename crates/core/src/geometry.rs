//! Rectángulos, monitores y ajuste de una ventana a su zona.
//!
//! El origen está arriba a la izquierda. Las unidades son las de cada sistema
//! (píxeles físicos en Windows, puntos en macOS).

use std::cmp::Reverse;

use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_edges(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self::new(left, top, right - left, bottom - top)
    }

    pub const fn right(&self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.height
    }

    pub const fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    /// Superficie.
    pub fn surface(&self) -> i64 {
        i64::from(self.width) * i64::from(self.height)
    }

    /// Superficie común con otro rectángulo.
    pub fn overlap(&self, other: &Rect) -> i64 {
        let width = self.right().min(other.right()) - self.x.max(other.x);
        let height = self.bottom().min(other.bottom()) - self.y.max(other.y);
        i64::from(width.max(0)) * i64::from(height.max(0))
    }

    /// Superficie que queda a la vista con otros rectángulos encima.
    pub fn surface_beneath(&self, covers: impl IntoIterator<Item = Rect>) -> i64 {
        let mut pieces = vec![*self];
        for cover in covers {
            pieces = pieces
                .iter()
                .flat_map(|piece| piece.without(&cover))
                .collect();
        }
        pieces.iter().map(Rect::surface).sum()
    }

    /// Lo que queda al quitar la parte que tapa otro: hasta cuatro rectángulos.
    fn without(&self, other: &Rect) -> impl Iterator<Item = Rect> + use<> {
        let (x, y, right, bottom) = (self.x, self.y, self.right(), self.bottom());
        let left_cut = other.x.clamp(x, right);
        let right_cut = other.right().clamp(x, right);
        let top_cut = other.y.clamp(y, bottom);
        let bottom_cut = other.bottom().clamp(y, bottom);
        [
            // Encima y debajo, a todo el ancho. A los lados, lo que queda entre medias.
            Rect::from_edges(x, y, right, top_cut),
            Rect::from_edges(x, bottom_cut, right, bottom),
            Rect::from_edges(x, top_cut, left_cut, bottom_cut),
            Rect::from_edges(right_cut, top_cut, right, bottom_cut),
        ]
        .into_iter()
        .filter(|piece| piece.width > 0 && piece.height > 0)
    }

    fn contains_center_of(&self, other: &Rect) -> bool {
        let x = other.x + other.width / 2;
        let y = other.y + other.height / 2;
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }

    /// Cuadrado de la distancia entre centros, en medias unidades.
    fn center_distance(&self, other: &Rect) -> i64 {
        let dx = i64::from(2 * self.x + self.width) - i64::from(2 * other.x + other.width);
        let dy = i64::from(2 * self.y + self.height) - i64::from(2 * other.y + other.height);
        dx * dx + dy * dy
    }

    /// `true` si ningún borde se aleja más de `tolerance` del borde equivalente.
    pub fn is_near(&self, other: &Rect, tolerance: i32) -> bool {
        (self.x - other.x).abs() <= tolerance
            && (self.y - other.y).abs() <= tolerance
            && (self.right() - other.right()).abs() <= tolerance
            && (self.bottom() - other.bottom()).abs() <= tolerance
    }
}

/// `value * numerator / denominator` redondeado al entero más cercano, con los
/// empates hacia arriba.
pub(crate) fn fraction(value: i32, numerator: i32, denominator: i32) -> i32 {
    let scaled = 2 * i64::from(value) * i64::from(numerator) + i64::from(denominator);
    scaled.div_euclid(2 * i64::from(denominator)) as i32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub id: u64,
    /// Pantalla completa.
    pub bounds: Rect,
    /// Área útil, sin la barra de tareas, la de menús ni el Dock.
    pub area: Rect,
}

/// Monitor que contiene la mayor parte de la ventana. En caso de empate gana el
/// que contiene su centro y, si está fuera de todos, el más cercano.
pub fn monitor_for(frame: &Rect, monitors: &[Monitor]) -> Option<Monitor> {
    monitors.iter().copied().max_by_key(|monitor| {
        (
            monitor.bounds.overlap(frame),
            monitor.bounds.contains_center_of(frame),
            Reverse(monitor.bounds.center_distance(frame)),
        )
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

/// Borde de la zona en el que se apoya una ventana que no la llena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub horizontal: Align,
    pub vertical: Align,
}

/// Destino de una ventana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    pub target: Rect,
    pub anchor: Anchor,
    /// Área útil del monitor, de la que la ventana no debe salir.
    pub area: Rect,
}

impl Zone {
    /// Posición para una ventana que se quedó con este tamaño. Si es el de la
    /// zona, coincide con el destino.
    pub fn fit(&self, width: i32, height: i32) -> Rect {
        let Self {
            target,
            anchor,
            area,
        } = self;
        if (width, height) == (target.width, target.height) {
            return *target;
        }
        Rect::new(
            align(
                anchor.horizontal,
                (target.x, target.width),
                (area.x, area.width),
                width,
            ),
            align(
                anchor.vertical,
                (target.y, target.height),
                (area.y, area.height),
                height,
            ),
            width,
            height,
        )
    }
}

fn align(align: Align, zone: (i32, i32), area: (i32, i32), length: i32) -> i32 {
    let slack = zone.1 - length;
    let wanted = match align {
        Align::Start => zone.0,
        Align::Center => zone.0 + slack.div_euclid(2),
        Align::End => zone.0 + slack,
    };
    // Si no cabe ni en el área útil, manda el inicio: así la barra de título
    // queda siempre a la vista.
    wanted.min(area.0 + area.1 - length).max(area.0)
}

/// Lleva una ventana a su zona. `set` pide un rectángulo al sistema y devuelve el
/// que la ventana tiene de verdad después. `minimum` es el tamaño mínimo que se le
/// conoce, o cero.
///
/// Se insiste una sola vez con el destino, porque al salir de maximizada o cambiar
/// de escala el primer intento puede quedar corto. Si la ventana sigue sin aceptar
/// el tamaño, se respeta el suyo y solo se corrige la posición.
pub fn settle_into<E>(
    zone: &Zone,
    minimum: (i32, i32),
    mut set: impl FnMut(Rect) -> Result<Rect, E>,
) -> Result<Rect, E> {
    let Rect { width, height, .. } = zone.target;
    // Si se sabe que no va a caber, se pide directamente apoyada en su borde. Así no
    // se la ve asomar fuera de la pantalla y volver.
    let expected = zone.fit(width.max(minimum.0), height.max(minimum.1));
    let mut frame = set(Rect {
        width,
        height,
        ..expected
    })?;
    if frame != expected {
        frame = set(zone.target)?;
    }
    let fitted = zone.fit(frame.width, frame.height);
    if frame != fitted {
        frame = set(fitted)?;
    }
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0, 0, 3440, 1440);

    fn zone(target: Rect, horizontal: Align, vertical: Align) -> Zone {
        Zone {
            target,
            anchor: Anchor {
                horizontal,
                vertical,
            },
            area: AREA,
        }
    }

    #[test]
    fn redondea_al_mas_cercano_con_empates_hacia_arriba() {
        assert_eq!(fraction(3440, 1, 3), 1147); // 1146,67
        assert_eq!(fraction(3440, 2, 3), 2293); // 2293,33
        assert_eq!(fraction(3440, 1, 2), 1720);
        assert_eq!(fraction(1441, 1, 2), 721); // 720,5
        assert_eq!(fraction(1, 1, 2), 1); // 0,5
    }

    #[test]
    fn elige_el_monitor_con_la_mayor_parte_de_la_ventana() {
        let left = Monitor {
            id: 1,
            bounds: Rect::new(-1920, 0, 1920, 1080),
            area: Rect::new(-1920, 0, 1920, 1040),
        };
        let right = Monitor {
            id: 2,
            bounds: AREA,
            area: AREA,
        };
        let pick = |frame: Rect| monitor_for(&frame, &[left, right]).unwrap().id;

        assert_eq!(pick(Rect::new(-600, 100, 1000, 500)), 1);
        assert_eq!(pick(Rect::new(-400, 100, 1000, 500)), 2);
        // Empate exacto: el centro (x = 0) ya pertenece al de la derecha.
        assert_eq!(pick(Rect::new(-500, 100, 1000, 500)), 2);
        // Fuera de todos: el más cercano.
        assert_eq!(pick(Rect::new(-5000, 100, 1000, 500)), 1);
        assert_eq!(pick(Rect::new(9000, 100, 1000, 500)), 2);
        assert_eq!(monitor_for(&AREA, &[]), None);
    }

    #[test]
    fn superficie_que_queda_a_la_vista() {
        let half = Rect::new(0, 0, 1720, 1440);
        let visible = |covers: &[Rect]| half.surface_beneath(covers.iter().copied());
        assert_eq!(visible(&[]), half.surface());
        // Al lado, o tocándola solo por el borde, no tapa nada.
        assert_eq!(visible(&[Rect::new(1720, 0, 860, 1440)]), half.surface());
        assert_eq!(visible(&[Rect::new(-500, -500, 500, 500)]), half.surface());
        // Un hueco en el centro.
        let hole = Rect::new(400, 200, 900, 700);
        assert_eq!(visible(&[hole]), half.surface() - hole.surface());
        // Dos que se pisan entre sí no se descuentan dos veces.
        assert_eq!(visible(&[hole, hole]), visible(&[hole]));
        let corner = Rect::new(1300, 900, 9000, 9000);
        assert_eq!(
            visible(&[hole, corner]),
            half.surface() - hole.surface() - 420 * 540
        );
        // Entera, por una sola o entre varias.
        assert_eq!(visible(&[AREA]), 0);
        let thirds = [Rect::new(0, 0, 1147, 1440), Rect::new(1147, 0, 1146, 1440)];
        assert_eq!(visible(&thirds), 0);
    }

    #[test]
    fn una_ventana_que_no_cabe_se_apoya_en_el_borde_exterior() {
        let left = zone(Rect::new(0, 0, 1147, 1440), Align::Start, Align::Start);
        let center = zone(Rect::new(1147, 0, 1146, 1440), Align::Center, Align::Start);
        let right = zone(Rect::new(2293, 720, 1147, 720), Align::End, Align::End);
        assert_eq!(left.fit(1300, 1440), Rect::new(0, 0, 1300, 1440));
        assert_eq!(center.fit(1300, 1440), Rect::new(1070, 0, 1300, 1440));
        assert_eq!(right.fit(1300, 900), Rect::new(2140, 540, 1300, 900));
    }

    #[test]
    fn una_ventana_nunca_sale_del_area_util() {
        let center = zone(Rect::new(1147, 0, 1146, 1440), Align::Center, Align::Start);
        assert_eq!(center.fit(3400, 1440).x, 20);
        // Más grande que el monitor: se ve al menos su esquina superior izquierda.
        let bottom = zone(Rect::new(1720, 720, 1720, 720), Align::End, Align::End);
        assert_eq!(bottom.fit(4000, 2000), Rect::new(0, 0, 4000, 2000));
    }

    #[test]
    fn si_la_ventana_obedece_se_pide_el_destino_una_sola_vez() {
        let zone = zone(Rect::new(2293, 0, 1147, 1440), Align::End, Align::Start);
        let mut calls = Vec::new();
        let frame = settle_into::<()>(&zone, (0, 0), |rect| {
            calls.push(rect);
            Ok(rect)
        });
        assert_eq!(frame, Ok(zone.target));
        assert_eq!(calls, [zone.target]);
    }

    #[test]
    fn si_la_ventana_impone_su_tamano_se_corrige_solo_la_posicion() {
        let zone = zone(Rect::new(2293, 0, 1147, 1440), Align::End, Align::Start);
        let mut calls = 0;
        let frame = settle_into::<()>(&zone, (0, 0), |rect| {
            calls += 1;
            Ok(Rect::new(rect.x, rect.y, rect.width.max(1300), rect.height))
        });
        assert_eq!(frame, Ok(Rect::new(2140, 0, 1300, 1440)));
        assert_eq!(calls, 3);
    }

    #[test]
    fn con_el_tamano_minimo_conocido_basta_una_peticion() {
        let zone = zone(Rect::new(2293, 0, 1147, 1440), Align::End, Align::Start);
        let mut calls = Vec::new();
        let frame = settle_into::<()>(&zone, (1300, 500), |rect| {
            calls.push(rect);
            Ok(Rect::new(rect.x, rect.y, rect.width.max(1300), rect.height))
        });
        assert_eq!(frame, Ok(Rect::new(2140, 0, 1300, 1440)));
        assert_eq!(calls, [Rect::new(2140, 0, 1147, 1440)]);
    }

    #[test]
    fn un_minimo_equivocado_no_estorba() {
        let zone = zone(Rect::new(2293, 0, 1147, 1440), Align::End, Align::Start);
        let frame = settle_into::<()>(&zone, (1300, 500), Ok);
        assert_eq!(frame, Ok(zone.target));
    }
}
