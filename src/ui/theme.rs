//! Light and dark colours, and which of them the person wants.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The two brand colours; the same in light and dark.
pub const SIGNAL_BLUE: Color32 = rgb(0x3b66f0);
pub const DIAL_AMBER: Color32 = rgb(0xffb84d);

pub struct Palette {
    /// Links, icons and outlines of what is chosen.
    pub accent: Color32,
    /// Behind the white text of main buttons.
    pub fill: Color32,
    pub fill_over: Color32,
    pub accent_soft: Color32,
    pub page: Color32,
    pub side: Color32,
    pub side_over: Color32,
    pub card: Color32,
    /// Buttons and boxes to type in.
    pub field: Color32,
    pub field_over: Color32,
    pub stripe: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub edge: Color32,
    pub edge_over: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub good: Color32,
}

static LIGHT: Palette = Palette {
    accent: SIGNAL_BLUE,
    fill: SIGNAL_BLUE,
    fill_over: rgb(0x2c52cf),
    accent_soft: rgb(0xe8eeff),
    page: rgb(0xfafafb),
    side: rgb(0xf1f2f5),
    side_over: rgb(0xe6e8ed),
    card: rgb(0xffffff),
    field: rgb(0xffffff),
    field_over: rgb(0xf3f5f8),
    stripe: rgb(0xfafafc),
    text: rgb(0x15171c),
    muted: rgb(0x626772),
    line: rgb(0xe3e5ea),
    edge: rgb(0xcfd3da),
    edge_over: rgb(0xa9b0bc),
    warn: rgb(0xa85f06),
    bad: rgb(0xc4312b),
    good: rgb(0x1f804c),
};

static DARK: Palette = Palette {
    accent: rgb(0x8ea9ff),
    fill: SIGNAL_BLUE,
    fill_over: rgb(0x2c52cf),
    accent_soft: rgb(0x26335f),
    page: rgb(0x15171c),
    side: rgb(0x0f1115),
    side_over: rgb(0x1a1d23),
    card: rgb(0x1d2027),
    field: rgb(0x252932),
    field_over: rgb(0x2e333e),
    stripe: rgb(0x21252d),
    text: rgb(0xeceef2),
    muted: rgb(0xa0a7b4),
    line: rgb(0x2e323b),
    edge: rgb(0x434956),
    edge_over: rgb(0x5f6777),
    warn: rgb(0xf2b65c),
    bad: rgb(0xff8a82),
    good: rgb(0x62d093),
};

static IS_DARK: AtomicBool = AtomicBool::new(false);

/// The colours in use now.
pub fn pal() -> &'static Palette {
    if IS_DARK.load(Ordering::Relaxed) { &DARK } else { &LIGHT }
}

/// Called before each drawing: the computer may have switched meanwhile.
pub fn follow(ctx: &egui::Context) {
    IS_DARK.store(ctx.theme() == egui::Theme::Dark, Ordering::Relaxed);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    Auto,
    Light,
    Dark,
}

impl Look {
    pub const ALL: [(Look, &'static str, &'static str); 3] = [
        (Look::Auto, "Auto", "Follow this computer's light or dark setting"),
        (Look::Light, "Light", "Always light"),
        (Look::Dark, "Dark", "Always dark"),
    ];

    pub fn named(name: &str) -> Look {
        Self::ALL.iter().find(|l| l.1.eq_ignore_ascii_case(name)).map_or(Look::Auto, |l| l.0)
    }

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|l| l.0 == self).map_or("Auto", |l| l.1)
    }

    pub fn apply(self, ctx: &egui::Context) {
        ctx.set_theme(match self {
            Look::Auto => egui::ThemePreference::System,
            Look::Light => egui::ThemePreference::Light,
            Look::Dark => egui::ThemePreference::Dark,
        });
    }
}

pub fn install(ctx: &egui::Context) {
    ctx.set_visuals_of(egui::Theme::Light, visuals(&LIGHT, egui::Visuals::light()));
    ctx.set_visuals_of(egui::Theme::Dark, visuals(&DARK, egui::Visuals::dark()));
}

fn visuals(c: &Palette, mut v: egui::Visuals) -> egui::Visuals {
    let stroke = |color| egui::Stroke::new(1.0, color);
    v.panel_fill = c.page;
    v.window_fill = c.card;
    v.window_corner_radius = egui::CornerRadius::same(14);
    v.window_stroke = stroke(c.line);
    v.menu_corner_radius = egui::CornerRadius::same(10);
    v.extreme_bg_color = c.field;
    v.faint_bg_color = c.stripe;
    v.override_text_color = Some(c.text);
    v.selection.bg_fill = c.accent_soft;
    v.selection.stroke = stroke(c.accent);
    v.hyperlink_color = c.accent;
    let w = &mut v.widgets;
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = egui::CornerRadius::same(8);
        s.expansion = 0.0;
    }
    w.noninteractive.bg_stroke = stroke(c.line);
    w.inactive.bg_stroke = stroke(c.edge);
    w.inactive.bg_fill = c.field;
    w.inactive.weak_bg_fill = c.field;
    w.hovered.bg_stroke = stroke(c.edge_over);
    w.hovered.weak_bg_fill = c.field_over;
    w.hovered.bg_fill = c.field_over;
    w.active.bg_stroke = stroke(c.accent);
    w.active.bg_fill = c.accent_soft;
    w.active.weak_bg_fill = c.accent_soft;
    w.open.bg_stroke = stroke(c.accent);
    w.open.weak_bg_fill = c.field;
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let part = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b()) + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    /// 4.5 to 1 is the usual minimum for comfortable reading.
    #[test]
    fn words_are_readable_in_both() {
        for c in [&LIGHT, &DARK] {
            assert!(contrast(Color32::WHITE, c.fill) >= 4.5);
            assert!(contrast(c.muted, c.line) >= 4.5, "switched-off main button");
            for ink in [c.text, c.muted, c.accent, c.warn, c.bad, c.good] {
                for behind in [c.page, c.card, c.stripe] {
                    let got = contrast(ink, behind);
                    assert!(got >= 4.5, "{ink:?} on {behind:?}: {got}");
                }
            }
            for behind in [c.side, c.side_over, c.field, c.field_over] {
                assert!(contrast(c.text, behind) >= 4.5 && contrast(c.muted, c.side) >= 4.5);
            }
        }
    }

    #[test]
    fn names() {
        for (look, name, _) in Look::ALL {
            assert_eq!(Look::named(name), look);
            assert_eq!(look.name(), name);
        }
        assert_eq!(Look::named("?"), Look::Auto);
    }
}
