//! The HAMCraft mark: an H made of two antenna masts, joined by one radio wave.
//! Every version of it (sidebar, app icon, files in brand/) comes from the
//! numbers here, on a square of 100 units.

use super::*;

const TILE_ROUND: f32 = 22.5;
/// The two masts: x, top and bottom of the line's middle.
const MASTS: [(f32, f32, f32); 2] = [(29.0, 21.0, 79.0), (71.0, 37.0, 79.0)];
const MAST_WIDTH: f32 = 11.5;
const WAVE_WIDTH: f32 = 10.0;
const WAVE_MIDDLE: f32 = 58.0;
const WAVE_HEIGHT: f32 = 9.5;
const WAVE_STEPS: usize = 32;

/// The app icon, also shown in the Dock while the app runs.
pub const ICON_PNG: &[u8] = include_bytes!("../../brand/icon-512.png");

/// One full wave from mast to mast.
fn wave() -> impl Iterator<Item = (f32, f32)> {
    let (a, b) = (MASTS[0].0, MASTS[1].0);
    (0..=WAVE_STEPS).map(move |i| {
        let t = i as f32 / WAVE_STEPS as f32;
        (a + (b - a) * t, WAVE_MIDDLE - WAVE_HEIGHT * (t * std::f32::consts::TAU).sin())
    })
}

/// The mark on its blue tile.
pub fn paint_mark(p: &egui::Painter, rect: egui::Rect) {
    let k = rect.width() / 100.0;
    let at = |x: f32, y: f32| rect.min + egui::vec2(x, y) * k;
    p.rect_filled(rect, TILE_ROUND * k, SIGNAL_BLUE);
    p.add(egui::Shape::line(wave().map(|(x, y)| at(x, y)).collect(), egui::Stroke::new(WAVE_WIDTH * k, DIAL_AMBER)));
    for (x, top, bottom) in MASTS {
        let half = MAST_WIDTH / 2.0;
        p.rect_filled(egui::Rect::from_min_max(at(x - half, top - half), at(x + half, bottom + half)), half * k, Color32::WHITE);
    }
}

/// "HAMCraft" with the heavier first half.
pub fn name_job(size: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let part = |font, color| egui::TextFormat { font_id: font, color, ..Default::default() };
    job.append("HAM", 0.0, part(bold_font(size), pal().text));
    job.append("Craft", 0.0, part(egui::FontId::proportional(size), pal().text));
    job
}

#[cfg(test)]
mod files {
    use super::*;

    fn to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
    }

    /// The icon with clear space around the tile, as Mac icons have.
    fn icon(size: u32) -> image::RgbaImage {
        let tile = 0.805; // of the picture's width
        let unit = size as f32 * tile / 100.0;
        let edge = size as f32 * (1.0 - tile) / 2.0;
        let points: Vec<_> = wave().collect();
        image::RgbaImage::from_fn(size, size, |px, py| {
            let p = ((px as f32 + 0.5 - edge) / unit, (py as f32 + 0.5 - edge) / unit);
            // How much of the pixel is inside, from the distance to the outline.
            let cover = |d: f32| (0.5 - d * unit).clamp(0.0, 1.0);
            let (qx, qy) = ((p.0 - 50.0).abs() - 50.0 + TILE_ROUND, (p.1 - 50.0).abs() - 50.0 + TILE_ROUND);
            let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - TILE_ROUND;
            let mut c = SIGNAL_BLUE.to_array().map(f32::from);
            let mut paint = |over: Color32, much: f32| {
                for (c, o) in c.iter_mut().zip(over.to_array()) {
                    *c += (o as f32 - *c) * much;
                }
            };
            let line = points.windows(2).map(|w| to_segment(p, w[0], w[1])).fold(f32::MAX, f32::min);
            paint(DIAL_AMBER, cover(line - WAVE_WIDTH / 2.0));
            for (x, top, bottom) in MASTS {
                paint(Color32::WHITE, cover(to_segment(p, (x, top), (x, bottom)) - MAST_WIDTH / 2.0));
            }
            image::Rgba([c[0] as u8, c[1] as u8, c[2] as u8, (cover(outside) * 255.0) as u8])
        })
    }

    fn hex(c: Color32) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    }

    fn shapes(masts: &str, wave_color: &str) -> String {
        let line: Vec<String> = wave().map(|(x, y)| format!("{x:.2},{y:.2}")).collect();
        let mut s = format!(
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{wave_color}\" stroke-width=\"{WAVE_WIDTH}\" stroke-linejoin=\"round\"/>",
            line.join(" ")
        );
        for (x, a, b) in MASTS {
            s += &format!("<path d=\"M{x} {a}V{b}\" stroke=\"{masts}\" stroke-width=\"{MAST_WIDTH}\" stroke-linecap=\"round\"/>");
        }
        s
    }

    /// Run by hand after changing the mark: `cargo test write_brand_files -- --ignored`
    #[test]
    #[ignore = "writes the files in brand/"]
    fn write_brand_files() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("brand");
        let set = dir.join("HAMCraft.iconset");
        std::fs::create_dir_all(&set).unwrap();
        for size in [16, 32, 128, 256, 512] {
            icon(size).save(set.join(format!("icon_{size}x{size}.png"))).unwrap();
            icon(size * 2).save(set.join(format!("icon_{size}x{size}@2x.png"))).unwrap();
        }
        icon(512).save(dir.join("icon-512.png")).unwrap();
        icon(1024).save(dir.join("icon-1024.png")).unwrap();

        let tile = format!("<rect width=\"100\" height=\"100\" rx=\"{TILE_ROUND}\" fill=\"{}\"/>", hex(SIGNAL_BLUE));
        let mark = tile + &shapes("#ffffff", &hex(DIAL_AMBER));
        let svg = |w: u32, body: &str| {
            format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} 100\" role=\"img\"><title>HAMCraft</title>{body}</svg>\n")
        };
        std::fs::write(dir.join("mark.svg"), svg(100, &mark)).unwrap();
        std::fs::write(dir.join("mark-one-colour.svg"), svg(100, &shapes("#15171c", "#15171c"))).unwrap();
        for (file, ink) in [("logo-on-light.svg", "#15171c"), ("logo-on-dark.svg", "#eceef2")] {
            let words = format!(
                "<text x=\"124\" y=\"71\" font-family=\"-apple-system, 'SF Pro Display', 'Segoe UI', Helvetica, Arial, sans-serif\" font-size=\"60\" fill=\"{ink}\"><tspan font-weight=\"700\">HAM</tspan><tspan>Craft</tspan></text>"
            );
            std::fs::write(dir.join(file), svg(410, &(mark.clone() + &words))).unwrap();
        }
    }
}
