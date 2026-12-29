//! Visual identity for ClearVoice Local: palette, installed system fonts and egui styling.
//! Colour tokens follow the purple-first design language read from the original app's CSS
//! (see MECHANICS.md), adapted here to an independent light-first theme with a dark option.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle,
};
use std::fs;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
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
            bg: Color32::from_rgb(0xF4, 0xF4, 0xF7),
            sidebar: Color32::from_rgb(0xFE, 0xFE, 0xFE),
            surface: Color32::from_rgb(0xFE, 0xFE, 0xFE),
            surface2: Color32::from_rgb(0xF6, 0xF6, 0xFA),
            border: Color32::from_rgb(0xE7, 0xE7, 0xEE),
            border_strong: Color32::from_rgb(0xD6, 0xD7, 0xE2),
            text: Color32::from_rgb(0x1C, 0x1F, 0x20),
            muted: Color32::from_rgb(0x6B, 0x71, 0x7B),
            faint: Color32::from_rgb(0x98, 0x9E, 0xA8),
            accent: Color32::from_rgb(0x61, 0x4E, 0xFA),
            accent_hover: Color32::from_rgb(0x55, 0x44, 0xDC),
            accent_pressed: Color32::from_rgb(0x4A, 0x3B, 0xBE),
            accent_soft: Color32::from_rgb(0xF3, 0xF0, 0xFF),
            accent_soft2: Color32::from_rgb(0xE6, 0xE1, 0xFF),
            on_accent: Color32::WHITE,
            success: Color32::from_rgb(0x00, 0x9E, 0x7D),
            success_soft: Color32::from_rgb(0xE4, 0xF5, 0xF1),
            danger: Color32::from_rgb(0xEB, 0x3A, 0x41),
            danger_soft: Color32::from_rgb(0xFD, 0xEC, 0xEC),
            warning: Color32::from_rgb(0xFC, 0xBF, 0x11),
            warning_soft: Color32::from_rgb(0xFF, 0xF6, 0xDC),
            warning_text: Color32::from_rgb(0xA1, 0x6A, 0x00),
            info: Color32::from_rgb(0x03, 0x8C, 0xE2),
            info_soft: Color32::from_rgb(0xE6, 0xF4, 0xFD),
            track: Color32::from_rgb(0xE8, 0xE8, 0xF0),
            wave_bg: Color32::from_rgb(0x1B, 0x16, 0x3A),
            wave_bg2: Color32::from_rgb(0x2C, 0x21, 0x6D),
            wave_mic: Color32::from_rgb(0x9C, 0x8C, 0xFF),
            wave_spk: Color32::from_rgb(0x4E, 0xD9, 0xBC),
            wave_line: Color32::from_rgb(0xCD, 0xC6, 0xFF),
            switch_off: Color32::from_rgb(0xD3, 0xD5, 0xDF),
        }
    }

    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(0x13, 0x14, 0x16),
            sidebar: Color32::from_rgb(0x11, 0x12, 0x13),
            surface: Color32::from_rgb(0x1C, 0x1F, 0x20),
            surface2: Color32::from_rgb(0x24, 0x27, 0x2A),
            border: Color32::from_rgb(0x2C, 0x30, 0x33),
            border_strong: Color32::from_rgb(0x3A, 0x3D, 0x3F),
            text: Color32::from_rgb(0xF1, 0xF2, 0xF4),
            muted: Color32::from_rgb(0x9E, 0xA5, 0xAC),
            faint: Color32::from_rgb(0x70, 0x77, 0x7F),
            accent: Color32::from_rgb(0x70, 0x5E, 0xFF),
            accent_hover: Color32::from_rgb(0x81, 0x70, 0xFF),
            accent_pressed: Color32::from_rgb(0x5B, 0x49, 0xE6),
            accent_soft: Color32::from_rgb(0x27, 0x21, 0x4D),
            accent_soft2: Color32::from_rgb(0x32, 0x2A, 0x63),
            on_accent: Color32::WHITE,
            success: Color32::from_rgb(0x1F, 0xB2, 0x93),
            success_soft: Color32::from_rgb(0x14, 0x33, 0x2C),
            danger: Color32::from_rgb(0xF0, 0x56, 0x5C),
            danger_soft: Color32::from_rgb(0x3A, 0x20, 0x23),
            warning: Color32::from_rgb(0xFC, 0xBF, 0x11),
            warning_soft: Color32::from_rgb(0x39, 0x30, 0x18),
            warning_text: Color32::from_rgb(0xF6, 0xC6, 0x4B),
            info: Color32::from_rgb(0x38, 0xA7, 0xF0),
            info_soft: Color32::from_rgb(0x13, 0x2B, 0x3D),
            track: Color32::from_rgb(0x2D, 0x31, 0x34),
            wave_bg: Color32::from_rgb(0x15, 0x11, 0x2D),
            wave_bg2: Color32::from_rgb(0x25, 0x1D, 0x56),
            wave_mic: Color32::from_rgb(0xA4, 0x95, 0xFF),
            wave_spk: Color32::from_rgb(0x55, 0xDF, 0xC2),
            wave_line: Color32::from_rgb(0xD4, 0xCE, 0xFF),
            switch_off: Color32::from_rgb(0x44, 0x49, 0x4D),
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

/// Registers locally installed Windows system fonts (Segoe UI, Segoe UI Semibold/Bold,
/// Consolas) as the preferred families. Falls back silently to egui's bundled fonts.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let specs: [(&str, &str); 4] = [
        ("cv-regular", "C:\\Windows\\Fonts\\segoeui.ttf"),
        ("cv-semibold", "C:\\Windows\\Fonts\\seguisb.ttf"),
        ("cv-bold", "C:\\Windows\\Fonts\\segoeuib.ttf"),
        ("cv-mono", "C:\\Windows\\Fonts\\consola.ttf"),
    ];
    let mut have = [false; 4];
    for (i, (name, path)) in specs.iter().enumerate() {
        if let Ok(bytes) = fs::read(path) {
            fonts.font_data.insert((*name).to_owned(), FontData::from_owned(bytes));
            have[i] = true;
        }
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
