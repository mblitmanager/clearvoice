//! Hand-painted UI atoms: line icons, buttons, switches, pills, avatars and the audio
//! visualiser. Everything is drawn with egui's painter so the look stays crisp at any DPI
//! and does not depend on an icon font.

use crate::theme::{self, Palette};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, FontFamily, FontId, Pos2, Rect, Response,
    Rounding, Sense, Shape, Stroke, Ui,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Home,
    Notes,
    Spark,
    Settings,
    Mic,
    Speaker,
    Stop,
    Import,
    Send,
    Refresh,
    Check,
    Shield,
    Wave,
    Trash,
    Folder,
    Doc,
    Pause,
    Play,
    Record,
    Lock,
    ArrowRight,
    Close,
    Info,
    Warn,
}

fn arc_points(center: Pos2, rx: f32, ry: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let a = a0 + (a1 - a0) * t;
            pos2(center.x + rx * a.cos(), center.y + ry * a.sin())
        })
        .collect()
}

/// Draws a 24px-grid line icon scaled to `rect`.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let sw = (r * 0.17).clamp(1.25, 2.1);
    let st = Stroke::new(sw, color);
    let p = |x: f32, y: f32| pos2(c.x + x * r, c.y + y * r);
    let poly = |pts: Vec<Pos2>| {
        painter.add(Shape::line(pts, st));
    };
    let closed = |pts: Vec<Pos2>| {
        let mut v = pts.clone();
        if let Some(first) = v.first().copied() {
            v.push(first);
        }
        painter.add(Shape::line(v, st));
    };
    let rrect = |x0: f32, y0: f32, x1: f32, y1: f32, rad: f32| {
        painter.rect_stroke(
            Rect::from_min_max(p(x0, y0), p(x1, y1)),
            Rounding::same(rad * r),
            st,
        );
    };

    match icon {
        Icon::Home => {
            poly(vec![p(-0.78, -0.02), p(0.0, -0.74), p(0.78, -0.02)]);
            poly(vec![
                p(-0.54, -0.08),
                p(-0.54, 0.68),
                p(0.54, 0.68),
                p(0.54, -0.08),
            ]);
            poly(vec![p(-0.16, 0.68), p(-0.16, 0.24), p(0.16, 0.24), p(0.16, 0.68)]);
        }
        Icon::Notes => {
            rrect(-0.56, -0.72, 0.56, 0.72, 0.16);
            painter.line_segment([p(-0.26, -0.32), p(0.28, -0.32)], st);
            painter.line_segment([p(-0.26, 0.0), p(0.28, 0.0)], st);
            painter.line_segment([p(-0.26, 0.32), p(0.1, 0.32)], st);
        }
        Icon::Spark => {
            let pts = vec![
                p(0.0, -0.82),
                p(0.2, -0.2),
                p(0.82, 0.0),
                p(0.2, 0.2),
                p(0.0, 0.82),
                p(-0.2, 0.2),
                p(-0.82, 0.0),
                p(-0.2, -0.2),
                p(0.0, -0.82),
            ];
            painter.add(Shape::line(pts, st));
            painter.circle_filled(p(0.62, -0.62), sw * 0.85, color);
        }
        Icon::Settings => {
            for (y, kx) in [(-0.46, -0.18), (0.0, 0.26), (0.46, -0.32)] {
                painter.line_segment([p(-0.66, y), p(0.66, y)], st);
                painter.circle_filled(p(kx, y), sw * 1.45, color);
            }
        }
        Icon::Mic => {
            rrect(-0.27, -0.76, 0.27, 0.1, 0.27);
            let arc = arc_points(p(0.0, -0.08), r * 0.5, r * 0.5, 0.05, std::f32::consts::PI - 0.05, 10);
            poly(arc);
            painter.line_segment([p(0.0, 0.41), p(0.0, 0.7)], st);
            painter.line_segment([p(-0.26, 0.7), p(0.26, 0.7)], st);
        }
        Icon::Speaker => {
            closed(vec![
                p(-0.72, -0.2),
                p(-0.32, -0.2),
                p(0.06, -0.6),
                p(0.06, 0.6),
                p(-0.32, 0.2),
                p(-0.72, 0.2),
            ]);
            let c = p(-0.02, 0.0);
            poly(arc_points(c, r * 0.42, r * 0.42, -0.85, 0.85, 8));
            poly(arc_points(c, r * 0.68, r * 0.68, -0.8, 0.8, 8));
        }
        Icon::Stop => {
            painter.rect_filled(
                Rect::from_min_max(p(-0.5, -0.5), p(0.5, 0.5)),
                Rounding::same(r * 0.18),
                color,
            );
        }
        Icon::Record => {
            painter.circle_filled(c, r * 0.46, color);
        }
        Icon::Pause => {
            painter.rect_filled(Rect::from_min_max(p(-0.42, -0.52), p(-0.12, 0.52)), Rounding::same(r * 0.1), color);
            painter.rect_filled(Rect::from_min_max(p(0.12, -0.52), p(0.42, 0.52)), Rounding::same(r * 0.1), color);
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![p(-0.36, -0.56), p(0.58, 0.0), p(-0.36, 0.56)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Import => {
            painter.line_segment([p(0.0, -0.66), p(0.0, 0.28)], st);
            poly(vec![p(-0.36, -0.04), p(0.0, 0.32), p(0.36, -0.04)]);
            poly(vec![p(-0.64, 0.38), p(-0.64, 0.68), p(0.64, 0.68), p(0.64, 0.38)]);
        }
        Icon::Send => {
            closed(vec![
                p(-0.72, 0.0),
                p(0.76, -0.62),
                p(0.32, 0.68),
                p(0.06, 0.18),
            ]);
            painter.line_segment([p(0.06, 0.18), p(0.76, -0.62)], st);
        }
        Icon::Refresh => {
            let pts = arc_points(c, r * 0.58, r * 0.58, -1.15, 4.0, 18);
            let end = *pts.last().unwrap_or(&c);
            let start = *pts.first().unwrap_or(&c);
            painter.add(Shape::line(pts, st));
            poly(vec![
                pos2(end.x + r * 0.28, end.y - r * 0.02),
                end,
                pos2(end.x + r * 0.02, end.y - r * 0.3),
            ]);
            let _ = start;
        }
        Icon::Check => {
            poly(vec![p(-0.64, 0.02), p(-0.18, 0.48), p(0.68, -0.5)]);
        }
        Icon::Shield => {
            closed(vec![
                p(0.0, -0.76),
                p(0.62, -0.48),
                p(0.58, 0.1),
                p(0.0, 0.74),
                p(-0.58, 0.1),
                p(-0.62, -0.48),
            ]);
            poly(vec![p(-0.26, 0.0), p(-0.04, 0.22), p(0.3, -0.18)]);
        }
        Icon::Wave => {
            let hs = [0.26, 0.5, 0.72, 0.42, 0.86, 0.58, 0.3];
            for (i, h) in hs.iter().enumerate() {
                let x = -0.66 + i as f32 * 0.22;
                painter.line_segment([p(x, -h), p(x, *h)], Stroke::new(sw * 1.35, color));
            }
        }
        Icon::Trash => {
            painter.line_segment([p(-0.68, -0.42), p(0.68, -0.42)], st);
            poly(vec![p(-0.22, -0.42), p(-0.16, -0.66), p(0.16, -0.66), p(0.22, -0.42)]);
            poly(vec![
                p(-0.5, -0.42),
                p(-0.42, 0.68),
                p(0.42, 0.68),
                p(0.5, -0.42),
            ]);
            painter.line_segment([p(-0.16, -0.14), p(-0.12, 0.42)], st);
            painter.line_segment([p(0.16, -0.14), p(0.12, 0.42)], st);
        }
        Icon::Folder => {
            closed(vec![
                p(-0.72, -0.52),
                p(-0.16, -0.52),
                p(0.0, -0.3),
                p(0.72, -0.3),
                p(0.72, 0.6),
                p(-0.72, 0.6),
            ]);
        }
        Icon::Doc => {
            closed(vec![
                p(-0.56, -0.72),
                p(0.24, -0.72),
                p(0.56, -0.4),
                p(0.56, 0.72),
                p(-0.56, 0.72),
            ]);
            poly(vec![p(0.24, -0.72), p(0.24, -0.4), p(0.56, -0.4)]);
            painter.line_segment([p(-0.28, 0.08), p(0.28, 0.08)], st);
            painter.line_segment([p(-0.28, 0.38), p(0.2, 0.38)], st);
        }
        Icon::Lock => {
            rrect(-0.56, -0.12, 0.56, 0.66, 0.14);
            poly(arc_points(p(0.0, -0.14), r * 0.36, r * 0.4, std::f32::consts::PI, 2.0 * std::f32::consts::PI, 10));
            painter.circle_filled(p(0.0, 0.26), sw * 1.1, color);
        }
        Icon::ArrowRight => {
            painter.line_segment([p(-0.64, 0.0), p(0.6, 0.0)], st);
            poly(vec![p(0.22, -0.4), p(0.62, 0.0), p(0.22, 0.4)]);
        }
        Icon::Close => {
            painter.line_segment([p(-0.55, -0.55), p(0.55, 0.55)], st);
            painter.line_segment([p(0.55, -0.55), p(-0.55, 0.55)], st);
        }
        Icon::Info => {
            painter.circle_stroke(c, r * 0.72, st);
            painter.circle_filled(p(0.0, -0.34), sw * 0.95, color);
            painter.line_segment([p(0.0, -0.06), p(0.0, 0.38)], st);
        }
        Icon::Warn => {
            closed(vec![p(0.0, -0.68), p(0.74, 0.6), p(-0.74, 0.6)]);
            painter.line_segment([p(0.0, -0.22), p(0.0, 0.2)], st);
            painter.circle_filled(p(0.0, 0.4), sw * 0.85, color);
        }
    }
}

pub fn icon_widget(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_icon(ui.painter(), rect, icon, color);
    resp
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Secondary,
    Soft,
    Ghost,
    Danger,
}

/// Text + optional icon button with painted hover/pressed states.
pub fn button(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    enabled: bool,
) -> Response {
    button_ex(ui, pal, label, icon, kind, enabled, 36.0, 13.0)
}

#[allow(clippy::too_many_arguments)]
pub fn button_ex(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    enabled: bool,
    height: f32,
    font_size: f32,
) -> Response {
    let font = FontId::new(font_size, FontFamily::Name("Semi".into()));
    let text_w = ui
        .fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE).size().x)
        .ceil();
    let icon_extra = if icon.is_some() { font_size + 7.0 } else { 0.0 };
    let w = (text_w + icon_extra + 28.0).max(34.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, height), sense);
    let hovered = enabled && resp.hovered();
    let pressed = hovered && ui.input(|i| i.pointer.primary_down());

    let (fill, stroke_c, fg) = match kind {
        BtnKind::Primary => {
            let fill = if !enabled {
                theme::alpha(pal.accent, 95)
            } else if pressed {
                pal.accent_pressed
            } else if hovered {
                pal.accent_hover
            } else {
                pal.accent
            };
            (fill, Color32::TRANSPARENT, pal.on_accent)
        }
        BtnKind::Secondary => {
            let fill = if !enabled {
                pal.surface2
            } else if pressed {
                pal.track
            } else if hovered {
                pal.surface2
            } else {
                pal.surface
            };
            let sc = if hovered { pal.border_strong } else { pal.border };
            (fill, sc, if enabled { pal.text } else { pal.faint })
        }
        BtnKind::Soft => {
            let fill = if pressed {
                pal.accent_soft2
            } else if hovered {
                pal.accent_soft2
            } else {
                pal.accent_soft
            };
            (fill, Color32::TRANSPARENT, if enabled { pal.accent } else { pal.faint })
        }
        BtnKind::Ghost => {
            let fill = if pressed {
                pal.track
            } else if hovered {
                pal.surface2
            } else {
                Color32::TRANSPARENT
            };
            (fill, Color32::TRANSPARENT, if enabled { pal.muted } else { pal.faint })
        }
        BtnKind::Danger => {
            let fill = if pressed {
                pal.danger
            } else if hovered {
                pal.danger_soft
            } else {
                pal.surface
            };
            let fg = if pressed { Color32::WHITE } else { pal.danger };
            let sc = if hovered { pal.danger } else { theme::alpha(pal.danger, 120) };
            (fill, sc, if enabled { fg } else { pal.faint })
        }
    };

    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(10.0), fill);
    if stroke_c != Color32::TRANSPARENT {
        painter.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, stroke_c));
    }
    let total = text_w + icon_extra;
    let start_x = rect.center().x - total * 0.5;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(pos2(start_x + font_size * 0.5, rect.center().y), vec2(font_size + 2.0, font_size + 2.0));
        paint_icon(painter, ir, ic, fg);
        painter.text(
            pos2(start_x + icon_extra, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    } else {
        painter.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Animated toggle switch. Flips `on` when clicked.
pub fn switch(ui: &mut Ui, pal: &Palette, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let painter = ui.painter();
    let track_col = if resp.hovered() {
        theme::mix(pal.switch_off, theme::alpha(pal.accent, 255), t)
    } else {
        theme::mix(pal.switch_off, pal.accent, t)
    };
    let tr = rect.shrink2(vec2(0.0, 1.0));
    painter.rect_filled(tr, Rounding::same(11.0), track_col);
    let knob_x = egui::lerp((tr.left() + 12.0)..=(tr.right() - 12.0), t);
    let knob = pos2(knob_x, tr.center().y);
    painter.circle_filled(knob + vec2(0.0, 1.0), 8.4, Color32::from_black_alpha(34));
    painter.circle_filled(knob, 8.2, Color32::WHITE);
    if resp.hovered() {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Checkbox drawn as a rounded square with a tick when checked.
pub fn checkbox(ui: &mut Ui, pal: &Palette, checked: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    let r = Rect::from_center_size(rect.center(), vec2(17.0, 17.0));
    if *checked {
        ui.painter().rect_filled(r, Rounding::same(5.0), pal.accent);
        paint_icon(ui.painter(), r.shrink(2.5), Icon::Check, pal.on_accent);
    } else {
        ui.painter().rect_filled(r, Rounding::same(5.0), pal.surface);
        let sc = if resp.hovered() { pal.accent } else { pal.border_strong };
        ui.painter().rect_stroke(r, Rounding::same(5.0), Stroke::new(1.2_f32, sc));
    }
    if resp.hovered() {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Rounded label badge, returns its rect.
pub fn pill(ui: &mut Ui, pal: &Palette, text: &str, bg: Color32, fg: Color32) -> Rect {
    let _ = pal;
    let font = FontId::new(10.5, FontFamily::Name("Semi".into()));
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, fg));
    let w = galley.size().x + 16.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(11.0), bg);
    ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5), galley, fg);
    rect
}

/// Badge with a small leading dot.
pub fn dot_pill(ui: &mut Ui, pal: &Palette, text: &str, bg: Color32, fg: Color32, dot: Color32) -> Rect {
    let _ = pal;
    let font = FontId::new(10.5, FontFamily::Name("Semi".into()));
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, fg));
    let w = galley.size().x + 30.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(11.0), bg);
    ui.painter().circle_filled(pos2(rect.left() + 11.0, rect.center().y), 3.0, dot);
    ui.painter().galley(pos2(rect.left() + 19.0, rect.center().y - galley.size().y * 0.5), galley, fg);
    rect
}

/// Circular initials avatar.
pub fn avatar(ui: &mut Ui, text: &str, bg: Color32, fg: Color32, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size * 0.5, bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::new(size * 0.36, FontFamily::Name("Semi".into())),
        fg,
    );
    resp
}

pub fn initials(name: &str) -> String {
    let mut out = String::new();
    for part in name.split(|c: char| c == ' ' || c == '-' || c == '_') {
        if let Some(ch) = part.chars().find(|c| c.is_alphanumeric()) {
            if out.chars().count() < 2 {
                out.extend(ch.to_uppercase());
            }
        }
    }
    if out.is_empty() {
        "?".into()
    } else {
        out
    }
}

/// Deterministic avatar tint from a name.
pub fn avatar_tint(pal: &Palette, name: &str, dark: bool) -> (Color32, Color32) {
    let seed: u32 = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let palette: [(Color32, Color32); 5] = if dark {
        [
            (Color32::from_rgb(0x38, 0x2E, 0x82), Color32::from_rgb(0xC9, 0xC0, 0xFF)),
            (Color32::from_rgb(0x15, 0x44, 0x3D), Color32::from_rgb(0x8F, 0xE6, 0xD3)),
            (Color32::from_rgb(0x4A, 0x33, 0x14), Color32::from_rgb(0xFF, 0xD1, 0x7A)),
            (Color32::from_rgb(0x14, 0x3A, 0x59), Color32::from_rgb(0x9C, 0xD8, 0xFF)),
            (Color32::from_rgb(0x4B, 0x22, 0x2B), Color32::from_rgb(0xFF, 0xAE, 0xB4)),
        ]
    } else {
        [
            (Color32::from_rgb(0xEA, 0xE4, 0xFF), Color32::from_rgb(0x4C, 0x3A, 0xD6)),
            (Color32::from_rgb(0xD9, 0xF3, 0xEC), Color32::from_rgb(0x00, 0x7D, 0x63)),
            (Color32::from_rgb(0xFD, 0xEF, 0xCF), Color32::from_rgb(0x96, 0x60, 0x00)),
            (Color32::from_rgb(0xDC, 0xEE, 0xFB), Color32::from_rgb(0x01, 0x6C, 0xB0)),
            (Color32::from_rgb(0xFB, 0xE3, 0xE4), Color32::from_rgb(0xB9, 0x2A, 0x32)),
        ]
    };
    let _ = pal;
    palette[(seed as usize) % palette.len()]
}

pub fn divider(ui: &mut Ui, pal: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::ZERO, pal.border);
}

/// Rounded icon tile (used in stat cards, feature rows and the logo).
pub fn icon_tile(ui: &mut Ui, icon: Icon, size: f32, bg: Color32, fg: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(size * 0.3), bg);
    let ir = Rect::from_center_size(rect.center(), vec2(size * 0.56, size * 0.56));
    paint_icon(ui.painter(), ir, icon, fg);
    resp
}

/// The dark, glowing audio visualiser shown in the Noise Cancellation hero card.
#[allow(clippy::too_many_arguments)]
pub fn paint_visualizer(
    ui: &mut Ui,
    pal: &Palette,
    rect: Rect,
    t: f32,
    active: bool,
    mic_rms: f32,
    noise_removed: u8,
    footer_left: &str,
) {
    let painter = ui.painter_at(rect);
    let rounding = Rounding::same(16.0);
    painter.rect_filled(rect, rounding, pal.wave_bg);

    // Soft colour clouds for depth.
    painter.circle_filled(
        pos2(rect.left() + rect.width() * 0.16, rect.top() + rect.height() * 0.2),
        rect.height() * 0.85,
        theme::alpha(pal.accent, 46),
    );
    painter.circle_filled(
        pos2(rect.left() + rect.width() * 0.84, rect.bottom() - rect.height() * 0.1),
        rect.height() * 0.75,
        theme::alpha(pal.wave_spk, 24),
    );
    painter.circle_filled(
        pos2(rect.left() + rect.width() * 0.5, rect.bottom()),
        rect.height() * 0.6,
        theme::alpha(pal.wave_mic, 18),
    );

    // Gradient core (bands inset so the outer corners stay rounded).
    let inner = rect.shrink2(vec2(10.0, 10.0));
    let bands = 28;
    for i in 0..bands {
        let f0 = i as f32 / bands as f32;
        let f1 = (i + 1) as f32 / bands as f32;
        let col = theme::mix(pal.wave_bg, pal.wave_bg2, f0 * 0.9 + 0.08 * (t * 0.4).sin().abs());
        let b = Rect::from_min_max(
            pos2(inner.left(), inner.top() + inner.height() * f0),
            pos2(inner.right(), inner.top() + inner.height() * f1 + 0.5),
        );
        painter.rect_filled(b, Rounding::ZERO, col);
    }

    // Subtle grid.
    for k in 1..4 {
        let y = rect.top() + rect.height() * k as f32 / 4.0;
        painter.line_segment(
            [pos2(rect.left() + 16.0, y), pos2(rect.right() - 16.0, y)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(9)),
        );
    }

    // Waveform bars.
    let pad_x = 24.0;
    let usable = (rect.width() - pad_x * 2.0).max(40.0);
    let n = ((usable / 9.2).floor() as usize).max(12);
    let step = usable / (n as f32 - 1.0);
    let mid_y = rect.center().y + 2.0;
    let half_max = rect.height() * 0.28;
    for i in 0..n {
        let u = i as f32 / (n as f32 - 1.0); // 0..1
        let centered = u * 2.0 - 1.0; // -1..1
        let envelope = (1.0 - centered * centered).max(0.0).powf(0.55);
        let fi = i as f32;
        let mut amp = if active { 0.18 } else { 0.045 };
        // Two travelling wave packets + high-frequency shimmer.
        let p1 = (t * 2.2 + fi * 0.33).sin();
        let p2 = (t * 3.7 - fi * 0.21 + 1.3).cos();
        let p3 = (fi * 0.9 + t * 5.1).sin();
        let speech = (p1 * 0.5 + 0.5) * (p2.abs() * 0.7 + 0.3);
        amp += if active {
            (0.12 + mic_rms * 0.55) * speech + 0.10 * (p3.abs()) * (t * 1.7 + fi * 0.11).sin().abs()
        } else {
            0.0
        };
        // Gentle beat so the bar field breathes with the bar index.
        let ripple = ((t * 1.3 + u * 6.0).sin() * 0.5 + 0.5) * 0.08;
        amp = (amp + if active { ripple } else { 0.0 }) * envelope;
        let h = (amp * half_max * 2.0).clamp(2.5, rect.height() * 0.62);
        let x = rect.left() + pad_x + i as f32 * step;
        let bar = Rect::from_min_max(pos2(x - 1.7, mid_y - h * 0.5), pos2(x + 1.7, mid_y + h * 0.5));
        let mix_t = (0.25 + 0.55 * ((centered + 1.0) * 0.5) + 0.12 * p1).clamp(0.0, 1.0);
        let base = theme::mix(pal.wave_mic, pal.wave_spk, mix_t);
        let glow = theme::alpha(base, if active { 60 } else { 26 });
        painter.rect_filled(bar.expand2(vec2(1.6, 1.0)), Rounding::same(3.0), glow);
        painter.rect_filled(bar, Rounding::same(1.8), theme::alpha(base, if active { 240 } else { 130 }));
    }

    // Labels.
    let fg = Color32::from_white_alpha(235);
    let soft = theme::alpha(pal.wave_line, 170);
    let small = FontId::new(10.5, FontFamily::Name("Semi".into()));
    let left_top = pos2(rect.left() + 18.0, rect.top() + 16.0);
    if active {
        let pulse = 0.55 + 0.45 * (t * 4.0).sin().abs();
        painter.circle_filled(pos2(left_top.x + 4.0, left_top.y + 1.0), 3.2, theme::alpha(pal.wave_spk, (200.0 * pulse + 55.0) as u8));
    } else {
        painter.circle_filled(pos2(left_top.x + 4.0, left_top.y + 1.0), 3.2, Color32::from_white_alpha(90));
    }
    painter.text(
        pos2(left_top.x + 14.0, left_top.y),
        Align2::LEFT_CENTER,
        if active { "EN DIRECT · AUDIO LOCAL" } else { "PROTECTION EN PAUSE" },
        small.clone(),
        fg,
    );
    painter.text(
        pos2(rect.right() - 18.0, left_top.y),
        Align2::RIGHT_CENTER,
        "DSP LOCAL",
        FontId::new(10.0, FontFamily::Name("Semi".into())),
        Color32::from_white_alpha(135),
    );
    let bottom_y = rect.bottom() - 16.0;
    painter.text(
        pos2(rect.left() + 18.0, bottom_y),
        Align2::LEFT_CENTER,
        footer_left,
        small.clone(),
        soft,
    );
    let status = if active {
        format!("{}% de bruit retiré", noise_removed)
    } else {
        "Boucliers désactivés".to_string()
    };
    let status_galley = painter.layout_no_wrap(status, small, fg);
    let sw = status_galley.size().x;
    let pill_rect = Rect::from_min_max(
        pos2(rect.right() - 18.0 - sw - 16.0, bottom_y - 10.0),
        pos2(rect.right() - 18.0, bottom_y + 10.0),
    );
    painter.rect_filled(pill_rect, Rounding::same(10.0), Color32::from_white_alpha(18));
    painter.galley(pos2(pill_rect.left() + 8.0, bottom_y - status_galley.size().y * 0.5), status_galley, fg);
}

/// Small multi-colour logo mark: rounded purple square with a white voice wave.
pub fn paint_logo(painter: &egui::Painter, rect: Rect, radius: f32) {
    let accent = Color32::from_rgb(0x61, 0x4E, 0xFA);
    painter.rect_filled(rect, Rounding::same(radius), accent);
    // Soft sheen kept fully inside the rounded tile so it never spills outside in dark mode.
    painter.circle_filled(
        pos2(rect.left() + rect.width() * 0.34, rect.top() + rect.height() * 0.3),
        rect.width() * 0.3,
        Color32::from_white_alpha(18),
    );
    let hs = [0.22, 0.42, 0.72, 0.5, 0.86, 0.48, 0.26];
    let w = rect.width();
    let c = rect.center();
    for (i, h) in hs.iter().enumerate() {
        let x = c.x - w * 0.27 + i as f32 * w * 0.09;
        let hh = w * 0.28 * h;
        painter.line_segment(
            [pos2(x, c.y - hh * 0.5), pos2(x, c.y + hh * 0.5)],
            Stroke::new((w * 0.075).max(2.0), Color32::WHITE),
        );
    }
}
