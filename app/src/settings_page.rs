//! Settings page: appearance, audio, note taking, local AI (OpenAI-compatible API), storage and about.

use crate::app::{text_input, ClearVoiceApp, OllamaStatus};
use crate::assistant::segmented;
use crate::model::{self, Settings};
use crate::theme::{self, Palette};
use crate::widgets::{self, BtnKind, Icon};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontFamily, FontId, Frame, Layout,
    Margin, Response, Rounding, ScrollArea, Sense, Stroke, Ui,
};

#[derive(Default)]
struct SettingsActions {
    persist: bool,
    refresh_ollama: bool,
    open_folder: bool,
    reset_clicked: bool,
    toggle_noise: bool,
    refresh_devices: bool,
}

impl ClearVoiceApp {
    pub(crate) fn settings_page(&mut self, ui: &mut Ui, pal: &Palette) {
        let mut s = self.settings.clone();
        let mut act = SettingsActions::default();

        // ---------- Header ----------
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(theme::semi("Réglages", 24.0).color(pal.text));
                ui.label(
                    theme::semi(
                        "Ajustez l'audio, les notes de réunion et votre IA locale. Les modifications sont enregistrées sur cet appareil.",
                        12.5,
                    )
                    .color(pal.muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::dot_pill(
                    ui,
                    pal,
                    "Enregistré automatiquement",
                    pal.success_soft,
                    if self.dark { pal.success } else { Color32::from_rgb(0x00, 0x7D, 0x63) },
                    pal.success,
                );
            });
        });

        ui.add_space(10.0);

        let avail_h = ui.available_height();
        let mic_opts = self.mic_devices.clone();
        let spk_opts = self.spk_devices.clone();
        let call_opts = self.call_devices.clone();
        let route_hint = self.route_hint();
        let status = self.ollama_status.clone();
        let models = self.ollama_models().to_vec();
        let confirm_reset = self.confirm_reset;
        let path = model::display_state_path();
        let noise_running = self.noise_running();
        let noise_stats = self.noise_stats();
        let noise_error = self.noise_error.clone();

        ScrollArea::vertical()
            .id_salt("cv_settings_scroll")
            .max_height(avail_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.columns(2, |cols| {
                    cols[0].set_width((cols[0].available_width() - 6.0).max(100.0));
                    cols[1].set_width((cols[1].available_width() - 6.0).max(100.0));
                    // Row 1: Appearance | Audio
                    ui_scope(&mut cols[0], |ui| appearance_card(ui, pal, &mut s, &mut act));
                    ui_scope(&mut cols[1], |ui| {
                        audio_card(
                            ui,
                            pal,
                            &mut s,
                            &mic_opts,
                            &spk_opts,
                            &call_opts,
                            &route_hint,
                            &mut act,
                            noise_running,
                            &noise_stats,
                            noise_error.as_deref(),
                        )
                    });
                    cols[0].add_space(6.0);
                    cols[1].add_space(6.0);
                    // Row 2: Notes | Local AI
                    ui_scope(&mut cols[0], |ui| notes_card(ui, pal, &mut s, &mut act));
                    ui_scope(&mut cols[1], |ui| {
                        local_ai_card(ui, pal, &mut s, &status, &models, &mut act);
                    });
                    cols[0].add_space(6.0);
                    cols[1].add_space(6.0);
                    // Row 3: Storage | About
                    ui_scope(&mut cols[0], |ui| storage_card(ui, pal, &path, confirm_reset, &mut act));
                    ui_scope(&mut cols[1], |ui| about_card(ui, pal));
                    cols[0].add_space(4.0);
                    cols[1].add_space(4.0);
                });
            });

        if s != self.settings {
            self.settings = s;
            act.persist = true;
        }
        if act.persist {
            self.persist();
            ui.ctx().request_repaint();
        }
        if act.refresh_ollama {
            self.persist();
            self.refresh_ollama();
            self.toast("Vérification de l'API en boucle locale…");
        }
        if act.open_folder {
            let dir = model::data_dir();
            let _ = std::fs::create_dir_all(&dir);
            self.persist();
            #[cfg(target_os = "windows")]
            {
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
            }
            self.toast("Dossier de données local ouvert");
        }
        if act.refresh_devices {
            self.audio.refresh();
            self.toast("Actualisation des périphériques audio…");
        }
        if act.toggle_noise {
            self.toggle_noise_engine();
            ui.ctx().request_repaint();
        }
        if act.reset_clicked {
            if confirm_reset {
                self.confirm_reset = false;
                self.reset_local_data();
            } else {
                self.confirm_reset = true;
                self.toast("Cliquez à nouveau sur Réinitialiser pour confirmer");
                ui.ctx().request_repaint();
            }
        }
    }
}

fn ui_scope(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn card<R>(ui: &mut Ui, pal: &Palette, icon: Icon, title: &str, subtitle: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::none()
        .fill(pal.surface)
        .rounding(Rounding::same(16.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::same(15.0))
        .show(ui, |ui| {
            let w = ui.available_width();
            ui.set_width(w);
            ui.horizontal(|ui| {
                widgets::icon_tile(ui, icon, 32.0, pal.accent_soft, pal.accent);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(theme::semi(title, 14.0).color(pal.text));
                    ui.label(theme::semi(subtitle, 10.8).color(pal.muted));
                });
            });
            ui.add_space(10.0);
            add(ui)
        })
        .inner
}

fn setting_switch_row(ui: &mut Ui, pal: &Palette, title: &str, desc: &str, value: &mut bool, act: &mut SettingsActions) {
    ui.horizontal(|ui| {
        let text_w = (ui.available_width() - 56.0).max(100.0);
        ui.allocate_ui_with_layout(vec2(text_w, 38.0), Layout::top_down(Align::LEFT), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(theme::semi(title, 12.2).color(pal.text));
            ui.add(egui::Label::new(theme::semi(desc, 10.5).color(pal.muted)).wrap());
        });
        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
            if widgets::switch(ui, pal, value).changed() {
                act.persist = true;
            }
        });
    });
}

// ---------------------------------------------------------------------------
// Appearance
// ---------------------------------------------------------------------------

fn appearance_card(ui: &mut Ui, pal: &Palette, s: &mut Settings, act: &mut SettingsActions) {
    card(ui, pal, Icon::Home, "Apparence", "Un espace de travail sobre, en thème clair ou sombre.", |ui| {
        let gap = 10.0;
        let tw = (ui.available_width() - gap) * 0.5;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if theme_tile(ui, pal, tw, "Clair", false, s.theme == "light").clicked() {
                s.theme = "light".into();
                act.persist = true;
            }
            if theme_tile(ui, pal, tw, "Sombre", true, s.theme == "dark").clicked() {
                s.theme = "dark".into();
                act.persist = true;
            }
        });
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                theme::semi(
                    "Le thème clair est utilisé par défaut. Le mode sombre adopte des tons neutres plus profonds pour les pièces peu éclairées.",
                    10.8,
                )
                .color(pal.muted),
            )
            .wrap(),
        );
    });
}

fn theme_tile(ui: &mut Ui, pal: &Palette, w: f32, label: &str, dark_preview: bool, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 88.0), Sense::click());
    let hovered = resp.hovered();
    let p = ui.painter();
    p.rect_filled(
        rect,
        Rounding::same(12.0),
        if selected { pal.accent_soft } else if hovered { pal.surface2 } else { pal.surface },
    );
    p.rect_stroke(
        rect,
        Rounding::same(12.0),
        Stroke::new(if selected { 1.6_f32 } else { 1.0_f32 }, if selected { pal.accent } else { pal.border }),
    );

    // Mini window preview.
    let prev = egui::Rect::from_min_size(pos2(rect.left() + 9.0, rect.top() + 9.0), vec2(w - 18.0, 44.0));
    let (pbg, psurf, pline, psoft) = if dark_preview {
        (
            Color32::from_rgb(0x14, 0x1B, 0x22),
            Color32::from_rgb(0x1C, 0x27, 0x33),
            Color32::from_rgb(0x3A, 0x45, 0x52),
            Color32::from_rgb(0x2D, 0x6C, 0xB0),
        )
    } else {
        (
            Color32::from_rgb(0xF6, 0xF7, 0xF9),
            Color32::from_rgb(0xFF, 0xFF, 0xFF),
            Color32::from_rgb(0xDD, 0xE2, 0xE8),
            Color32::from_rgb(0x2D, 0x6C, 0xB0),
        )
    };
    p.rect_filled(prev, Rounding::same(7.0), pbg);
    p.rect_stroke(prev, Rounding::same(7.0), Stroke::new(1.0_f32, pline));
    let side = egui::Rect::from_min_size(prev.min + vec2(1.0, 1.0), vec2(prev.width() * 0.24, prev.height() - 2.0));
    p.rect_filled(side, Rounding::same(6.0), psurf);
    // Sidebar dots.
    for i in 0..3 {
        let y = prev.top() + 10.0 + i as f32 * 8.0;
        p.rect_filled(
            egui::Rect::from_min_size(pos2(side.left() + 6.0, y), vec2(side.width() - 12.0, 3.5)),
            Rounding::same(1.75),
            if i == 0 { psoft } else { pline },
        );
    }
    // Hero mini card + waveform.
    let cx = prev.left() + prev.width() * 0.24 + 8.0;
    let hero = egui::Rect::from_min_size(pos2(cx, prev.top() + 8.0), vec2(prev.right() - cx - 8.0, 13.0));
    p.rect_filled(hero, Rounding::same(4.0), if dark_preview { Color32::from_rgb(0x25, 0x1F, 0x49) } else { Color32::from_rgb(0xE7, 0xE2, 0xFF) });
    for i in 0..6 {
        let bx = hero.left() + 7.0 + i as f32 * 5.0;
        let hh = 3.0 + ((i * 7 + 3) % 5) as f32;
        p.line_segment([pos2(bx, hero.center().y - hh * 0.5), pos2(bx, hero.center().y + hh * 0.5)], Stroke::new(1.6_f32, psoft));
    }
    for i in 0..2 {
        let y = prev.top() + 27.0 + i as f32 * 7.0;
        p.rect_filled(egui::Rect::from_min_size(pos2(cx, y), vec2((prev.right() - cx - 8.0) * if i == 0 { 0.8 } else { 0.55 }, 3.2)), Rounding::same(1.6), pline);
    }

    p.text(
        pos2(rect.left() + 12.0, rect.bottom() - 16.0),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.5, FontFamily::Name("Semi".into())),
        if selected { pal.accent } else { pal.text },
    );
    // Radio indicator.
    let rc = pos2(rect.right() - 19.0, rect.bottom() - 16.0);
    p.circle_stroke(rc, 6.5, Stroke::new(1.5_f32, if selected { pal.accent } else { pal.border_strong }));
    if selected {
        p.circle_filled(rc, 3.4, pal.accent);
    }
    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

// ---------------------------------------------------------------------------
// Audio
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn audio_card(
    ui: &mut Ui,
    pal: &Palette,
    s: &mut Settings,
    mic_opts: &[String],
    spk_opts: &[String],
    call_opts: &[String],
    route_hint: &str,
    act: &mut SettingsActions,
    noise_running: bool,
    noise_stats: &crate::noise::NoiseStats,
    noise_error: Option<&str>,
) {
    card(ui, pal, Icon::Shield, "Audio et réduction du bruit", "Périphériques et intensité de la protection.", |ui| {
        combo_field(ui, pal, "Microphone", Icon::Mic, &mut s.device_mic, mic_opts, "set_mic", act);
        ui.add_space(8.0);
        combo_field(ui, pal, "Écoute locale", Icon::Speaker, &mut s.device_speaker, spk_opts, "set_spk", act);
        ui.add_space(8.0);
        if !call_opts.is_empty() {
            let (mut sel, opts) = crate::home::call_output_options(&s.call_output, call_opts);
            let before = sel.clone();
            combo_field(ui, pal, "Sortie vers les appels", Icon::Speaker, &mut sel, &opts, "set_call", act);
            if sel != before {
                s.call_output = crate::home::call_output_value(&sel);
            }
            ui.add_space(4.0);
        }
        ui.add(egui::Label::new(theme::semi(route_hint, 10.6).color(pal.muted)).wrap());
        if crate::app::resolve_call_output(&s.call_output, call_opts).is_some() {
            ui.add_space(6.0);
            setting_switch_row(
                ui,
                pal,
                "Écoute locale pendant l'appel",
                "Joue aussi la voix traitée sur la sortie d'écoute locale.",
                &mut s.monitor_local,
                act,
            );
        }
        ui.add_space(4.0);
        if widgets::button_ex(ui, pal, "Actualiser les périphériques", Some(Icon::Refresh), BtnKind::Ghost, true, 26.0, 10.8).clicked() {
            act.refresh_devices = true;
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(theme::semi("Intensité de la réduction du bruit", 12.0).color(pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::semi(format!("{}%", s.noise_level), 12.2).color(pal.accent));
            });
        });
        let mut val = s.noise_level as f32;
        if slider_f32(ui, pal, &mut val, 40.0, 100.0, 1.0).changed() {
            s.noise_level = val.round().clamp(40.0, 100.0) as u8;
            act.persist = true;
        }
        ui.add_space(2.0);
        ui.label(
            theme::semi(
                "Des valeurs plus élevées permettent à RNNoise de retirer davantage de bruit de fond (mixage humide 40-100 %). 90 % est l'équilibre recommandé pour les appels.",
                10.6,
            )
            .color(pal.muted),
        );
        ui.add_space(10.0);
        setting_switch_row(
            ui,
            pal,
            "Gain automatique de la voix",
            "Ajuste le volume pendant la parole vers un niveau stable. Un limiteur à anticipation évite la saturation.",
            &mut s.auto_gain,
            act,
        );
        ui.add_space(10.0);
        let (dot, text, text_col) = if let Some(err) = noise_error {
            (pal.danger, format!("Erreur du moteur : {err}"), pal.danger)
        } else if noise_running {
            (
                pal.success,
                format!(
                    "RNNoise actif · {} % de bruit retiré · {} % d'activité vocale · gain {:+.0} dB · {} coupure(s)",
                    noise_stats.noise_removed,
                    (noise_stats.vad * 100.0).round() as u32,
                    noise_stats.gain_db,
                    noise_stats.underruns
                ),
                pal.text,
            )
        } else {
            (pal.faint, "Moteur RNNoise à l'arrêt — démarrez-le depuis Accueil".to_string(), pal.muted)
        };
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 3.2, dot);
            ui.add_space(-3.0);
            ui.label(theme::semi(text, 11.0).color(text_col));
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (label, icon, kind) = if noise_running {
                ("Arrêter le moteur", Icon::Stop, BtnKind::Danger)
            } else {
                ("Démarrer le moteur", Icon::Play, BtnKind::Secondary)
            };
            if widgets::button_ex(ui, pal, label, Some(icon), kind, true, 28.0, 11.5).clicked() {
                act.toggle_noise = true;
            }
        });
    });
}

fn combo_field(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    icon: Icon,
    value: &mut String,
    options: &[String],
    salt: &str,
    act: &mut SettingsActions,
) {
    let opts: Vec<String> = options.to_vec();
    ui.label(theme::semi(label, 10.6).color(pal.muted));
    ui.add_space(3.0);
    let w = ui.available_width();
    Frame::none()
        .fill(pal.surface2)
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::symmetric(9.0, 5.0))
        .show(ui, |ui| {
            ui.set_width((w - 18.0).max(80.0));
            ui.horizontal(|ui| {
                widgets::icon_tile(ui, icon, 24.0, pal.surface, pal.accent);
                ui.add_space(2.0);
                let selected = if value.is_empty() { "Aucun périphérique".to_string() } else { value.clone() };
                egui::ComboBox::from_id_salt(salt)
                    .width((ui.available_width() - 2.0).max(80.0))
                    .selected_text(theme::semi(selected, 12.0).color(pal.text))
                    .show_ui(ui, |ui| {
                        ui.set_min_width(280.0);
                        for o in &opts {
                            if ui.selectable_label(o == value, o).clicked() && o != value {
                                *value = o.clone();
                                act.persist = true;
                            }
                        }
                    });
            });
        });
}

/// Drawn-from-scratch slider with consistent rounding and palette; works with mouse drag
/// and click-to-seek. Returns the interaction response.
pub(crate) fn slider_f32(ui: &mut Ui, pal: &Palette, value: &mut f32, min: f32, max: f32, step: f32) -> Response {
    let w = ui.available_width();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click_and_drag());
    let track = egui::Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.center().y - 3.0),
        pos2(rect.right() - 8.0, rect.center().y + 3.0),
    );
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            let nt = ((pos.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
            let raw = min + nt * (max - min);
            let stepped = if step > 0.0 {
                min + ((raw - min) / step).round() * step
            } else {
                raw
            };
            let stepped = stepped.clamp(min, max);
            if (stepped - *value).abs() > 1e-6 {
                *value = stepped;
                resp.mark_changed();
            }
        }
    }
    let t = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let knob_x = egui::lerp(track.left()..=track.right(), t);
    let active = resp.dragged() || resp.hovered();
    let p = ui.painter();
    p.rect_filled(track, Rounding::same(3.0), pal.track);
    if knob_x > track.left() {
        let fill = egui::Rect::from_min_max(track.min, pos2(knob_x, track.bottom()));
        p.rect_filled(fill, Rounding::same(3.0), pal.accent);
    }
    let knob = pos2(knob_x, track.center().y);
    p.circle_filled(knob, if active { 8.5 } else { 7.5 }, if active { pal.accent_hover } else { pal.accent });
    p.circle_filled(knob, if active { 4.0 } else { 3.4 }, Color32::WHITE);
    if resp.hovered() {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

// ---------------------------------------------------------------------------
// Notes
// ---------------------------------------------------------------------------

fn notes_card(ui: &mut Ui, pal: &Palette, s: &mut Settings, act: &mut SettingsActions) {
    card(ui, pal, Icon::Notes, "Notes de réunion", "Comment les transcriptions deviennent des résumés utiles.", |ui| {
        ui.label(theme::semi("LONGUEUR PAR DÉFAUT DU RÉSUMÉ", 9.8).color(pal.muted));
        ui.add_space(4.0);
        let w = ui.available_width();
        let before = s.summary_length.clone();
        segmented(ui, pal, &["short", "medium", "long"], &["Court", "Moyen", "Long"], &mut s.summary_length, w);
        if s.summary_length != before {
            act.persist = true;
        }
        ui.add_space(10.0);
        setting_switch_row(
            ui,
            pal,
            "Résumer automatiquement",
            "Lance le moteur intégré dès qu'une transcription est importée.",
            &mut s.auto_summarize,
            act,
        );
        ui.add_space(6.0);
        setting_switch_row(
            ui,
            pal,
            "Correction des accents français",
            "Restaure les accents, élisions et participes passés dans les transcriptions, résumés et réponses IA en français. Le texte anglais n'est pas modifié.",
            &mut s.accent_fix,
            act,
        );
        ui.add_space(6.0);
        setting_switch_row(
            ui,
            pal,
            "Inclure les noms des locuteurs",
            "Fait précéder les points clés, actions et décisions du nom du locuteur.",
            &mut s.include_speakers,
            act,
        );
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                theme::semi(
                    "Les changements de longueur s'appliquent au prochain résumé généré. Ouvrez une note et appuyez sur Re-résumer pour l'actualiser tout de suite.",
                    10.6,
                )
                .color(pal.muted),
            )
            .wrap(),
        );
    });
}

// ---------------------------------------------------------------------------
// Local AI
// ---------------------------------------------------------------------------

fn local_ai_card(
    ui: &mut Ui,
    pal: &Palette,
    s: &mut Settings,
    status: &OllamaStatus,
    models: &[String],
    act: &mut SettingsActions,
) {
    card(ui, pal, Icon::Spark, "IA locale", "Moteur intégré et API compatible OpenAI facultative en boucle locale.", |ui| {
        // Status strip.
        let (dot, txt) = match status {
            OllamaStatus::Checking => (pal.faint, "Vérification de l'API…".to_string()),
            OllamaStatus::Available(m) if m.is_empty() => {
                (pal.warning, "API connectée mais aucun modèle listé".to_string())
            }
            OllamaStatus::Available(m) => (pal.success, format!("API connectée — {} modèle(s)", m.len())),
            OllamaStatus::Unavailable => (pal.muted, "API injoignable — moteur intégré actif".to_string()),
        };
        Frame::none()
            .fill(pal.surface2)
            .rounding(Rounding::same(10.0))
            .inner_margin(Margin::symmetric(10.0, 8.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.3, dot);
                    ui.add_space(-2.0);
                    ui.label(theme::semi(txt, 11.3).color(pal.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button_ex(ui, pal, "Vérifier", Some(Icon::Refresh), BtnKind::Ghost, true, 26.0, 10.8).clicked() {
                            act.refresh_ollama = true;
                            act.persist = true;
                        }
                    });
                });
            });
        ui.add_space(8.0);
        setting_switch_row(
            ui,
            pal,
            "Préférer l'API pour le chat",
            "Revient automatiquement au moteur intégré si l'API est occupée ou hors-ligne.",
            &mut s.prefer_ollama,
            act,
        );
        ui.add_space(8.0);

        ui.label(theme::semi("URL DE BASE DE L'API", 9.6).color(pal.muted));
        ui.add_space(3.0);
        let before_url = s.api_base.clone();
        text_input(ui, pal, &mut s.api_base, "http://127.0.0.1:31415/v1");
        if s.api_base != before_url {
            act.persist = true;
        }
        ui.add_space(3.0);
        ui.label(
            theme::semi("URL de base compatible OpenAI, en boucle locale uniquement. Exemples : FreeLLMAPI http://127.0.0.1:31415/v1, LM Studio http://localhost:1234/v1, llama.cpp http://127.0.0.1:8080/v1.", 10.2).color(pal.muted),
        );
        ui.add_space(8.0);

        ui.label(theme::semi("CLÉ API", 9.6).color(pal.muted));
        ui.add_space(3.0);
        let before_key = s.api_key.clone();
        text_input(ui, pal, &mut s.api_key, "");
        if s.api_key != before_key {
            act.persist = true;
        }
        ui.add_space(3.0);
        ui.label(
            theme::semi("Jeton Bearer pour le point d'accès. Laissez vide si votre serveur local n'exige pas de clé.", 10.2).color(pal.muted),
        );
        ui.add_space(8.0);

        if !models.is_empty() {
            ui.label(theme::semi("MODÈLE", 9.6).color(pal.muted));
            ui.add_space(3.0);
            let sel = crate::app::pick_model(&s.api_model, models).unwrap_or_else(|| s.api_model.clone());
            let w = ui.available_width();
            Frame::none()
                .fill(pal.surface2)
                .rounding(Rounding::same(10.0))
                .stroke(Stroke::new(1.0_f32, pal.border))
                .inner_margin(Margin::symmetric(11.0, 7.0))
                .show(ui, |ui| {
                    ui.set_width((w - 22.0).max(80.0));
                    egui::ComboBox::from_id_salt("set_api_model")
                        .width((w - 26.0).max(80.0))
                        .selected_text(theme::semi(sel.clone(), 12.0).color(pal.text))
                        .show_ui(ui, |ui| {
                            ui.set_min_width(260.0);
                            for m in models {
                                if ui.selectable_label(m == &sel, m).clicked() && m != &s.api_model {
                                    s.api_model = m.clone();
                                    act.persist = true;
                                }
                            }
                        });
                });
        } else {
            ui.label(theme::semi("NOM DU MODÈLE", 9.6).color(pal.muted));
            ui.add_space(3.0);
            let before_model = s.api_model.clone();
            text_input(ui, pal, &mut s.api_model, "auto");
            if s.api_model != before_model {
                act.persist = true;
            }
            ui.add_space(3.0);
            ui.label(theme::semi("Par défaut : auto. Après Vérifier, le premier modèle annoncé est utilisé si ce nom n'est pas listé.", 10.2).color(pal.muted));
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(theme::semi("Température", 11.8).color(pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::mono(format!("{:.2}", s.temperature), 11.3).color(pal.accent));
            });
        });
        let before_t = s.temperature;
        slider_f32(ui, pal, &mut s.temperature, 0.0, 1.0, 0.05);
        if (s.temperature - before_t).abs() > 1e-6 {
            act.persist = true;
        }
        ui.horizontal(|ui| {
            ui.label(theme::semi("Précis", 9.8).color(pal.faint));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::semi("Créatif", 9.8).color(pal.faint));
            });
        });
        ui.add_space(6.0);
        ui.label(
            theme::semi(
                if acts_any(act) { "Réglages enregistrés localement." } else { "Le chat, les résumés et les embeddings ne quittent jamais ce PC ; l'API n'est contactée qu'à une adresse en boucle locale que vous configurez." },
                10.4,
            )
            .color(pal.muted),
        );
    });
}

fn acts_any(act: &SettingsActions) -> bool {
    act.persist
}

// ---------------------------------------------------------------------------
// Storage & About
// ---------------------------------------------------------------------------

fn storage_card(ui: &mut Ui, pal: &Palette, path: &str, confirm_reset: bool, act: &mut SettingsActions) {
    card(ui, pal, Icon::Folder, "Données et confidentialité", "Tout est stocké localement sur ce PC.", |ui| {
        ui.label(theme::semi("FICHIER DE DONNÉES LOCAL", 9.6).color(pal.muted));
        ui.add_space(4.0);
        Frame::none()
            .fill(pal.surface2)
            .rounding(Rounding::same(10.0))
            .stroke(Stroke::new(1.0_f32, pal.border))
            .inner_margin(Margin::symmetric(10.0, 8.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(theme::mono(path, 10.2).color(pal.text)).wrap());
            });
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                theme::semi(
                    "Réunions, transcriptions, résumés et préférences tiennent dans ce seul fichier JSON. Aucun son n'est enregistré sur le disque. Sans compte, sans analyse, sans envoi.",
                    10.7,
                )
                .color(pal.muted),
            )
            .wrap(),
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button_ex(ui, pal, "Ouvrir le dossier de données", Some(Icon::Folder), BtnKind::Secondary, true, 32.0, 11.5).clicked() {
                act.open_folder = true;
            }
            if widgets::button_ex(
                ui,
                pal,
                if confirm_reset { "Confirmer la réinitialisation" } else { "Effacer les notes locales" },
                Some(Icon::Trash),
                BtnKind::Danger,
                true,
                32.0,
                11.5,
            )
            .clicked()
            {
                act.reset_clicked = true;
            }
        });
        if confirm_reset {
            ui.add_space(4.0);
            ui.label(theme::semi("Cela efface les notes locales et restaure les réglages par défaut.", 10.5).color(pal.danger));
        }
    });
}

fn about_card(ui: &mut Ui, pal: &Palette) {
    card(ui, pal, Icon::Info, "À propos de AlloPro Écoute", "Version 1.0.0 · réduction de bruit locale", |ui| {
        ui.add(
            egui::Label::new(
                theme::semi(
                    "Un espace de travail vocal local : réduction de bruit sur l'appareil, notes de réunion avec résumés et points d'action, et un assistant IA intégré qui répond à partir de vos propres transcriptions.",
                    11.4,
                )
                .color(pal.text),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for tag in ["Rust", "egui / eframe", "Moteur intégré", "API compatible OpenAI", "Zéro télémétrie"] {
                widgets::pill(ui, pal, tag, pal.surface2, pal.muted);
            }
        });
        ui.add_space(10.0);
        widgets::divider(ui, pal);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            widgets::icon_widget(ui, Icon::Shield, 14.0, pal.success);
            ui.add_space(-2.0);
            ui.label(theme::semi("Privé par conception", 11.5).color(pal.text));
        });
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                theme::semi(
                    "Les niveaux audio restent en mémoire. L'API facultative, lorsqu'elle est activée, n'est contactée qu'à une adresse en boucle locale que vous configurez.",
                    10.6,
                )
                .color(pal.muted),
            )
            .wrap(),
        );
    });
}
