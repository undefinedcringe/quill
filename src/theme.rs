use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    Theme,
};
use std::sync::Arc;

pub const SERIF: &str = "serif";
pub const SERIF_BOLD: &str = "serif-bold";
pub const SERIF_ITALIC: &str = "serif-italic";
pub const SERIF_BOLD_ITALIC: &str = "serif-bold-italic";
pub const SANS_BOLD: &str = "sans-bold";
pub const MONO_BOLD: &str = "mono-bold";

pub fn named(name: &'static str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(name.into()))
}

pub struct Palette {
    pub page: Color32,
    pub chrome: Color32,
    pub inset: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub wash: Color32,
    pub warn: Color32,
    pub hit: Color32,
    pub hit_current: Color32,
}

const LIGHT: Palette = Palette {
    page: Color32::from_rgb(0xFC, 0xFD, 0xFD),
    chrome: Color32::from_rgb(0xEF, 0xF2, 0xF3),
    inset: Color32::from_rgb(0xF1, 0xF4, 0xF5),
    line: Color32::from_rgb(0xD5, 0xDC, 0xDE),
    text: Color32::from_rgb(0x1B, 0x25, 0x2A),
    muted: Color32::from_rgb(0x59, 0x68, 0x6F),
    accent: Color32::from_rgb(0x0B, 0x62, 0x7C),
    wash: Color32::from_rgb(0xD3, 0xE6, 0xEC),
    warn: Color32::from_rgb(0xA3, 0x3B, 0x1F),
    hit: Color32::from_rgb(0xFB, 0xE8, 0xA6),
    hit_current: Color32::from_rgb(0xF5, 0xBE, 0x4B),
};

const DARK: Palette = Palette {
    page: Color32::from_rgb(0x15, 0x1B, 0x1F),
    chrome: Color32::from_rgb(0x1C, 0x24, 0x29),
    inset: Color32::from_rgb(0x1E, 0x27, 0x2C),
    line: Color32::from_rgb(0x32, 0x3E, 0x45),
    text: Color32::from_rgb(0xD9, 0xE1, 0xE4),
    muted: Color32::from_rgb(0x93, 0xA2, 0xA9),
    accent: Color32::from_rgb(0x6F, 0xC3, 0xDC),
    wash: Color32::from_rgb(0x24, 0x45, 0x52),
    warn: Color32::from_rgb(0xF0, 0x93, 0x73),
    hit: Color32::from_rgb(0x55, 0x49, 0x1C),
    hit_current: Color32::from_rgb(0x8C, 0x65, 0x12),
};

impl Palette {
    pub fn of(ctx: &egui::Context) -> &'static Self {
        match ctx.theme() {
            Theme::Dark => &DARK,
            Theme::Light => &LIGHT,
        }
    }
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    for (theme, p) in [(Theme::Light, &LIGHT), (Theme::Dark, &DARK)] {
        ctx.style_mut_of(theme, |style| {
            style
                .text_styles
                .insert(TextStyle::Body, FontId::proportional(14.0));
            style
                .text_styles
                .insert(TextStyle::Button, FontId::proportional(14.0));
            style
                .text_styles
                .insert(TextStyle::Small, FontId::proportional(12.0));
            style
                .text_styles
                .insert(TextStyle::Heading, named(SANS_BOLD, 20.0));
            style
                .text_styles
                .insert(TextStyle::Monospace, FontId::monospace(14.0));
            style.spacing.button_padding = egui::vec2(8.0, 4.0);
            style.spacing.item_spacing = egui::vec2(6.0, 4.0);

            let v = &mut style.visuals;
            v.panel_fill = p.chrome;
            v.window_fill = p.chrome;
            v.window_stroke = Stroke::new(1.0, p.line);
            v.extreme_bg_color = p.page;
            v.faint_bg_color = p.inset;
            v.hyperlink_color = p.accent;
            v.warn_fg_color = p.warn;
            v.error_fg_color = p.warn;
            v.selection.bg_fill = p.wash;
            v.selection.stroke = Stroke::new(1.0, p.accent);
            v.text_cursor.stroke = Stroke::new(2.0, p.accent);
            let w = &mut v.widgets;
            w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
            w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
            w.inactive.fg_stroke = Stroke::new(1.0, p.text);
            w.inactive.weak_bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_fill = p.line;
            for state in [&mut w.hovered, &mut w.active, &mut w.open] {
                state.weak_bg_fill = p.line;
                state.bg_fill = p.line;
                state.bg_stroke = Stroke::NONE;
                state.fg_stroke = Stroke::new(1.0, p.text);
                state.expansion = 0.0;
            }
            // Keyboard focus is drawn with the active style.
            w.active.bg_stroke = Stroke::new(1.5, p.accent);
            for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                state.corner_radius = CornerRadius::same(5);
            }
        });
    }
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mono_fallback = fonts.families[&FontFamily::Monospace].clone();
    macro_rules! face {
        ($family:expr, $file:literal, $fallback:expr) => {
            fonts.font_data.insert(
                $file.to_owned(),
                Arc::new(FontData::from_static(include_bytes!(concat!(
                    "../assets/fonts/",
                    $file,
                    ".ttf"
                )))),
            );
            let mut stack = vec![$file.to_owned()];
            stack.extend($fallback.iter().cloned());
            fonts.families.insert($family, stack);
        };
    }
    face!(FontFamily::Proportional, "NotoSans-Regular", fallback);
    face!(
        FontFamily::Name(SANS_BOLD.into()),
        "NotoSans-Bold",
        fallback
    );
    face!(
        FontFamily::Name(SERIF.into()),
        "NotoSerif-Regular",
        fallback
    );
    face!(
        FontFamily::Name(SERIF_BOLD.into()),
        "NotoSerif-Bold",
        fallback
    );
    face!(
        FontFamily::Name(SERIF_ITALIC.into()),
        "NotoSerif-Italic",
        fallback
    );
    face!(
        FontFamily::Name(SERIF_BOLD_ITALIC.into()),
        "NotoSerif-BoldItalic",
        fallback
    );
    face!(FontFamily::Monospace, "NotoSansMono-Regular", mono_fallback);
    face!(
        FontFamily::Name(MONO_BOLD.into()),
        "NotoSansMono-Bold",
        mono_fallback
    );
    fonts
}
