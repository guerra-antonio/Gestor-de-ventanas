//! Ejemplos de la guía. Las posiciones las calcula la misma lógica que mueve las
//! ventanas, así que la guía no puede contar otra cosa.

use gestor_core::{Action, Column, Grid, Placement, Rect, Row};
use serde::Serialize;

use Action::{Down, Left, Maximize, Right, Up};

#[derive(Clone, Serialize)]
pub struct Section {
    title: &'static str,
    text: &'static str,
    examples: Vec<Vec<Step>>,
}

/// Unas teclas y dónde dejan la ventana.
#[derive(Clone, Serialize)]
pub struct Step {
    actions: Vec<Action>,
    zone: Zone,
    /// Ventanas que ya estaban colocadas.
    others: Vec<Zone>,
}

/// Parte de la pantalla que ocupa la ventana, de 0 a 1, con su nombre.
#[derive(Clone, Serialize)]
pub struct Zone {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    name: String,
}

/// Título, explicación y secuencias de ejemplo sobre una sola ventana.
type Topic = (&'static str, &'static str, &'static [&'static [Action]]);

const FULL_SCREEN: Topic = (
    "Pantalla completa",
    "Maximiza la ventana. Al repetirlo, vuelve a donde estaba.",
    &[&[Maximize]],
);

const ON_ULTRAWIDE: [Topic; 5] = [
    (
        "Tercios",
        "La primera flecha lleva la ventana a ese lado. Las siguientes la pasean de un tercio a otro.",
        &[&[Right, Left, Left], &[Left, Right]],
    ),
    (
        "Más ancha",
        "Si insistes hacia el mismo borde, la ventana crece: un tercio, la mitad, dos tercios.",
        &[&[Right, Right, Right], &[Left, Left, Left]],
    ),
    (
        "Media altura",
        "Con el ancho ya elegido, arriba y abajo la dejan en media altura.",
        &[&[Right, Left, Up], &[Left, Left, Down]],
    ),
    (
        "Esquinas",
        "Si empiezas por arriba o abajo, la ventana ocupa todo el ancho y después eliges el lado.",
        &[&[Up, Right], &[Down, Left, Up]],
    ),
    FULL_SCREEN,
];

const ON_OTHERS: [Topic; 3] = [
    (
        "Mitades",
        "Cada flecha lleva la ventana a esa mitad de la pantalla.",
        &[&[Left, Right], &[Up, Down]],
    ),
    (
        "Esquinas",
        "Dos flechas la llevan a la esquina que señalan, en cualquier orden. Las siguientes la \
         pasean de una a otra.",
        &[&[Left, Up, Right], &[Down, Right]],
    ),
    FULL_SCREEN,
];

/// Lo que se puede hacer en una pantalla ultrawide, o en una corriente.
pub fn sections(ultrawide: bool) -> Vec<Section> {
    let explain = |topics: &[Topic], grid| -> Vec<Section> {
        let section = |&(title, text, examples): &Topic| Section {
            title,
            text,
            examples: examples.iter().map(|keys| steps(keys, grid)).collect(),
        };
        topics.iter().map(section).collect()
    };
    if !ultrawide {
        return explain(&ON_OTHERS, Grid::Quadrants);
    }
    let mut sections = explain(&ON_ULTRAWIDE, Grid::Sextants);
    sections.insert(
        2,
        Section {
            title: "Una mitad y dos cuartos",
            text: "Con una ventana en la mitad, las demás empiezan por un cuarto en vez de por un \
                   tercio. Vale mientras esa mitad siga en su sitio y a la vista.",
            examples: vec![half_and_quarters()],
        },
    );
    sections
}

/// Una tecla detrás de otra, sobre la misma ventana.
fn steps(keys: &[Action], grid: Grid) -> Vec<Step> {
    let mut current: Option<Placement> = None;
    keys.iter()
        .map(|&action| {
            current = action.arrow().map(|arrow| match current {
                Some(placement) => placement.next(arrow, grid),
                None => Placement::start(arrow, grid),
            });
            Step {
                actions: vec![action],
                zone: current.map_or_else(Zone::full, Zone::of),
                others: Vec::new(),
            }
        })
        .collect()
}

/// Tres ventanas, cada una con sus teclas. La primera activa el octante para las demás.
fn half_and_quarters() -> Vec<Step> {
    let mut placed = Vec::new();
    let windows: [(Grid, &[Action]); 3] = [
        (Grid::Sextants, &[Left, Left]),
        (Grid::Octants, &[Right]),
        (Grid::Octants, &[Right, Left]),
    ];
    windows
        .into_iter()
        .filter_map(|(grid, keys)| {
            let Step { zone, .. } = steps(keys, grid).pop()?;
            let others = placed.clone();
            placed.push(zone.clone());
            Some(Step {
                actions: keys.to_vec(),
                zone,
                others,
            })
        })
        .collect()
}

impl Zone {
    pub fn of(placement: Placement) -> Self {
        // Divisible por tres y por cuatro: las fracciones salen exactas.
        const SIDE: i32 = 6000;
        let rect = placement.rect(Rect::new(0, 0, SIDE, SIDE));
        let part = |length: i32| f64::from(length) / f64::from(SIDE);
        Self {
            x: part(rect.x),
            y: part(rect.y),
            width: part(rect.width),
            height: part(rect.height),
            name: name(placement),
        }
    }

    pub fn full() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            name: "Pantalla completa".into(),
        }
    }
}

fn name(placement: Placement) -> String {
    let column = match placement.column {
        Column::LeftQuarter => "Cuarto izquierdo",
        Column::MidLeftQuarter => "Cuarto central izquierdo",
        Column::MidRightQuarter => "Cuarto central derecho",
        Column::RightQuarter => "Cuarto derecho",
        Column::LeftThird => "Tercio izquierdo",
        Column::CenterThird => "Tercio central",
        Column::RightThird => "Tercio derecho",
        Column::LeftHalf => "Mitad izquierda",
        Column::RightHalf => "Mitad derecha",
        Column::LeftTwoThirds => "Dos tercios izquierdos",
        Column::RightTwoThirds => "Dos tercios derechos",
        Column::Full => {
            return match placement.row {
                Row::Full => "Pantalla completa",
                Row::Top => "Mitad superior",
                Row::Bottom => "Mitad inferior",
            }
            .into();
        }
    };
    match placement.row {
        Row::Full => column.into(),
        Row::Top => format!("{column}, arriba"),
        Row::Bottom => format!("{column}, abajo"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(steps: &[Step]) -> Vec<&str> {
        steps.iter().map(|step| step.zone.name.as_str()).collect()
    }

    #[test]
    fn la_guia_cuenta_lo_que_pasa_de_verdad() {
        for (grid, keys, expected) in [
            (
                Grid::Sextants,
                [Right, Left, Up],
                ["Tercio derecho", "Tercio central", "Tercio central, arriba"],
            ),
            (
                Grid::Sextants,
                [Left, Left, Left],
                [
                    "Tercio izquierdo",
                    "Mitad izquierda",
                    "Dos tercios izquierdos",
                ],
            ),
            (
                Grid::Sextants,
                [Up, Right, Down],
                [
                    "Mitad superior",
                    "Mitad derecha, arriba",
                    "Mitad derecha, abajo",
                ],
            ),
            (
                Grid::Quadrants,
                [Left, Left, Up],
                [
                    "Mitad izquierda",
                    "Mitad izquierda",
                    "Mitad izquierda, arriba",
                ],
            ),
        ] {
            assert_eq!(names(&steps(&keys, grid)), expected);
        }
        let zone = Zone::of(Placement {
            column: Column::CenterThird,
            row: Row::Bottom,
        });
        let third = 1.0 / 3.0;
        assert_eq!(
            (zone.x, zone.y, zone.width, zone.height),
            (third, 0.5, third, 0.5)
        );
    }

    /// Las tres ventanas del ejemplo llenan la pantalla sin pisarse.
    #[test]
    fn una_mitad_y_dos_cuartos_encajan() {
        let steps = half_and_quarters();
        assert_eq!(
            names(&steps),
            [
                "Mitad izquierda",
                "Cuarto derecho",
                "Cuarto central derecho"
            ]
        );
        let places: Vec<_> = steps.iter().map(|s| (s.zone.x, s.zone.width)).collect();
        assert_eq!(places, [(0.0, 0.5), (0.75, 0.25), (0.5, 0.25)]);
        let others: Vec<_> = steps.iter().map(|step| step.others.len()).collect();
        assert_eq!(others, [0, 1, 2]);
    }

    /// En una pantalla corriente no se habla de tercios ni de cuartos.
    #[test]
    fn cada_pantalla_tiene_su_guia() {
        let words = |ultrawide| -> String {
            let sections = sections(ultrawide);
            let steps = sections.iter().flat_map(|s| s.examples.iter().flatten());
            let places = steps.map(|step| step.zone.name.as_str());
            let texts = sections.iter().flat_map(|s| [s.title, s.text]);
            texts
                .chain(places)
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase()
        };
        let (wide, normal) = (words(true), words(false));
        for word in ["tercio", "cuarto"] {
            assert!(wide.contains(word), "{word}");
            assert!(!normal.contains(word), "{word}: {normal}");
        }
        for word in ["mitad", "esquina", "pantalla completa"] {
            assert!(wide.contains(word) && normal.contains(word), "{word}");
        }
    }
}
