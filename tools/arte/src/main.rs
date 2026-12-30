//! La identidad visual en un solo sitio: una ventana panorámica dividida en tres
//! columnas, con una destacada.

mod demo;

use std::fs;
use std::path::Path;

use gestor_core::Arrow::{Left, Right, Up};
use gestor_core::{Grid, Rect};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};

const PROJECT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn main() {
    let project = Path::new(PROJECT);
    let assets = project.join("src-tauri/icons");
    fs::create_dir_all(assets.join("bandeja")).unwrap();
    fs::create_dir_all(assets.join("instalador")).unwrap();

    let mut icon = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256] {
        let pixels = straight_rgba(&render(&app_icon(size), size, size));
        let image = ico::IconImage::from_rgba_data(size, size, pixels);
        // El formato clásico, salvo el tamaño grande: algunos programas no entienden otro.
        let entry = if size < 256 {
            ico::IconDirEntry::encode_as_bmp(&image)
        } else {
            ico::IconDirEntry::encode_as_png(&image)
        };
        icon.add_entry(entry.unwrap());
    }
    icon.write(fs::File::create(assets.join("icon.ico")).unwrap())
        .unwrap();

    // Solo los de doble densidad, que macOS sabe reducir. Con los de 16 y 32 sencillos, no
    // reconoce la forma en esos tamaños y encierra el icono en un marco gris.
    let mut icon = icns::IconFamily::new();
    for size in [32, 64, 256, 512, 1024] {
        let pixels = straight_rgba(&render(&mac_icon(size), size, size));
        let image = icns::Image::from_data(icns::PixelFormat::RGBA, size, size, pixels);
        let kind = icns::IconType::from_pixel_size_and_density(size, size, 2);
        icon.add_icon_with_type(&image.unwrap(), kind.unwrap())
            .unwrap();
    }
    icon.write(fs::File::create(assets.join("icon.icns")).unwrap())
        .unwrap();

    for (name, size) in [
        ("32x32", 32),
        ("128x128", 128),
        ("128x128@2x", 256),
        ("icon", 512),
    ] {
        save_png(
            &assets.join(format!("{name}.png")),
            &app_icon(size),
            size,
            size,
        );
    }
    fs::write(project.join("ui/icono.svg"), app_icon(1024)).unwrap();

    for size in [16, 20, 24, 28, 32, 40, 48, 64] {
        for (name, colors) in [("oscura", &ON_DARK), ("clara", &ON_LIGHT)] {
            let path = assets.join(format!("bandeja/{name}-{size}.png"));
            save_png(&path, &tray_icon(size, colors), size, size);
        }
    }
    for (name, highlight) in [("mac", 1.0), ("mac-sin-permiso", RESTING)] {
        let path = assets.join(format!("bandeja/{name}.png"));
        save_png(&path, &menu_bar_icon(highlight), 36, 44);
    }

    save_bmp(&assets.join("instalador/cabecera.bmp"), &header(), 150, 57);
    save_bmp(&assets.join("instalador/lateral.bmp"), &sidebar(), 164, 314);

    let alone = |keys| {
        let window = demo::Window {
            start: Rect::new(210, 96, 330, 180),
            grid: Grid::Sextants,
            keys,
        };
        demo::svg(&[window], 3)
    };
    for (name, svg) in [
        (
            "demo-tercios",
            alone(&[
                (Right, "Tercio derecho"),
                (Left, "Tercio central"),
                (Left, "Tercio izquierdo"),
            ]),
        ),
        (
            "demo-esquina",
            alone(&[
                (Right, "Tercio derecho"),
                (Right, "Mitad derecha"),
                (Up, "Mitad derecha, arriba"),
            ]),
        ),
        (
            "demo-octante",
            demo::svg(
                &[
                    demo::Window {
                        start: Rect::new(170, 76, 330, 180),
                        grid: Grid::Sextants,
                        keys: &[(Left, "Tercio izquierdo"), (Left, "Mitad izquierda")],
                    },
                    demo::Window {
                        start: Rect::new(270, 112, 330, 180),
                        grid: Grid::Octants,
                        keys: &[(Right, "Otra ventana: cuarto derecho")],
                    },
                    demo::Window {
                        start: Rect::new(370, 148, 330, 180),
                        grid: Grid::Octants,
                        keys: &[
                            (Right, "Y otra: cuarto derecho"),
                            (Left, "Y otra: cuarto central derecho"),
                        ],
                    },
                ],
                4,
            ),
        ),
    ] {
        fs::write(project.join(format!("docs/{name}.svg")), svg).unwrap();
    }
}

const GRADIENTS: &str = r##"
<linearGradient id="placa" x1="0" y1="0" x2="0" y2="1">
  <stop offset="0" stop-color="#3a4d8f"/><stop offset="1" stop-color="#1d2850"/>
</linearGradient>
<linearGradient id="destacada" x1="0" y1="0" x2="0" y2="1">
  <stop offset="0" stop-color="#ffcb5c"/><stop offset="1" stop-color="#ff9d1c"/>
</linearGradient>"##;

/// Tres columnas en el rectángulo indicado, con la derecha destacada.
fn columns(x: f64, y: f64, width: f64, height: f64, gap: f64, radius: f64) -> String {
    let column = (width - 2.0 * gap) / 3.0;
    (0..3)
        .map(|index| {
            let left = x + f64::from(index) * (column + gap);
            let fill = if index == 2 {
                r#"fill="url(#destacada)""#
            } else {
                r##"fill="#c9d4ff" fill-opacity="0.42""##
            };
            format!(
                r#"<rect x="{left}" y="{y}" width="{column}" height="{height}" rx="{radius}" {fill}/>"#
            )
        })
        .collect()
}

fn app_icon(size: u32) -> String {
    let body = if size <= 32 {
        // En pequeño, menos detalle y todo sobre píxeles enteros.
        let unit = f64::from(size);
        let gap = (unit / 16.0).round().max(1.0);
        let column = ((unit * 0.78 - 2.0 * gap) / 3.0).round();
        let width = 3.0 * column + 2.0 * gap;
        let height = (unit * 0.56).round();
        let (x, y) = (
            ((unit - width) / 2.0).floor(),
            ((unit - height) / 2.0).floor(),
        );
        format!(
            r#"<rect width="{unit}" height="{unit}" rx="{}" fill="url(#placa)"/>{}"#,
            unit * 0.21,
            columns(x, y, width, height, gap, (unit / 24.0).round())
        )
    } else {
        format!(
            r#"<g transform="scale({})">{}</g>"#,
            f64::from(size) / 1024.0,
            plate()
        )
    };
    svg(size, size, &body)
}

/// El dibujo completo, en un cuadrado de 1024 de lado.
fn plate() -> String {
    format!(
        r##"
<rect x="24" y="24" width="976" height="976" rx="220" fill="url(#placa)"/>
<rect x="26" y="26" width="972" height="972" rx="218" fill="none" stroke="#ffffff" stroke-opacity="0.14" stroke-width="4"/>
{}"##,
        columns(152.0, 282.0, 720.0, 460.0, 30.0, 40.0)
    )
}

/// Con el margen que llevan todos los iconos en un Mac. La sombra la pone macOS.
fn mac_icon(size: u32) -> String {
    let scale = f64::from(size) / 1024.0;
    let body = format!(
        r#"<g transform="scale({scale}) translate(512 512) scale({}) translate(-512 -512)">{}</g>"#,
        824.0 / 976.0,
        plate()
    );
    svg(size, size, &body)
}

struct TrayColors {
    resting: &'static str,
    highlight: &'static str,
}

const ON_DARK: TrayColors = TrayColors {
    resting: r##"fill="#ffffff" fill-opacity="0.75""##,
    highlight: r##"fill="#ffb02e""##,
};
const ON_LIGHT: TrayColors = TrayColors {
    resting: r##"fill="#1b1b1b" fill-opacity="0.62""##,
    highlight: r##"fill="#e07b00""##,
};

/// Las tres columnas del icono, sin fondo y alineadas a píxeles enteros. Un marco
/// alrededor las haría parecer una batería.
fn tray_icon(size: u32, colors: &TrayColors) -> String {
    let unit = f64::from(size);
    let gap = (unit / 16.0).round().max(1.0);
    let column = ((unit * 0.88 - 2.0 * gap) / 3.0).round();
    let height = (unit * 0.69).round();
    let left = ((unit - 3.0 * column - 2.0 * gap) / 2.0).floor();
    let top = ((unit - height) / 2.0).round();
    let bars: String = (0..3)
        .map(|index| {
            let fill = if index == 2 {
                colors.highlight
            } else {
                colors.resting
            };
            format!(
                r#"<rect x="{}" y="{top}" width="{column}" height="{height}" rx="{}" {fill}/>"#,
                left + f64::from(index) * (column + gap),
                unit / 16.0,
            )
        })
        .collect();
    svg(size, size, &bars)
}

/// Transparencia de las columnas sin destacar en la barra de menús.
const RESTING: f64 = 0.45;

/// Las mismas columnas para la barra de menús de un Mac, al doble de su tamaño. El color lo
/// pone macOS: solo cuenta la transparencia. A la mitad también caen en píxeles enteros.
fn menu_bar_icon(highlight: f64) -> String {
    let bars: String = [(2, RESTING), (14, RESTING), (26, highlight)]
        .map(|(x, opacity)| {
            format!(
                r#"<rect x="{x}" y="10" width="8" height="24" rx="2.5" fill-opacity="{opacity}"/>"#
            )
        })
        .concat();
    svg(36, 44, &bars)
}

/// Cabecera de las páginas del instalador. El texto va a la izquierda.
fn header() -> String {
    svg(
        150,
        57,
        &format!(
            r##"<rect width="150" height="57" fill="#ffffff"/>
<g transform="translate(101 8)"><rect width="41" height="41" rx="9" fill="url(#placa)"/>{}</g>"##,
            columns(6.0, 11.0, 29.0, 19.0, 1.5, 1.8)
        ),
    )
}

/// Lateral de la primera y la última página del instalador.
fn sidebar() -> String {
    let screen = |y: f64, active: &[(f64, f64, f64, f64)], opacity: f64| {
        let cells: String = active
            .iter()
            .map(|(x, top, width, height)| {
                format!(
                    r#"<rect x="{}" y="{}" width="{}" height="{}" rx="2" fill="url(#destacada)"/>"#,
                    26.0 + x * 112.0 + 1.5,
                    y + top * 48.0 + 1.5,
                    width * 112.0 - 3.0,
                    height * 48.0 - 3.0
                )
            })
            .collect();
        format!(
            r##"<g opacity="{opacity}"><rect x="26" y="{y}" width="112" height="48" rx="4" fill="#c9d4ff" fill-opacity="0.16"/>{cells}</g>"##
        )
    };
    let third = 1.0 / 3.0;
    svg(
        164,
        314,
        &format!(
            r#"<rect width="164" height="314" fill="url(#placa)"/>{}{}{}"#,
            screen(61.0, &[(2.0 * third, 0.0, third, 1.0)], 0.55),
            screen(133.0, &[(third, 0.0, third, 1.0)], 0.75),
            screen(205.0, &[(third, 0.0, third, 0.5)], 1.0),
        ),
    )
}

fn svg(width: u32, height: u32, body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><defs>{GRADIENTS}</defs>{body}</svg>"#
    )
}

fn render(svg: &str, width: u32, height: u32) -> Pixmap {
    let tree = Tree::from_str(svg, &Options::default(), &Resolvers::default()).unwrap();
    let mut pixmap = Pixmap::new(width, height).unwrap();
    resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
    pixmap
}

fn save_png(path: &Path, svg: &str, width: u32, height: u32) {
    render(svg, width, height).save_png(path).unwrap();
}

fn straight_rgba(pixmap: &Pixmap) -> Vec<u8> {
    pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect()
}

/// BMP de 24 bits, que es lo que admite el instalador.
fn save_bmp(path: &Path, svg: &str, width: u32, height: u32) {
    let pixels = straight_rgba(&render(svg, width, height));
    let stride = (width as usize * 3).next_multiple_of(4);
    let size = 54 + stride * height as usize;
    let mut file = Vec::with_capacity(size);
    file.extend(b"BM");
    file.extend((size as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend(54_u32.to_le_bytes());
    file.extend(40_u32.to_le_bytes());
    file.extend(width.to_le_bytes());
    file.extend(height.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(24_u16.to_le_bytes());
    file.extend([0; 24]);
    for row in pixels.chunks_exact(width as usize * 4).rev() {
        let start = file.len();
        for pixel in row.as_chunks::<4>().0 {
            file.extend([pixel[2], pixel[1], pixel[0]]);
        }
        file.resize(start + stride, 0);
    }
    fs::write(path, file).unwrap();
}
