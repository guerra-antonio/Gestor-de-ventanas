//! Qué posición corresponde a cada flecha (secciones 3 y 6 de la especificación).

use serde::{Deserialize, Serialize};

use crate::geometry::{Align, Anchor, Rect, Zone, fraction};

/// Las cinco acciones con atajo propio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    Maximize,
}

impl Action {
    pub const ALL: [Action; 5] = [
        Action::Left,
        Action::Right,
        Action::Up,
        Action::Down,
        Action::Maximize,
    ];

    pub fn arrow(self) -> Option<Arrow> {
        match self {
            Action::Left => Some(Arrow::Left),
            Action::Right => Some(Arrow::Right),
            Action::Up => Some(Arrow::Up),
            Action::Down => Some(Arrow::Down),
            Action::Maximize => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// Cuadrícula con la que empieza una secuencia: decide el ancho que da la primera
/// flecha horizontal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Grid {
    /// 2 × 2: la mitad, y nunca más ancho.
    Quadrants,
    /// 3 × 2, el sextante: un tercio.
    Sextants,
    /// 4 × 2, el octante: un cuarto.
    Octants,
}

/// Qué cuadrículas se usan en cada monitor. Se elige en Ajustes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GridMode {
    /// Sextante y octante en los ultrawide, y 2 × 2 en los demás.
    #[default]
    Auto,
    /// Sextante y octante en todos.
    Ultrawide,
    /// 2 × 2 en todos.
    Quadrants,
}

impl GridMode {
    /// `true` si en una pantalla de ese tamaño se usan el sextante y el octante.
    pub fn is_ultrawide(self, screen: &Rect) -> bool {
        match self {
            // Un 21:9 o un 32:9 miden de ancho más del doble que de alto. Un 16:9, no.
            GridMode::Auto => screen.width >= 2 * screen.height,
            GridMode::Ultrawide => true,
            GridMode::Quadrants => false,
        }
    }
}

/// Posición y ancho. Los cuartos pertenecen a la cuadrícula de 4 × 2; los tercios y los
/// dos tercios, a la de 3 × 2; las mitades y el ancho completo, a la de 2 × 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Column {
    LeftQuarter,
    MidLeftQuarter,
    MidRightQuarter,
    RightQuarter,
    LeftThird,
    CenterThird,
    RightThird,
    LeftHalf,
    RightHalf,
    LeftTwoThirds,
    RightTwoThirds,
    /// Las dos columnas de 2 × 2. Solo ocurre al empezar con ↑ o ↓.
    Full,
}

impl Column {
    /// `true` si ocupa media pantalla de ancho. A su lado caben justo dos cuartos.
    pub fn is_half(self) -> bool {
        matches!(self, Column::LeftHalf | Column::RightHalf)
    }

    /// Resultado de pulsar ←. Si el ancho puede crecer, lo hace empujando contra el
    /// borde en el que ya está la ventana.
    fn toward_left(self, grows: bool) -> Self {
        use Column::*;
        match self {
            LeftQuarter | LeftThird if grows => LeftHalf,
            LeftHalf if grows => LeftTwoThirds,
            LeftQuarter | MidLeftQuarter => LeftQuarter,
            MidRightQuarter => MidLeftQuarter,
            RightQuarter => MidRightQuarter,
            LeftThird | CenterThird => LeftThird,
            RightThird => CenterThird,
            LeftHalf | RightHalf | Full => LeftHalf,
            LeftTwoThirds | RightTwoThirds => LeftTwoThirds,
        }
    }

    /// → es el reflejo exacto de ←.
    fn toward_right(self, grows: bool) -> Self {
        self.mirrored().toward_left(grows).mirrored()
    }

    fn mirrored(self) -> Self {
        use Column::*;
        match self {
            LeftQuarter => RightQuarter,
            MidLeftQuarter => MidRightQuarter,
            MidRightQuarter => MidLeftQuarter,
            RightQuarter => LeftQuarter,
            LeftThird => RightThird,
            CenterThird => CenterThird,
            RightThird => LeftThird,
            LeftHalf => RightHalf,
            RightHalf => LeftHalf,
            LeftTwoThirds => RightTwoThirds,
            RightTwoThirds => LeftTwoThirds,
            Full => Full,
        }
    }

    fn align(self) -> Align {
        use Column::*;
        match self {
            LeftQuarter | LeftThird | LeftHalf | LeftTwoThirds => Align::Start,
            MidLeftQuarter | MidRightQuarter | CenterThird | Full => Align::Center,
            RightQuarter | RightThird | RightHalf | RightTwoThirds => Align::End,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    /// Altura completa.
    Full,
    Top,
    Bottom,
}

/// Lugar que ocupa la ventana dentro de una secuencia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Placement {
    pub column: Column,
    pub row: Row,
}

impl Placement {
    /// Primera flecha de una secuencia.
    pub fn start(arrow: Arrow, grid: Grid) -> Self {
        let (left, right) = match grid {
            Grid::Quadrants => (Column::LeftHalf, Column::RightHalf),
            Grid::Sextants => (Column::LeftThird, Column::RightThird),
            Grid::Octants => (Column::LeftQuarter, Column::RightQuarter),
        };
        let (column, row) = match arrow {
            Arrow::Left => (left, Row::Full),
            Arrow::Right => (right, Row::Full),
            Arrow::Up => (Column::Full, Row::Top),
            Arrow::Down => (Column::Full, Row::Bottom),
        };
        Self { column, row }
    }

    /// Siguiente flecha dentro del plazo.
    pub fn next(self, arrow: Arrow, grid: Grid) -> Self {
        // El ancho solo crece a altura completa, y nunca en la cuadrícula de 2 × 2.
        let grows = self.row == Row::Full && grid != Grid::Quadrants;
        match arrow {
            Arrow::Left => Self {
                column: self.column.toward_left(grows),
                ..self
            },
            Arrow::Right => Self {
                column: self.column.toward_right(grows),
                ..self
            },
            Arrow::Up => Self {
                row: Row::Top,
                ..self
            },
            Arrow::Down => Self {
                row: Row::Bottom,
                ..self
            },
        }
    }

    /// Rectángulo de destino. Los bordes se calculan una vez y se restan, de modo
    /// que dos zonas vecinas siempre comparten el mismo borde.
    pub fn rect(self, area: Rect) -> Rect {
        use Column::*;
        let edge = |numerator, denominator| area.x + fraction(area.width, numerator, denominator);
        let (left, right) = match self.column {
            LeftQuarter => (area.x, edge(1, 4)),
            MidLeftQuarter => (edge(1, 4), edge(1, 2)),
            MidRightQuarter => (edge(1, 2), edge(3, 4)),
            RightQuarter => (edge(3, 4), area.right()),
            LeftThird => (area.x, edge(1, 3)),
            CenterThird => (edge(1, 3), edge(2, 3)),
            RightThird => (edge(2, 3), area.right()),
            LeftHalf => (area.x, edge(1, 2)),
            RightHalf => (edge(1, 2), area.right()),
            LeftTwoThirds => (area.x, edge(2, 3)),
            RightTwoThirds => (edge(1, 3), area.right()),
            Full => (area.x, area.right()),
        };
        let split = area.y + fraction(area.height, 1, 2);
        let (top, bottom) = match self.row {
            Row::Full => (area.y, area.bottom()),
            Row::Top => (area.y, split),
            Row::Bottom => (split, area.bottom()),
        };
        Rect::from_edges(left, top, right, bottom)
    }

    pub fn zone(self, area: Rect) -> Zone {
        Zone {
            target: self.rect(area),
            anchor: Anchor {
                horizontal: self.column.align(),
                vertical: match self.row {
                    Row::Full | Row::Top => Align::Start,
                    Row::Bottom => Align::End,
                },
            },
            area,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    const ROWS: [Row; 3] = [Row::Full, Row::Top, Row::Bottom];
    const GRIDS: [Grid; 3] = [Grid::Quadrants, Grid::Sextants, Grid::Octants];

    /// Tabla de estados de la sección 6: (columna, el ancho puede crecer, ←, →).
    #[test]
    fn tabla_de_transiciones() {
        use Column::*;
        let table = [
            (LeftQuarter, true, LeftHalf, MidLeftQuarter),
            (LeftQuarter, false, LeftQuarter, MidLeftQuarter),
            (MidLeftQuarter, true, LeftQuarter, MidRightQuarter),
            (MidLeftQuarter, false, LeftQuarter, MidRightQuarter),
            (MidRightQuarter, true, MidLeftQuarter, RightQuarter),
            (MidRightQuarter, false, MidLeftQuarter, RightQuarter),
            (RightQuarter, true, MidRightQuarter, RightHalf),
            (RightQuarter, false, MidRightQuarter, RightQuarter),
            (LeftThird, true, LeftHalf, CenterThird),
            (LeftThird, false, LeftThird, CenterThird),
            (CenterThird, true, LeftThird, RightThird),
            (CenterThird, false, LeftThird, RightThird),
            (RightThird, true, CenterThird, RightHalf),
            (RightThird, false, CenterThird, RightThird),
            (LeftHalf, true, LeftTwoThirds, RightHalf),
            (LeftHalf, false, LeftHalf, RightHalf),
            (RightHalf, true, LeftHalf, RightTwoThirds),
            (RightHalf, false, LeftHalf, RightHalf),
            (LeftTwoThirds, true, LeftTwoThirds, RightTwoThirds),
            (LeftTwoThirds, false, LeftTwoThirds, RightTwoThirds),
            (RightTwoThirds, true, LeftTwoThirds, RightTwoThirds),
            (RightTwoThirds, false, LeftTwoThirds, RightTwoThirds),
            (Full, false, LeftHalf, RightHalf),
        ];
        for (column, grows, left, right) in table {
            let context = format!("{column:?}, puede crecer: {grows}");
            assert_eq!(column.toward_left(grows), left, "← {context}");
            assert_eq!(column.toward_right(grows), right, "→ {context}");
        }
    }

    /// La primera flecha horizontal da la mitad, un tercio o un cuarto.
    #[test]
    fn cada_cuadricula_empieza_por_su_ancho() {
        for (grid, left, right) in [
            (Grid::Quadrants, Column::LeftHalf, Column::RightHalf),
            (Grid::Sextants, Column::LeftThird, Column::RightThird),
            (Grid::Octants, Column::LeftQuarter, Column::RightQuarter),
        ] {
            let start = |arrow| {
                let Placement { column, row } = Placement::start(arrow, grid);
                (column, row)
            };
            assert_eq!(start(Arrow::Left), (left, Row::Full));
            assert_eq!(start(Arrow::Right), (right, Row::Full));
            // Las verticales empiezan igual en las tres.
            assert_eq!(start(Arrow::Up), (Column::Full, Row::Top));
            assert_eq!(start(Arrow::Down), (Column::Full, Row::Bottom));
        }
    }

    #[test]
    fn en_la_de_2_por_2_nada_se_sale_de_las_mitades() {
        for first in [Arrow::Left, Arrow::Right, Arrow::Up, Arrow::Down] {
            let mut placement = Placement::start(first, Grid::Quadrants);
            for arrow in [Arrow::Left, Arrow::Left, Arrow::Left, Arrow::Right] {
                placement = placement.next(arrow, Grid::Quadrants);
                assert!(placement.column.is_half(), "{first:?}: {placement:?}");
            }
        }
    }

    #[test]
    fn se_reconoce_un_monitor_ultrawide() {
        let screen = |width, height| Rect::new(-width, 0, width, height);
        for wide in [
            screen(2560, 1080),
            screen(3440, 1440),
            screen(3840, 1600),
            screen(5120, 1440),
        ] {
            assert!(GridMode::Auto.is_ultrawide(&wide), "{wide:?}");
            assert!(!GridMode::Quadrants.is_ultrawide(&wide));
        }
        for normal in [
            screen(1920, 1080),
            screen(2560, 1600),
            screen(1512, 982),
            screen(1080, 1920),
            // Un ultrawide en vertical.
            screen(1440, 3440),
        ] {
            assert!(!GridMode::Auto.is_ultrawide(&normal), "{normal:?}");
            assert!(GridMode::Ultrawide.is_ultrawide(&normal));
        }
    }

    #[test]
    fn las_verticales_conservan_la_columna() {
        for grid in GRIDS {
            for column in COLUMNS {
                for row in ROWS {
                    let placement = Placement { column, row };
                    let up = placement.next(Arrow::Up, grid);
                    let down = placement.next(Arrow::Down, grid);
                    assert_eq!((up.column, up.row), (column, Row::Top));
                    assert_eq!((down.column, down.row), (column, Row::Bottom));
                }
            }
        }
    }

    #[test]
    fn las_horizontales_conservan_la_fila() {
        for grid in GRIDS {
            for column in COLUMNS {
                for row in ROWS {
                    let placement = Placement { column, row };
                    assert_eq!(placement.next(Arrow::Left, grid).row, row);
                    assert_eq!(placement.next(Arrow::Right, grid).row, row);
                }
            }
        }
    }

    /// Sin huecos ni solapamientos con cualquier tamaño, también si no es
    /// divisible por tres ni por cuatro y con el origen en coordenadas negativas.
    #[test]
    fn las_zonas_cubren_el_area_exacta() {
        use Column::*;
        for width in 900..=960 {
            for height in [1040, 1041] {
                for x in [-1920, -7, 0, 13] {
                    let area = Rect::new(x, 31, width, height);
                    let rect = |column, row| Placement { column, row }.rect(area);
                    let tiles = [
                        vec![LeftThird, CenterThird, RightThird],
                        vec![LeftHalf, RightHalf],
                        vec![LeftTwoThirds, RightThird],
                        vec![LeftThird, RightTwoThirds],
                        vec![LeftQuarter, MidLeftQuarter, MidRightQuarter, RightQuarter],
                        vec![LeftHalf, MidRightQuarter, RightQuarter],
                        vec![LeftQuarter, MidLeftQuarter, RightHalf],
                        vec![Full],
                    ];
                    for columns in tiles {
                        for row in ROWS {
                            let mut edge = area.x;
                            for &column in &columns {
                                let zone = rect(column, row);
                                assert_eq!(zone.x, edge, "{columns:?} en {area:?}");
                                edge = zone.right();
                            }
                            assert_eq!(edge, area.right(), "{columns:?} en {area:?}");
                        }
                    }
                    let top = rect(Full, Row::Top);
                    let bottom = rect(Full, Row::Bottom);
                    assert_eq!(top.y, area.y);
                    assert_eq!(top.bottom(), bottom.y);
                    assert_eq!(bottom.bottom(), area.bottom());
                }
            }
        }
    }
}
