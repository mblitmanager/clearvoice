//! Visual identity for AlloPro Écoute: palette, Instrument Sans and egui styling.
//! Colour tokens follow the AlloPro CRM shown by the installed AlloPro Ecoute app
//! (brand blue `#2d6cb0`, slate `#1c2733`, canvas `#f6f7f9`), with a dark option.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle,
};
use std::fs;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub sidebar_text: Color32,
    pub sidebar_muted: Color32,
    pub sidebar_hover: Color32,
    pub sidebar_selected: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub accent_soft: Color32,
    pub accent_soft2: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub warning_text: Color32,
    pub info: Color32,
    pub info_soft: Color32,
    pub track: Color32,
    pub wave_bg: Color32,
    pub wave_bg2: Color32,
    pub wave_mic: Color32,
    pub wave_spk: Color32,
    pub wave_line: Color32,
    pub switch_off: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            bg: Color32::from_rgb(0xF6, 0xF7, 0xF9),
            sidebar: Color32::from_rgb(0x2D, 0x6C, 0xB0),
            sidebar_text: Color32::WHITE,
            sidebar_muted: Color32::from_rgb(0xD6, 0xE6, 0xF6),
            sidebar_hover: Color32::from_rgb(0x1C, 0x4F, 0x86),
            sidebar_selected: Color32::from_rgb(0x1C, 0x4F, 0x86),
            surface: Color32::WHITE,
            surface2: Color32::from_rgb(0xEE, 0xF0, 0xF3),
            border: Color32::from_rgb(0xDD, 0xE2, 0xE8),
            border_strong: Color32::from_rgb(0xB4, 0xBD, 0xC8),
            text: Color32::from_rgb(0x1C, 0x27, 0x33),
            muted: Color32::from_rgb(0x56, 0x60, 0x6E),
            faint: Color32::from_rgb(0x7A, 0x84, 0x91),
            accent: Color32::from_rgb(0x2D, 0x6C, 0xB0),
            accent_hover: Color32::from_rgb(0x1C, 0x4F, 0x86),
            accent_pressed: Color32::from_rgb(0x16, 0x3F, 0x6C),
            accent_soft: Color32::from_rgb(0xDB, 0xE8, 0xF7),
            accent_soft2: Color32::from_rgb(0xC5, 0xD9, 0xF0),
            on_accent: Color32::WHITE,
            success: Color32::from_rgb(0x14, 0x73, 0x39),
            success_soft: Color32::from_rgb(0xD6, 0xF0, 0xDF),
            danger: Color32::from_rgb(0xB4, 0x23, 0x18),
            danger_soft: Color32::from_rgb(0xFC, 0xDC, 0xD8),
            warning: Color32::from_rgb(0xF5, 0x84, 0x1F),
            warning_soft: Color32::from_rgb(0xFD, 0xE9, 0xC8),
            warning_text: Color32::from_rgb(0xA8, 0x4C, 0x08),
            info: Color32::from_rgb(0x1D, 0x5E, 0xA8),
            info_soft: Color32::from_rgb(0xDB, 0xE8, 0xF7),
            track: Color32::from_rgb(0xE9, 0xEC, 0xF0),
            wave_bg: Color32::from_rgb(0x10, 0x15, 0x1B),
            wave_bg2: Color32::from_rgb(0x1C, 0x27, 0x33),
            wave_mic: Color32::from_rgb(0x6F, 0xA3, 0xD9),
            wave_spk: Color32::from_rgb(0x5E, 0xC8, 0xF2),
            wave_line: Color32::from_rgb(0xDB, 0xE8, 0xF7),
            switch_off: Color32::from_rgb(0xB4, 0xBD, 0xC8),
        }
    }

    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(0x14, 0x1B, 0x22),
            sidebar: Color32::from_rgb(0x1C, 0x27, 0x33),
            sidebar_text: Color32::from_rgb(0xF6, 0xF7, 0xF9),
            sidebar_muted: Color32::from_rgb(0xD0, 0xD5, 0xDC),
            sidebar_hover: Color32::from_rgb(0x30, 0x39, 0x44),
            sidebar_selected: Color32::from_rgb(0x33, 0x47, 0x5C),
            surface: Color32::from_rgb(0x1C, 0x27, 0x33),
            surface2: Color32::from_rgb(0x26, 0x31, 0x3C),
            border: Color32::from_rgb(0x3A, 0x45, 0x52),
            border_strong: Color32::from_rgb(0x4F, 0x5B, 0x69),
            text: Color32::from_rgb(0xF6, 0xF7, 0xF9),
            muted: Color32::from_rgb(0xD0, 0xD5, 0xDC),
            faint: Color32::from_rgb(0x9B, 0xA7, 0xB4),
            accent: Color32::from_rgb(0x2D, 0x6C, 0xB0),
            accent_hover: Color32::from_rgb(0x3D, 0x7F, 0xC4),
            accent_pressed: Color32::from_rgb(0x1C, 0x4F, 0x86),
            accent_soft: Color32::from_rgb(0x33, 0x47, 0x5C),
            accent_soft2: Color32::from_rgb(0x3D, 0x55, 0x6E),
            on_accent: Color32::WHITE,
            success: Color32::from_rgb(0x8F, 0xD6, 0xA8),
            success_soft: Color32::from_rgb(0x31, 0x48, 0x3B),
            danger: Color32::from_rgb(0xE0, 0x3E, 0x3E),
            danger_soft: Color32::from_rgb(0x51, 0x3B, 0x3A),
            warning: Color32::from_rgb(0xF5, 0x84, 0x1F),
            warning_soft: Color32::from_rgb(0x51, 0x46, 0x32),
            warning_text: Color32::from_rgb(0xF5, 0xC4, 0x6B),
            info: Color32::from_rgb(0x9C, 0xC3, 0xEE),
            info_soft: Color32::from_rgb(0x33, 0x47, 0x5C),
            track: Color32::from_rgb(0x30, 0x39, 0x44),
            wave_bg: Color32::from_rgb(0x10, 0x15, 0x1B),
            wave_bg2: Color32::from_rgb(0x1C, 0x27, 0x33),
            wave_mic: Color32::from_rgb(0x6F, 0xA3, 0xD9),
            wave_spk: Color32::from_rgb(0x5E, 0xC8, 0xF2),
            wave_line: Color32::from_rgb(0x9C, 0xC3, 0xEE),
            switch_off: Color32::from_rgb(0x4F, 0x5B, 0x69),
        }
    }
}

pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

pub fn semi(text: impl Into<String>, size: f32) -> egui::RichText {
    egui::RichText::new(text)
        .family(FontFamily::Name("Semi".into()))
        .size(size)
}

pub fn mono(text: impl Into<String>, size: f32) -> egui::RichText {
    egui::RichText::new(text)
        .family(FontFamily::Monospace)
        .size(size)
}

/// Registers the bundled Instrument Sans faces used by the AlloPro CRM, plus Consolas
/// for monospace. Falls back silently to egui's bundled fonts.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let bundled: [(&str, &[u8]); 3] = [
        ("cv-regular", include_bytes!("../fonts/InstrumentSans-Regular.ttf")),
        ("cv-semibold", include_bytes!("../fonts/InstrumentSans-Medium.ttf")),
        ("cv-bold", include_bytes!("../fonts/InstrumentSans-SemiBold.ttf")),
    ];
    let mut have = [false; 4];
    for (i, (name, bytes)) in bundled.iter().enumerate() {
        fonts
            .font_data
            .insert((*name).to_owned(), FontData::from_owned((*bytes).to_vec()));
        have[i] = true;
    }
    if let Ok(bytes) = fs::read("C:\\Windows\\Fonts\\consola.ttf") {
        fonts.font_data.insert("cv-mono".to_owned(), FontData::from_owned(bytes));
        have[3] = true;
    }

    let base_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut prop: Vec<String> = Vec::new();
    if have[0] {
        prop.push("cv-regular".to_owned());
    }
    prop.extend(base_prop);
    fonts.families.insert(FontFamily::Proportional, prop.clone());

    let mut semi_family: Vec<String> = Vec::new();
    if have[1] {
        semi_family.push("cv-semibold".to_owned());
    }
    semi_family.extend(prop.clone());
    fonts
        .families
        .insert(FontFamily::Name("Semi".into()), semi_family);

    let mut bold_family: Vec<String> = Vec::new();
    if have[2] {
        bold_family.push("cv-bold".to_owned());
    }
    bold_family.extend(prop.clone());
    fonts
        .families
        .insert(FontFamily::Name("Bold".into()), bold_family);

    if have[3] {
        let base_mono = fonts
            .families
            .get(&FontFamily::Monospace)
            .cloned()
            .unwrap_or_default();
        if !base_mono.iter().any(|n| n == "cv-mono") {
            let mut mono_family = vec!["cv-mono".to_owned()];
            mono_family.extend(base_mono);
            fonts.families.insert(FontFamily::Monospace, mono_family);
        }
    }
    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let pal = if dark { Palette::dark() } else { Palette::light() };
    let mut style = (*ctx.style()).clone();

    style.text_styles.insert(TextStyle::Heading, FontId::new(24.0, FontFamily::Name("Semi".into())));
    style.text_styles.insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(13.0, FontFamily::Name("Semi".into())));
    style.text_styles.insert(TextStyle::Small, FontId::new(11.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace));

    let v = &mut style.visuals;
    v.dark_mode = dark;
    v.override_text_color = Some(pal.text);
    v.window_fill = pal.surface;
    v.window_stroke = Stroke::new(1.0_f32, pal.border);
    v.panel_fill = pal.bg;
    v.extreme_bg_color = pal.surface2;
    v.faint_bg_color = pal.surface2;
    v.code_bg_color = pal.surface2;
    v.hyperlink_color = pal.accent;
    v.warn_fg_color = pal.warning;
    v.error_fg_color = pal.danger;
    v.window_rounding = Rounding::same(16.0);
    v.menu_rounding = Rounding::same(10.0);

    v.selection.bg_fill = pal.accent;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    v.widgets.noninteractive.bg_fill = pal.surface;
    v.widgets.noninteractive.weak_bg_fill = pal.surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text);
    v.widgets.noninteractive.rounding = Rounding::same(10.0);

    v.widgets.inactive.bg_fill = pal.surface2;
    v.widgets.inactive.weak_bg_fill = pal.surface2;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text);
    v.widgets.inactive.rounding = Rounding::same(10.0);

    v.widgets.hovered.bg_fill = pal.accent_soft;
    v.widgets.hovered.weak_bg_fill = pal.accent_soft;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text);
    v.widgets.hovered.rounding = Rounding::same(10.0);

    v.widgets.active.bg_fill = pal.accent_soft2;
    v.widgets.active.weak_bg_fill = pal.accent_soft2;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, pal.text);
    v.widgets.active.rounding = Rounding::same(10.0);

    v.widgets.open.bg_fill = pal.accent_soft;
    v.widgets.open.weak_bg_fill = pal.accent_soft;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, pal.text);
    v.widgets.open.rounding = Rounding::same(10.0);

    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.interact_size = egui::vec2(36.0, 34.0);
    style.spacing.combo_width = 200.0;
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;
    style.spacing.window_margin = egui::Margin::same(18.0);

    ctx.set_style(style);
}
