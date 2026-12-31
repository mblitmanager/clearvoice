//! Home dashboard: live Noise Cancellation console, at-a-glance stats and recent notes.

use crate::app::{ClearVoiceApp, OllamaStatus, Page};
use crate::model::{self, Meeting};
use crate::theme::{self, alpha, Palette};
use crate::widgets::{self, BtnKind, Icon};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontFamily, FontId, Frame, Layout,
    Margin, Response, Rounding, Sense, Stroke, Ui,
};

impl ClearVoiceApp {
    pub(crate) fn home_page(&mut self, ui: &mut Ui, pal: &Palette) {
        let any_on = self.settings.mic_nc || self.settings.auto_gain;
        let noise_live = self.noise_running();
        let noise_stats = self.noise_stats();
        let processing = noise_live && self.settings.mic_nc;
        // Measured share of energy removed by RNNoise; 0 unless the engine is live.
        let removed: u8 = if processing { noise_stats.noise_removed.min(99) } else { 0 };
        let year = model::date_short(0);
        let year = year.rsplit(' ').next().unwrap_or("");
        let today = format!("{} {}", model::date_weekday_long(0), year);

        // ---------- Header ----------
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(theme::semi("Espace vocal", 24.0).color(pal.text));
                ui.label(
                    theme::semi(
                        format!("{} · votre espace vocal est privé et prêt", today),
                        12.5,
                    )
                    .color(pal.muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let engine_txt = if self.will_use_ollama() {
                    "API · locale".to_string()
                } else if self.settings.prefer_ollama {
                    match &self.ollama_status {
                        OllamaStatus::Checking => "IA locale".to_string(),
                        _ => "IA locale".to_string(),
                    }
                } else {
                    "IA locale".to_string()
                };
                widgets::dot_pill(
                    ui,
                    pal,
                    &engine_txt,
                    pal.success_soft,
                    if self.dark { pal.success } else { Color32::from_rgb(0x00, 0x7D, 0x63) },
                    pal.success,
                );
                ui.add_space(2.0);
                widgets::dot_pill(ui, pal, "Privé par conception", pal.surface, pal.muted, pal.accent);
            });
        });

        ui.add_space(12.0);

        // ---------- Stats strip ----------
        let avail_w = ui.available_width();
        let gap = 12.0;
        let stat_w = (avail_w - gap * 3.0) / 4.0;
        let removed_label = if processing { format!("{}%", removed) } else { "—".to_string() };
        let device_count = if self.devices.ready {
            (self.mic_devices.len() + self.spk_devices.len() + self.call_devices.len()).to_string()
        } else {
            "—".to_string()
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            stat_tile(
                ui,
                pal,
                stat_w,
                Icon::Mic,
                pal.accent_soft,
                pal.accent,
                &if noise_live { format!("{:+.0} dB", noise_stats.gain_db) } else { "—".to_string() },
                "Gain automatique",
            );
            stat_tile(
                ui,
                pal,
                stat_w,
                Icon::Wave,
                pal.success_soft,
                pal.success,
                &removed_label,
                "Bruit retiré en direct",
            );
            stat_tile(
                ui,
                pal,
                stat_w,
                Icon::Notes,
                pal.info_soft,
                pal.info,
                &self.meetings.len().to_string(),
                "Réunions enregistrées",
            );
            stat_tile(
                ui,
                pal,
                stat_w,
                Icon::Speaker,
                pal.accent_soft,
                pal.accent,
                &device_count,
                "Périphériques audio",
            );
        });

        ui.add_space(12.0);

        // ---------- Noise Cancellation hero ----------
        Frame::none()
            .fill(pal.surface)
            .rounding(Rounding::same(20.0))
            .stroke(Stroke::new(1.0_f32, pal.border))
            .inner_margin(Margin::same(16.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(theme::semi("Réduction du bruit", 17.5).color(pal.text));
                        ui.label(
                            theme::semi(
                                "Un son clair pour chaque appel, traité en direct sur cet appareil.",
                                12.0,
                            )
                            .color(pal.muted),
                        );
                    });
                    let mut toggle_engine = false;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (label, icon, kind) = if noise_live {
                            ("Arrêter la réduction du bruit", Some(Icon::Stop), BtnKind::Danger)
                        } else {
                            ("Démarrer la réduction du bruit", Some(Icon::Play), BtnKind::Primary)
                        };
                        if widgets::button(ui, pal, label, icon, kind, true).clicked() {
                            toggle_engine = true;
                        }
                        ui.add_space(2.0);
                        if noise_live && processing {
                            widgets::dot_pill(
                                ui,
                                pal,
                                "En direct · RNNoise",
                                pal.success_soft,
                                if self.dark { pal.success } else { Color32::from_rgb(0x00, 0x7D, 0x63) },
                                pal.success,
                            );
                        } else if noise_live {
                            widgets::dot_pill(ui, pal, "Contourné", pal.surface2, pal.muted, pal.faint);
                        } else if any_on {
                            widgets::dot_pill(ui, pal, "Prêt à démarrer", pal.accent_soft, pal.accent, pal.accent);
                        } else {
                            widgets::dot_pill(ui, pal, "Protection en pause", pal.surface2, pal.muted, pal.faint);
                        }
                    });
                    if toggle_engine {
                        self.toggle_noise_engine();
                    }
                });

                ui.add_space(10.0);

                // Device selectors.
                let half_w = (ui.available_width() - 10.0) / 2.0;
                let mut mic_sel = self.settings.device_mic.clone();
                let mut spk_sel = self.settings.device_speaker.clone();
                let mic_opts = self.mic_devices.clone();
                let spk_opts = self.spk_devices.clone();
                let mut devices_changed = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if device_selector(
                        ui,
                        pal,
                        half_w,
                        "MICROPHONE",
                        Icon::Mic,
                        &mut mic_sel,
                        &mic_opts,
                        "home_mic",
                    ) {
                        self.settings.device_mic = mic_sel.clone();
                        devices_changed = true;
                    }
                    if device_selector(
                        ui,
                        pal,
                        half_w,
                        "ÉCOUTE LOCALE",
                        Icon::Speaker,
                        &mut spk_sel,
                        &spk_opts,
                        "home_spk",
                    ) {
                        self.settings.device_speaker = spk_sel.clone();
                        devices_changed = true;
                    }
                });

                ui.add_space(8.0);
                devices_changed |= self.call_routing_row(ui, pal);

                ui.add_space(10.0);

                // Live visualiser, driven by the real RNNoise engine when running.
                let dest = if self.noise.as_ref().is_some_and(|e| e.route().to_calls) { "appels" } else { "écoute locale" };
                let footer = if noise_live && processing {
                    format!("RNNoise en direct · {}% de bruit retiré · micro → {}", removed, dest)
                } else if noise_live {
                    "Moteur en mode contournement · le micro passe sans traitement".to_string()
                } else if any_on {
                    "À l'arrêt · cliquez sur Démarrer pour traiter votre micro en direct".to_string()
                } else {
                    "En pause · cliquez sur Démarrer pour traiter votre micro".to_string()
                };
                let live_level = if noise_live {
                    (noise_stats.mic_rms * 6.0).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 114.0), Sense::hover());
                widgets::paint_visualizer(
                    ui,
                    pal,
                    rect,
                    self.anim_t,
                    noise_live,
                    live_level,
                    removed,
                    &footer,
                );
                if let Some(err) = &self.noise_error {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        widgets::icon_widget(ui, Icon::Warn, 14.0, pal.danger);
                        ui.add_space(-2.0);
                        ui.label(theme::semi(format!("Moteur audio : {err}"), 11.0).color(pal.danger));
                    });
                }

                ui.add_space(12.0);

                let tile_w = (ui.available_width() - 10.0) / 2.0;
                let mut toggled = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    toggled |= shield_tile(
                        ui,
                        pal,
                        tile_w,
                        Icon::Mic,
                        "Réduction du bruit",
                        "RNNoise sur le microphone",
                        &mut self.settings.mic_nc,
                        self.anim_t,
                    );
                    toggled |= shield_tile(
                        ui,
                        pal,
                        tile_w,
                        Icon::Wave,
                        "Gain automatique",
                        "Niveau de voix stable, limiteur intégré",
                        &mut self.settings.auto_gain,
                        self.anim_t,
                    );
                });
                if toggled || devices_changed {
                    self.persist();
                }
            });

        ui.add_space(12.0);

        // ---------- Lower row: recent meetings + local AI promo ----------
        let avail_w = ui.available_width();
        let left_w = ((avail_w - 12.0) * 0.56).floor();
        let right_w = avail_w - 12.0 - left_w;
        let card_h = (ui.available_height()).clamp(206.0, 236.0);
        let mut open_notes_idx: Option<usize> = None;
        let mut open_ai = false;
        let mut quick_followup = false;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;

            // Recent meetings card.
            ui.allocate_ui_with_layout(
                vec2(left_w, card_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    Frame::none()
                        .fill(pal.surface)
                        .rounding(Rounding::same(18.0))
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .inner_margin(Margin::symmetric(16.0, 14.0))
                        .show(ui, |ui| {
                            ui.set_width(left_w - 32.0);
                            ui.set_min_height(card_h - 28.0);
                            ui.horizontal(|ui| {
                                ui.label(theme::semi("Réunions récentes", 14.5).color(pal.text));
                                let _ = widgets::pill(
                                    ui,
                                    pal,
                                    &self.meetings.len().to_string(),
                                    pal.surface2,
                                    pal.muted,
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::button_ex(
                                        ui,
                                        pal,
                                        "Tout voir",
                                        Some(Icon::ArrowRight),
                                        BtnKind::Ghost,
                                        true,
                                        26.0,
                                        11.5,
                                    )
                                    .clicked()
                                    {
                                        open_notes_idx = Some(usize::MAX);
                                    }
                                });
                            });
                            ui.add_space(4.0);
                            if self.meetings.is_empty() {
                                ui.add_space(20.0);
                                ui.label(
                                    theme::semi("Aucune réunion pour l'instant. Importez une transcription depuis Notes de réunion.", 12.0)
                                        .color(pal.muted),
                                );
                            } else {
                                for i in 0..self.meetings.len().min(2) {
                                    let resp = recent_row(ui, pal, &self.meetings[i]);
                                    if resp.clicked() {
                                        open_notes_idx = Some(i);
                                    }
                                }
                            }
                        });
                },
            );

            // Local AI promo card.
            ui.allocate_ui_with_layout(
                vec2(right_w, card_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    Frame::none()
                        .fill(pal.accent_soft)
                        .rounding(Rounding::same(18.0))
                        .stroke(Stroke::new(1.0_f32, alpha(pal.accent, 70)))
                        .inner_margin(Margin::symmetric(16.0, 14.0))
                        .show(ui, |ui| {
                            ui.set_width(right_w - 32.0);
                            ui.set_min_height(card_h - 28.0);
                            ui.horizontal(|ui| {
                                widgets::icon_tile(ui, Icon::Spark, 32.0, pal.accent, Color32::WHITE);
                                ui.add_space(2.0);
                                ui.label(theme::semi("Assistant IA local", 15.0).color(pal.text));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    widgets::pill(
                                        ui,
                                        pal,
                                        "LOCAL",
                                        if self.dark {
                                            alpha(pal.surface, 30)
                                        } else {
                                            alpha(Color32::WHITE, 210)
                                        },
                                        pal.accent,
                                    );
                                });
                            });
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    theme::semi(
                                        "Transformez toute transcription en résumé clair, points d'action ou e-mail de suivi — sans cloud, sans compte, sans données qui quittent votre PC.",
                                        12.0,
                                    )
                                    .color(pal.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                let (dot, text) = self.ai_status_line();
                                let (r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 3.2, dot);
                                ui.add_space(-3.0);
                                ui.label(theme::semi(text, 11.0).color(pal.muted));
                            });
                            let spacer = (ui.available_height() - 38.0).max(4.0);
                            ui.add_space(spacer);
                            ui.horizontal(|ui| {
                                if widgets::button(
                                    ui,
                                    pal,
                                    "Ouvrir l'assistant",
                                    Some(Icon::Spark),
                                    BtnKind::Primary,
                                    true,
                                )
                                .clicked()
                                {
                                    open_ai = true;
                                }
                                if widgets::button(
                                    ui,
                                    pal,
                                    "Rédiger un suivi",
                                    Some(Icon::Doc),
                                    BtnKind::Secondary,
                                    !self.meetings.is_empty(),
                                )
                                .clicked()
                                {
                                    quick_followup = true;
                                }
                            });
                        });
                },
            );
        });

        if let Some(idx) = open_notes_idx {
            if idx != usize::MAX {
                self.selected_meeting = idx;
                self.notes_tab = crate::app::NotesTab::Summary;
            }
            self.set_page(Page::Notes);
        }
        if open_ai {
            self.set_page(Page::Ai);
        }
        if quick_followup && !self.meetings.is_empty() {
            self.draft_followup(0);
        }
    }

    /// Call output choice and routing explanation. Returns true when changed.
    fn call_routing_row(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let mut changed = false;
        if !self.call_devices.is_empty() {
            let half_w = (ui.available_width() - 10.0) / 2.0;
            let (mut sel, opts) = call_output_options(&self.settings.call_output, &self.call_devices);
            let routed = self.call_output().is_some();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if device_selector(ui, pal, half_w, "SORTIE VERS LES APPELS", Icon::Speaker, &mut sel, &opts, "home_call") {
                    self.settings.call_output = call_output_value(&sel);
                    changed = true;
                }
                if routed {
                    changed |= shield_tile(
                        ui,
                        pal,
                        half_w,
                        Icon::Speaker,
                        "Écoute locale",
                        "Entendre aussi la voix traitée",
                        &mut self.settings.monitor_local,
                        self.anim_t,
                    );
                }
            });
            ui.add_space(4.0);
        }
        let hint = self.route_hint();
        ui.horizontal(|ui| {
            let col = if self.devices.ready && self.call_devices.is_empty() { pal.warning_text } else { pal.muted };
            widgets::icon_widget(ui, Icon::Info, 13.0, col);
            ui.add_space(-2.0);
            ui.add(egui::Label::new(theme::semi(hint, 11.0).color(col)).wrap());
        });
        changed
    }

    pub(crate) fn ai_status_line(&self) -> (Color32, String) {
        if self.will_use_ollama() {
            if let Some(m) = self.effective_ollama_model() {
                return (self.pal.success, format!("API connectée · {}", m));
            }
        }
        if !self.settings.prefer_ollama {
            return (self.pal.success, "Moteur intégré prêt · API désactivée dans Réglages".into());
        }
        match &self.ollama_status {
            OllamaStatus::Checking => (self.pal.faint, "Moteur intégré prêt · vérification de l'API…".into()),
            OllamaStatus::Available(models) if models.is_empty() => {
                (self.pal.success, "Moteur intégré prêt · aucun modèle API disponible".into())
            }
            OllamaStatus::Available(_) => (self.pal.success, "Moteur intégré prêt · API disponible".into()),
            OllamaStatus::Unavailable => (self.pal.success, "Moteur intégré prêt · API non détectée".into()),
        }
    }
}

pub(crate) const NO_CALL_LABEL: &str = "Aucune (écoute locale uniquement)";

/// Selected label and choices for the call output selector.
pub(crate) fn call_output_options(choice: &str, cables: &[String]) -> (String, Vec<String>) {
    let sel = crate::app::resolve_call_output(choice, cables).unwrap_or(NO_CALL_LABEL).to_string();
    let mut opts = cables.to_vec();
    opts.push(NO_CALL_LABEL.to_string());
    (sel, opts)
}

pub(crate) fn call_output_value(label: &str) -> String {
    if label == NO_CALL_LABEL { model::NO_CALL_OUTPUT.to_string() } else { label.to_string() }
}

fn stat_tile(
    ui: &mut Ui,
    pal: &Palette,
    w: f32,
    icon: Icon,
    icon_bg: Color32,
    icon_fg: Color32,
    value: &str,
    label: &str,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 66.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(14.0), pal.surface);
    p.rect_stroke(rect, Rounding::same(14.0), Stroke::new(1.0_f32, pal.border));
    let tile = egui::Rect::from_center_size(pos2(rect.left() + 32.0, rect.center().y), vec2(36.0, 36.0));
    p.rect_filled(tile, Rounding::same(11.0), icon_bg);
    widgets::paint_icon(p, tile.shrink(9.0), icon, icon_fg);
    p.text(
        pos2(rect.left() + 58.0, rect.center().y - 10.5),
        Align2::LEFT_CENTER,
        value,
        FontId::new(16.5, FontFamily::Name("Semi".into())),
        pal.text,
    );
    p.text(
        pos2(rect.left() + 58.0, rect.center().y + 10.5),
        Align2::LEFT_CENTER,
        label,
        FontId::new(10.8, FontFamily::Name("Semi".into())),
        pal.muted,
    );
}

#[allow(clippy::too_many_arguments)]
fn device_selector(
    ui: &mut Ui,
    pal: &Palette,
    w: f32,
    label: &str,
    icon: Icon,
    current: &mut String,
    options: &[String],
    id_salt: &str,
) -> bool {
    let mut changed = false;
    Frame::none()
        .fill(pal.surface2)
        .rounding(Rounding::same(12.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::symmetric(10.0, 7.0))
        .show(ui, |ui| {
            ui.set_width(w - 22.0);
            ui.horizontal(|ui| {
                widgets::icon_tile(ui, icon, 30.0, pal.surface, pal.accent);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(theme::semi(label, 9.5).color(pal.muted));
                    let selected = if current.is_empty() { "Aucun périphérique".to_string() } else { current.clone() };
                    egui::ComboBox::from_id_salt(id_salt)
                        .width((ui.available_width() - 2.0).max(80.0))
                        .selected_text(theme::semi(selected, 12.0).color(pal.text))
                        .show_ui(ui, |ui| {
                            ui.set_min_width(260.0);
                            for opt in options {
                                if ui.selectable_label(opt == current, opt).clicked() {
                                    if opt != current {
                                        *current = opt.clone();
                                        changed = true;
                                    }
                                }
                            }
                        });
                });
            });
        });
    changed
}

#[allow(clippy::too_many_arguments)]
fn shield_tile(
    ui: &mut Ui,
    pal: &Palette,
    w: f32,
    icon: Icon,
    title: &str,
    desc: &str,
    on: &mut bool,
    anim_t: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 64.0), Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let hovered = resp.hovered();
    let p = ui.painter();
    let bg = if *on {
        theme::mix(pal.surface2, pal.accent_soft, t)
    } else if hovered {
        theme::mix(pal.surface2, pal.track, 0.55)
    } else {
        pal.surface2
    };
    let border = if *on {
        theme::mix(pal.border, alpha(pal.accent, 115), t)
    } else if hovered {
        pal.border_strong
    } else {
        pal.border
    };
    p.rect_filled(rect, Rounding::same(12.0), bg);
    p.rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0_f32, border));
    let tile = egui::Rect::from_center_size(pos2(rect.left() + 27.0, rect.center().y), vec2(30.0, 30.0));
    let tile_bg = theme::mix(pal.track, pal.accent, t);
    p.rect_filled(tile, Rounding::same(9.0), tile_bg);
    let icon_fg = theme::mix(pal.muted, Color32::WHITE, t);
    widgets::paint_icon(p, tile.shrink(8.0), icon, icon_fg);

    let text_col = theme::mix(pal.text, pal.accent, t * if pal.text == Color32::from_rgb(0x1C, 0x27, 0x33) { 0.85 } else { 0.0 });
    let tx = rect.left() + 48.0;
    p.text(
        pos2(tx, rect.center().y - 8.5),
        Align2::LEFT_CENTER,
        title,
        FontId::new(12.2, FontFamily::Name("Semi".into())),
        if *on { text_col } else { pal.text },
    );
    p.text(
        pos2(tx, rect.center().y + 8.5),
        Align2::LEFT_CENTER,
        desc,
        FontId::new(9.8, FontFamily::Name("Semi".into())),
        pal.muted,
    );

    // Mini switch, bottom-right would collide with text; place top-right.
    let track = egui::Rect::from_min_size(
        pos2(rect.right() - 46.0, rect.center().y - 11.0),
        vec2(36.0, 21.0),
    );
    p.rect_filled(track, Rounding::same(10.5), theme::mix(pal.switch_off, pal.accent, t));
    let knob_x = egui::lerp((track.left() + 10.5)..=(track.right() - 10.5), t);
    let knob = pos2(knob_x, track.center().y);
    // A tiny pulse while on gives the tiles life.
    if *on {
        let pulse = 0.5 + 0.5 * (anim_t * 2.6).sin();
        p.circle_filled(knob, 7.5 + pulse * 1.2, alpha(Color32::WHITE, 28));
    }
    p.circle_filled(knob, 7.2, Color32::WHITE);
    let _ = resp.on_hover_cursor(CursorIcon::PointingHand);
    changed
}

/// One clickable row in "Réunions récentes".
fn recent_row(ui: &mut Ui, pal: &Palette, m: &Meeting) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 62.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter().rect_filled(rect, Rounding::same(12.0), pal.surface2);
    }
    let av = egui::Rect::from_center_size(pos2(rect.left() + 21.0, rect.center().y), vec2(34.0, 34.0));
    let (bg, fg) = widgets::avatar_tint(pal, &m.title, false);
    let p = ui.painter();
    p.circle_filled(av.center(), 17.0, bg);
    p.text(
        av.center(),
        Align2::CENTER_CENTER,
        widgets::initials(&m.title),
        FontId::new(11.5, FontFamily::Name("Semi".into())),
        fg,
    );
    let text_x = rect.left() + 48.0;
    p.text(
        pos2(text_x, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        elide(&m.title, 34),
        FontId::new(12.8, FontFamily::Name("Semi".into())),
        pal.text,
    );
    p.text(
        pos2(text_x, rect.center().y + 9.5),
        Align2::LEFT_CENTER,
        format!("{} · {}", m.date, model::fmt_duration_long(m.duration_secs)),
        FontId::new(10.6, FontFamily::Name("Semi".into())),
        pal.muted,
    );
    // Right badge: action progress.
    let (done, total) = m.action_progress();
    let (text, bg, fg) = if total > 0 {
        (
            format!("{}/{} actions", done, total),
            if done == total { pal.success_soft } else { pal.accent_soft },
            if done == total { pal.success } else { pal.accent },
        )
    } else if m.summary.is_none() {
        ("Pas de résumé".to_string(), pal.surface2, pal.muted)
    } else {
        ("Résumé prêt".to_string(), pal.success_soft, pal.success)
    };
    let font = FontId::new(10.2, FontFamily::Name("Semi".into()));
    let galley = p.layout_no_wrap(text, font, fg);
    let pill_w = galley.size().x + 16.0;
    let pr = egui::Rect::from_center_size(
        pos2(rect.right() - 16.0 - pill_w * 0.5, rect.center().y),
        vec2(pill_w, 22.0),
    );
    p.rect_filled(pr, Rounding::same(11.0), bg);
    p.galley(pos2(pr.left() + 8.0, pr.center().y - galley.size().y * 0.5), galley, fg);
    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn elide(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}
