//! Recorrido animado de una ventana hasta su zona.
//!
//! La animación es solo una serie de zonas intermedias. La última petición es siempre
//! el destino exacto, así que el resultado es el mismo con ella y sin ella.

use std::time::Duration;

use crate::geometry::{Rect, Zone};

/// Lo que dura un recorrido: se ve de dónde a dónde va la ventana y no hace esperar.
const DURATION: Duration = Duration::from_millis(130);

/// Ventaja con la que empieza, para que la ventana se mueva ya con la propia tecla y
/// no un fotograma después.
const HEAD_START: Duration = Duration::from_millis(8);

/// Un recorrido más corto que esto no se aprecia.
const SHORTEST: i32 = 8;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Glide {
    zone: Zone,
    from: Rect,
    to: Rect,
    start: Duration,
}

impl Glide {
    /// Recorrido desde `from` hasta la zona, que empieza en el instante `now`. Es
    /// `None` si no hay casi nada que recorrer.
    ///
    /// Una ventana ligera cambia de tamaño por el camino. Una pesada (`rigid`) se
    /// desliza con el que tiene, que apenas cuesta, y lo cambia una sola vez al llegar.
    pub fn new(zone: Zone, from: Rect, rigid: bool, now: Duration) -> Option<Self> {
        let to = if rigid {
            zone.fit(from.width, from.height)
        } else {
            zone.target
        };
        (!from.is_near(&to, SHORTEST)).then_some(Self {
            zone,
            from,
            to,
            start: now.saturating_sub(HEAD_START),
        })
    }

    /// Zona que toca en el instante `now`, o `None` si el recorrido ya terminó.
    pub fn at(&self, now: Duration) -> Option<Zone> {
        let elapsed = now.saturating_sub(self.start);
        if elapsed >= DURATION {
            return None;
        }
        // Sale deprisa y frena al llegar.
        let left = 1.0 - elapsed.as_secs_f64() / DURATION.as_secs_f64();
        let progress = 1.0 - left.powi(3);
        // Se interpolan los bordes, no el ancho y el alto: así un borde que no cambia
        // se queda quieto, sin temblar un píxel por el redondeo.
        let edge = |from: i32, to: i32| from + (f64::from(to - from) * progress).round() as i32;
        Some(Zone {
            target: Rect::from_edges(
                edge(self.from.x, self.to.x),
                edge(self.from.y, self.to.y),
                edge(self.from.right(), self.to.right()),
                edge(self.from.bottom(), self.to.bottom()),
            ),
            ..self.zone
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Align, Anchor};

    const AREA: Rect = Rect::new(0, 0, 3440, 1440);
    const START: Duration = Duration::from_secs(5);

    fn zone(target: Rect) -> Zone {
        Zone {
            target,
            anchor: Anchor {
                horizontal: Align::End,
                vertical: Align::Start,
            },
            area: AREA,
        }
    }

    /// Lo que se ve en cada milisegundo, hasta que termina.
    fn path(glide: &Glide) -> Vec<Rect> {
        (0..1000)
            .map_while(|ms| glide.at(START + Duration::from_millis(ms)))
            .map(|zone| zone.target)
            .collect()
    }

    #[test]
    fn avanza_sin_retroceder_y_dura_poco_mas_de_una_decima() {
        let from = Rect::new(400, 200, 900, 700);
        let to = Rect::new(2293, 0, 1147, 1440);
        let path = path(&Glide::new(zone(to), from, false, START).unwrap());
        assert!((110..=130).contains(&path.len()), "{} ms", path.len());
        // Con la propia tecla ya se nota que se mueve.
        assert!(path[0].x - from.x > 200);
        for pair in path.windows(2) {
            assert!(pair[0].x <= pair[1].x && pair[0].y >= pair[1].y);
            assert!(pair[0].right() <= pair[1].right() && pair[0].bottom() <= pair[1].bottom());
        }
        assert!(path.last().unwrap().is_near(&to, 1));
    }

    /// Al ensanchar una ventana contra un borde, ese borde no debe moverse ni un píxel.
    #[test]
    fn un_borde_que_no_cambia_se_queda_quieto() {
        let from = Rect::new(2293, 0, 1147, 1440);
        let to = Rect::new(1720, 0, 1720, 1440);
        for rect in path(&Glide::new(zone(to), from, false, START).unwrap()) {
            assert_eq!((rect.right(), rect.y, rect.height), (3440, 0, 1440));
        }
    }

    #[test]
    fn una_ventana_pesada_conserva_su_tamano_por_el_camino() {
        let from = Rect::new(400, 200, 900, 700);
        let glide = Glide::new(zone(Rect::new(2293, 0, 1147, 1440)), from, true, START).unwrap();
        let path = path(&glide);
        assert!(path.iter().all(|r| (r.width, r.height) == (900, 700)));
        // Llega apoyada en el mismo borde que tendrá después.
        assert!(
            path.last()
                .unwrap()
                .is_near(&Rect::new(2540, 0, 900, 700), 1)
        );
    }

    #[test]
    fn sin_distancia_no_hay_recorrido() {
        let to = Rect::new(1720, 0, 1720, 1440);
        let almost = Rect::new(1716, 0, 1724, 1440);
        assert!(Glide::new(zone(to), almost, false, START).is_none());
        // Una pesada que solo crece hacia dentro ya está en su sitio.
        let third = Rect::new(2293, 0, 1147, 1440);
        assert!(Glide::new(zone(to), third, true, START).is_none());
    }
}
