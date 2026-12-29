use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};

pub const BACKGROUND: Color32 = Color32::from_rgb(0x0f, 0x10, 0x14);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0a, 0x0b, 0x0e);
pub const SURFACE: Color32 = Color32::from_rgb(0x19, 0x1b, 0x21);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0x23, 0x26, 0x2e);
pub const OUTLINE: Color32 = Color32::from_rgb(0x2a, 0x2d, 0x36);
pub const TEXT: Color32 = Color32::from_rgb(0xf3, 0xf4, 0xf6);
pub const WEAK: Color32 = Color32::from_rgb(0x9d, 0xa1, 0xad);
pub const FAINT: Color32 = Color32::from_rgb(0x6b, 0x6f, 0x7b);
pub const ACCENT: Color32 = Color32::from_rgb(0xbe, 0xf2, 0x4a);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x15, 0x1a, 0x08);
pub const GOOD: Color32 = Color32::from_rgb(0xbe, 0xf2, 0x4a);
pub const RECORDING: Color32 = Color32::from_rgb(0xff, 0x5a, 0x52);
pub const WARNING: Color32 = Color32::from_rgb(0xf2, 0xc1, 0x4a);
pub const DANGER: Color32 = Color32::from_rgb(0xe5, 0x48, 0x4d);

/// Glyphs of the icon font that ships with Windows.
pub mod icon {
    pub const CLIPS: char = '\u{E8B2}';
    pub const CAPTURE: char = '\u{E7FC}';
    pub const SETTINGS: char = '\u{E713}';
    pub const ADD: char = '\u{E710}';
    pub const FOLDER: char = '\u{E838}';
    pub const PLAY: char = '\u{E768}';
    pub const PAUSE: char = '\u{E769}';
    pub const CHECK: char = '\u{E73E}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const MAXIMIZE: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const RECORD: char = '\u{E7C8}';
    pub const STOP: char = '\u{E71A}';
    pub const IMAGE: char = '\u{E714}';
    pub const BACK: char = '\u{E72B}';
    pub const COPY: char = '\u{E8C8}';
    pub const CUT: char = '\u{E8C6}';
    pub const DELETE: char = '\u{E74D}';
    pub const EDIT: char = '\u{E70F}';
    pub const VOLUME: char = '\u{E767}';
    pub const MUTE: char = '\u{E74F}';
    pub const SAVE: char = '\u{E74E}';
    pub const WARNING: char = '\u{E7BA}';
}

pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn apply(ctx: &egui::Context) {
    let folder = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut fonts = FontDefinitions::default();
    let mut load = |name: &str, files: &[&str]| {
        let bytes = files.iter().find_map(|f| std::fs::read(format!("{folder}\\Fonts\\{f}")).ok());
        if let Some(bytes) = bytes {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
        }
        fonts.font_data.contains_key(name).then(|| name.to_owned())
    };
    let regular = load("regular", &["segoeui.ttf"]);
    let semibold = load("semibold", &["seguisb.ttf", "segoeuib.ttf"]);
    let symbols = load("symbols", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    // Games from anywhere.
    let asian = [load("chinese", &["msyh.ttc", "simsun.ttc"]), load("korean", &["malgun.ttf"])];

    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let chain = |first: &[&Option<String>]| -> Vec<String> {
        first.iter().filter_map(|f| (*f).clone()).chain(asian.iter().flatten().cloned()).chain(fallback.clone()).collect()
    };
    let families = [
        (FontFamily::Proportional, chain(&[&regular])),
        (FontFamily::Name("bold".into()), chain(&[&semibold, &regular])),
        (FontFamily::Name("icons".into()), chain(&[&symbols])),
    ];
    fonts.families.extend(families);
    ctx.set_fonts(fonts);

    ctx.global_style_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, bold(24.0)),
            (TextStyle::Body, text(14.0)),
            (TextStyle::Button, text(14.0)),
            (TextStyle::Small, text(12.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.scroll = egui::style::ScrollStyle::thin();
        style.interaction.tooltip_delay = 0.0;
        style.interaction.show_tooltips_only_when_still = false;
        style.interaction.selectable_labels = false;

        let mut visuals = Visuals::dark();
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = SURFACE;
        visuals.window_stroke = Stroke::new(1.0, OUTLINE);
        visuals.window_corner_radius = CornerRadius::same(16);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.extreme_bg_color = SURFACE;
        visuals.override_text_color = Some(TEXT);
        visuals.selection.bg_fill = ACCENT.gamma_multiply(0.30);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        for widget in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active] {
            widget.corner_radius = CornerRadius::same(8);
            widget.bg_stroke = Stroke::NONE;
        }
        visuals.widgets.inactive.weak_bg_fill = SURFACE;
        visuals.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
        style.visuals = visuals;
    });
}
