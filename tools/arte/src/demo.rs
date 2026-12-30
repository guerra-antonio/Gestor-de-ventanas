//! Demostraciones animadas para el README. Son SVG con animación propia: GitHub las
//! reproduce y se ven nítidas a cualquier tamaño.

use gestor_core::{Arrow, Grid, Placement, Rect};

const WIDTH: i32 = 860;
const HEIGHT: i32 = 432;
/// Con la forma del área útil de un monitor de 3440 × 1440.
const SCREEN: Rect = Rect {
    x: 40,
    y: 36,
    width: 780,
    height: 316,
};
/// Segundos hasta la primera tecla, entre teclas, de más al cambiar de ventana y al
/// terminar.
const BEFORE: f64 = 1.0;
const EVERY: f64 = 1.1;
const CHANGE: f64 = 0.5;
const AFTER: f64 = 1.9;
/// Algo más lenta que la de verdad, para que se aprecie.
const GLIDE: f64 = 0.2;

/// Marco y contenido de la ventana activa, y de las demás.
const ACTIVE: [&str; 2] = ["url(#ventana)", "#fff6e6"];
const IDLE: [&str; 2] = ["#7683b0", "#cfd5e8"];

/// Una ventana y las flechas que la llevan a su sitio, cada una con su rótulo.
pub struct Window<'a> {
    pub start: Rect,
    pub grid: Grid,
    pub keys: &'a [(Arrow, &'a str)],
}

impl Window<'_> {
    /// Dónde está antes de la primera tecla y después de cada una.
    fn frames(&self) -> Vec<Rect> {
        let mut frames = vec![self.start];
        let mut current: Option<Placement> = None;
        for &(arrow, _) in self.keys {
            let next = match current {
                Some(placement) => placement.next(arrow, self.grid),
                None => Placement::start(arrow, self.grid),
            };
            frames.push(next.rect(SCREEN));
            current = Some(next);
        }
        frames
    }
}

/// `columns` son las partes en que las líneas de puntos dividen la pantalla.
pub fn svg(windows: &[Window], columns: i32) -> String {
    // Instante de cada tecla, ventana por ventana.
    let mut clock = BEFORE;
    let mut presses: Vec<Vec<f64>> = Vec::new();
    for window in windows {
        let first = clock;
        presses.push(
            (0..window.keys.len())
                .map(|index| first + EVERY * index as f64)
                .collect(),
        );
        clock = first + EVERY * window.keys.len() as f64 + CHANGE;
    }
    let total = clock - CHANGE - EVERY + AFTER;
    let keys: Vec<(f64, Arrow, &str)> = windows
        .iter()
        .zip(&presses)
        .flat_map(|(window, times)| times.iter().zip(window.keys))
        .map(|(&time, &(arrow, caption))| (time, arrow, caption))
        .collect();

    // Una lista de valores por propiedad: quieta hasta cada tecla, y de camino después.
    let glide = |name: &str, frames: &[Rect], presses: &[f64], value: &dyn Fn(&Rect) -> i32| {
        let mut values = vec![value(&frames[0])];
        let mut times = vec![0.0];
        let mut splines = Vec::new();
        for (pair, press) in frames.windows(2).zip(presses) {
            values.extend([value(&pair[0]), value(&pair[1])]);
            times.extend([*press, press + GLIDE]);
            splines.extend(["0 0 1 1", "0.33 1 0.68 1"]);
        }
        values.push(*values.last().unwrap());
        times.push(total);
        splines.push("0 0 1 1");
        format!(
            r#"<animate attributeName="{name}" dur="{total:.2}s" repeatCount="indefinite" calcMode="spline" values="{}" keyTimes="{}" keySplines="{}"/>"#,
            join(&values),
            times
                .iter()
                .map(|time| format!("{:.4}", time / total))
                .collect::<Vec<_>>()
                .join(";"),
            splines.join(";")
        )
    };
    // Visible solo entre dos instantes.
    let between = |from: f64, to: f64| {
        format!(
            r#"<animate attributeName="opacity" dur="{total:.2}s" repeatCount="indefinite" calcMode="discrete" values="0;1;0" keyTimes="0;{:.4};{:.4}"/>"#,
            from / total,
            (to / total).min(0.9999)
        )
    };

    let shape = |window: usize, [frame, content]: [&str; 2]| {
        let frames = windows[window].frames();
        let presses = &presses[window];
        let layer = |inset: i32, title: i32, radius: i32, fill: &str| {
            let part = |rect: &Rect| {
                Rect::new(
                    rect.x + 3 + inset,
                    rect.y + 3 + title,
                    rect.width - 6 - 2 * inset,
                    rect.height - 6 - inset - title,
                )
            };
            let end = part(&frames[frames.len() - 1]);
            format!(
                r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="{fill}">{}{}{}{}</rect>"#,
                end.x,
                end.y,
                end.width,
                end.height,
                glide("x", &frames, presses, &|rect| part(rect).x),
                glide("y", &frames, presses, &|rect| part(rect).y),
                glide("width", &frames, presses, &|rect| part(rect).width),
                glide("height", &frames, presses, &|rect| part(rect).height),
            )
        };
        layer(0, 0, 8, frame) + &layer(4, 20, 5, content)
    };
    let drawn: String = if let [_] = windows {
        shape(0, ACTIVE)
    } else {
        // Al principio, cada una tapa a la siguiente.
        let idle = (0..windows.len()).rev().map(|index| shape(index, IDLE));
        // Pasa a ser la activa un momento antes de su primera tecla, y se pone encima.
        let activated = |index: usize| match index {
            0 => 0.0,
            _ => presses[index][0] - CHANGE,
        };
        let active = (0..windows.len()).map(|index| {
            let last = index + 1 == windows.len();
            let until = if last { total } else { activated(index + 1) };
            format!(
                r#"<g opacity="{}">{}{}</g>"#,
                i32::from(last),
                between(activated(index), until),
                shape(index, ACTIVE)
            )
        });
        idle.chain(active).collect()
    };
    let fade = format!(
        r#"<animate attributeName="opacity" dur="{total:.2}s" repeatCount="indefinite" values="0;1;1;0" keyTimes="0;{:.4};{:.4};1"/>"#,
        0.25 / total,
        1.0 - 0.3 / total
    );

    let captions: String = keys
        .iter()
        .enumerate()
        .map(|(index, (time, _, caption))| {
            let until = keys.get(index + 1).map_or(total, |next| next.0);
            // Quien no reproduzca la animación ve el resultado final.
            let opacity = i32::from(index + 1 == keys.len());
            format!(
                r##"<text x="{}" y="397" font-size="19" font-weight="600" fill="#ffffff" opacity="{opacity}">{caption}{}</text>"##,
                SCREEN.x,
                between(*time, until)
            )
        })
        .collect();

    let (cap, gap, right) = (36, 6, SCREEN.right());
    let arrows: String = [
        (Arrow::Left, "←"),
        (Arrow::Up, "↑"),
        (Arrow::Down, "↓"),
        (Arrow::Right, "→"),
    ]
    .iter()
    .enumerate()
    .map(|(position, (arrow, label))| {
        let x = right - (4 - position as i32) * (cap + gap) + gap;
        let lit: String = keys
            .iter()
            .filter(|(_, key, _)| key == arrow)
            .map(|(time, ..)| {
                format!(
                    r#"<g opacity="0">{}{}</g>"#,
                    key(x, cap, label, true),
                    between(*time, time + 0.4)
                )
            })
            .collect();
        key(x, cap, label, false) + &lit
    })
    .collect();
    let held = right - 4 * (cap + gap) - 18;
    let modifiers = key(held - 54 - gap - 46, 54, "Ctrl", true) + &key(held - 46, 46, "Alt", true);

    let guides: String = (1..columns)
        .map(|index| {
            format!(
                r##"<path d="M{} {}v{}" stroke="#ffffff" stroke-opacity="0.16" stroke-dasharray="4 7"/>"##,
                SCREEN.x + SCREEN.width * index / columns,
                SCREEN.y + 10,
                SCREEN.height - 20
            )
        })
        .collect();

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {HEIGHT}" width="{WIDTH}" height="{HEIGHT}" font-family="'Segoe UI', -apple-system, system-ui, sans-serif">
<defs>
<linearGradient id="pantalla" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3a4d8f"/><stop offset="1" stop-color="#1d2850"/></linearGradient>
<linearGradient id="ventana" gradientUnits="userSpaceOnUse" x1="0" y1="{top}" x2="0" y2="{bottom}"><stop offset="0" stop-color="#ffcb5c"/><stop offset="1" stop-color="#ff9d1c"/></linearGradient>
</defs>
<rect width="{WIDTH}" height="{HEIGHT}" rx="18" fill="#141722"/>
<rect x="{}" y="{}" width="{}" height="{}" rx="8" fill="url(#pantalla)"/>
{guides}
<g>{fade}{drawn}</g>
{captions}
{modifiers}{arrows}
</svg>
"##,
        SCREEN.x - 3,
        SCREEN.y - 3,
        SCREEN.width + 6,
        SCREEN.height + 6,
        top = SCREEN.y,
        bottom = SCREEN.bottom(),
    )
}

fn key(x: i32, width: i32, label: &str, lit: bool) -> String {
    let (fill, text, edge) = if lit {
        ("#ffb02e", "#2a1a00", "#c97a00")
    } else {
        ("#2a3044", "#c5cbdd", "#454d66")
    };
    format!(
        r#"<rect x="{x}" y="373" width="{width}" height="36" rx="8" fill="{fill}" stroke="{edge}"/><text x="{}" y="397" font-size="17" text-anchor="middle" fill="{text}">{label}</text>"#,
        x + width / 2
    )
}

fn join(values: &[i32]) -> String {
    values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(";")
}
