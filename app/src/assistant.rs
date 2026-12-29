//! Local AI assistant workspace: scope picker, engine selector (built-in / optional
//! loopback OpenAI-compatible API), quick prompts, chat transcript and composer.

use crate::app::{pick_model, ChatMsg, ChatRole, ClearVoiceApp, OllamaStatus};
use crate::model::{self, Meeting};
use crate::theme::{self, alpha, Palette};
use crate::widgets::{self, BtnKind, Icon};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontFamily, FontId, Frame, Key, Layout,
    Margin, Response, Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui,
};

#[derive(Clone)]
struct MeetingMeta {
    id: u64,
    title: String,
    turns: usize,
    has_summary: bool,
}

struct LeftState {
    scope: Vec<u64>,
    prefer: bool,
    model: String,
    length: String,
    refresh: bool,
}

const QUICK_PROMPTS: &[&str] = &[
    "Résume mes notes",
    "Liste les points d'action",
    "Qu'a-t-on décidé ?",
    "Quels sont les risques ?",
    "Rédige un e-mail de suivi",
    "Résume en français",
];

impl ClearVoiceApp {
    pub(crate) fn ai_page(&mut self, ui: &mut Ui, pal: &Palette) {
        let use_api = self.will_use_ollama();
        let effective_model = self.effective_ollama_model().unwrap_or_default();

        // ---------- Header ----------
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(theme::semi("Assistant IA local", 24.0).color(pal.text));
                ui.label(
                    theme::semi(
                        "Posez vos questions sur vos notes de réunion. Chaque réponse est générée sur cet appareil.",
                        12.5,
                    )
                    .color(pal.muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::dot_pill(ui, pal, "Privé · sans cloud", pal.surface, pal.muted, pal.accent);
                ui.add_space(2.0);
                if use_api {
                    widgets::dot_pill(
                        ui,
                        pal,
                        &format!("API · {}", effective_model),
                        pal.success_soft,
                        if self.dark { pal.success } else { Color32::from_rgb(0x00, 0x7D, 0x63) },
                        pal.success,
                    );
                } else {
                    widgets::dot_pill(
                        ui,
                        pal,
                        "Moteur intégré · hors-ligne",
                        pal.accent_soft,
                        pal.accent,
                        pal.accent,
                    );
                }
            });
        });

        ui.add_space(10.0);

        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let left_w = 274.0;
        let gap = 12.0;
        let right_w = (avail_w - left_w - gap).max(320.0);

        // Snapshot inputs so no closure needs to capture `self`.
        let metas: Vec<MeetingMeta> = self
            .meetings
            .iter()
            .map(|m| MeetingMeta {
                id: m.id,
                title: m.title.clone(),
                turns: m.segments.len(),
                has_summary: m.summary.is_some(),
            })
            .collect();
        let status = self.ollama_status.clone();
        let url = self.settings.api_base.clone();
        let models = self.ollama_models().to_vec();
        let mut left = LeftState {
            scope: self.scope.clone(),
            prefer: self.settings.prefer_ollama,
            model: pick_model(&self.settings.api_model, &models)
                .unwrap_or_else(|| self.settings.api_model.clone()),
            length: self.settings.summary_length.clone(),
            refresh: false,
        };
        let chat_msgs = self.chat.clone();
        let pending_info = self
            .pending_chat
            .as_ref()
            .map(|p| (p.model.clone(), p.question.clone()));
        let mut input_local = self.chat_input.clone();
        let anim_t = self.anim_t;
        let dark = self.dark;
        let mut send_requested: Option<String> = None;

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Left column.
            ui.allocate_ui_with_layout(
                vec2(left_w, avail_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ScrollArea::vertical()
                        .id_salt("cv_ai_side")
                        .max_height(avail_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(left_w - 4.0);
                            ai_left_panel(
                                ui,
                                pal,
                                left_w - 8.0,
                                &metas,
                                &status,
                                &url,
                                &models,
                                &mut left,
                            );
                        });
                },
            );

            // Right column.
            ui.allocate_ui_with_layout(
                vec2(right_w, avail_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    let mut req = ai_chat_panel(
                        ui,
                        pal,
                        right_w,
                        avail_h,
                        &chat_msgs,
                        pending_info.as_ref(),
                        &mut input_local,
                        &status,
                        &models,
                        &left,
                        anim_t,
                        dark,
                    );
                    if let Some(q) = req.take() {
                        send_requested = Some(q);
                    }
                },
            );
        });

        // Apply left-panel edits.
        let scope_changed = left.scope != self.scope;
        if scope_changed {
            self.scope = left.scope.clone();
        }
        let mut dirty = false;
        if left.prefer != self.settings.prefer_ollama {
            self.settings.prefer_ollama = left.prefer;
            dirty = true;
        }
        if !left.model.is_empty() && left.model != self.settings.api_model && !models.is_empty() {
            self.settings.api_model = left.model.clone();
            dirty = true;
        }
        if left.length != self.settings.summary_length {
            self.settings.summary_length = left.length.clone();
            dirty = true;
        }
        if dirty {
            self.persist();
        }
        if left.refresh {
            self.refresh_ollama();
        }
        self.chat_input = input_local;
        if let Some(q) = send_requested {
            self.send_chat(&q);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ai_left_panel(
    ui: &mut Ui,
    pal: &Palette,
    w: f32,
    metas: &[MeetingMeta],
    status: &OllamaStatus,
    url: &str,
    models: &[String],
    st: &mut LeftState,
) {
    // ---------- Scope card ----------
    Frame::none()
        .fill(pal.surface)
        .rounding(Rounding::same(16.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(w - 28.0);
            ui.horizontal(|ui| {
                ui.label(theme::semi("Notes incluses", 13.5).color(pal.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if tiny_text_button(ui, pal, "Aucune").clicked() {
                        st.scope.clear();
                    }
                    if tiny_text_button(ui, pal, "Toutes").clicked() {
                        st.scope = metas.iter().map(|m| m.id).collect();
                    }
                });
            });
            ui.label(
                theme::semi("L'assistant ne lit que les réunions que vous sélectionnez.", 11.0).color(pal.muted),
            );
            ui.add_space(8.0);
            if metas.is_empty() {
                ui.label(theme::semi("Aucune réunion disponible pour l'instant.", 12.0).color(pal.muted));
            } else {
                for m in metas {
                    let mut checked = st.scope.contains(&m.id);
                    let mut toggle = false;
                    Frame::none()
                        .fill(pal.surface2)
                        .rounding(Rounding::same(10.0))
                        .inner_margin(Margin::symmetric(9.0, 7.0))
                        .show(ui, |ui| {
                            ui.set_width((w - 46.0).max(80.0));
                            ui.horizontal(|ui| {
                                if widgets::checkbox(ui, pal, &mut checked).changed() {
                                    toggle = true;
                                }
                                ui.add_space(2.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    let title_resp = ui.add(
                                        egui::Label::new(theme::semi(elide(&m.title, 25), 12.0).color(pal.text))
                                            .sense(Sense::click()),
                                    );
                                    if title_resp.clicked() {
                                        toggle = true;
                                    }
                                    ui.label(
                                        theme::semi(
                                            format!(
                                                "{} tours · {}",
                                                m.turns,
                                                if m.has_summary { "résumé" } else { "non résumé" }
                                            ),
                                            10.0,
                                        )
                                        .color(pal.muted),
                                    );
                                });
                            });
                        });
                    if toggle {
                        if checked {
                            if !st.scope.contains(&m.id) {
                                st.scope.push(m.id);
                            }
                        } else {
                            st.scope.retain(|x| *x != m.id);
                        }
                    }
                    ui.add_space(5.0);
                }
            }
        });

    ui.add_space(10.0);

    // ---------- Engine card ----------
    let active_api = st.prefer && pick_model(&st.model, models).is_some();
    let api_status_text = match status {
        OllamaStatus::Checking => "Vérification de l'API…".to_string(),
        OllamaStatus::Available(list) if list.is_empty() => "API connectée — aucun modèle listé".to_string(),
        OllamaStatus::Available(list) => format!("API connectée — {} modèle(s) prêt(s)", list.len()),
        OllamaStatus::Unavailable => "Injoignable — repli sur le moteur intégré".to_string(),
    };
    let status_col = match status {
        OllamaStatus::Available(list) if !list.is_empty() => pal.success,
        OllamaStatus::Available(_) => pal.warning_text,
        _ => pal.muted,
    };

    Frame::none()
        .fill(pal.surface)
        .rounding(Rounding::same(16.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(w - 28.0);
            ui.horizontal(|ui| {
                ui.label(theme::semi("Moteur IA", 13.5).color(pal.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    widgets::pill(ui, pal, "PRIVÉ", pal.surface2, pal.muted);
                });
            });
            ui.add_space(8.0);

            // Built-in row.
            ui.horizontal(|ui| {
                widgets::icon_tile(ui, Icon::Spark, 30.0, pal.accent_soft, pal.accent);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(theme::semi("Moteur intégré", 12.3).color(pal.text));
                    ui.label(theme::semi("Fonctionne hors-ligne · zéro configuration", 10.2).color(pal.muted));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !active_api {
                        widgets::pill(ui, pal, "ACTIF", pal.accent_soft, pal.accent);
                    } else {
                        widgets::pill(ui, pal, "PRÊT", pal.surface2, pal.muted);
                    }
                });
            });

            ui.add_space(9.0);
            widgets::divider(ui, pal);
            ui.add_space(9.0);

            // API row.
            ui.horizontal(|ui| {
                widgets::icon_tile(ui, Icon::Refresh, 30.0, pal.surface2, pal.muted);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(theme::semi("API compatible OpenAI", 12.3).color(pal.text));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let (r, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 2.6, status_col);
                        ui.label(theme::semi(api_status_text.clone(), 10.2).color(pal.muted));
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if active_api {
                        widgets::pill(ui, pal, "ACTIF", pal.success_soft, pal.success);
                    }
                });
            });

            ui.add_space(8.0);

            match status {
                OllamaStatus::Available(list) if !list.is_empty() => {
                    let sel = pick_model(&st.model, list).unwrap_or_else(|| st.model.clone());
                    st.model = sel.clone();
                    ui.label(theme::semi("MODÈLE", 9.5).color(pal.muted));
                    ui.add_space(2.0);
                    egui::ComboBox::from_id_salt("cv_ai_model_combo")
                        .width(ui.available_width())
                        .selected_text(theme::semi(sel.clone(), 12.0).color(pal.text))
                        .show_ui(ui, |ui| {
                            ui.set_min_width((w - 60.0).max(160.0));
                            for m in list {
                                if ui.selectable_label(*m == sel, m).clicked() {
                                    st.model = m.clone();
                                }
                            }
                        });
                }
                OllamaStatus::Available(_) => {
                    ui.add(
                        egui::Label::new(
                            theme::semi(
                                "L'API a répondu mais ne liste aucun modèle. Chargez un modèle dans FreeLLMAPI, LM Studio ou llama.cpp, puis cliquez sur Vérifier à nouveau.",
                                10.8,
                            )
                            .color(pal.muted),
                        )
                        .wrap(),
                    );
                }
                OllamaStatus::Unavailable => {
                    ui.add(
                        egui::Label::new(
                            theme::semi(
                                "Configurez un point d'accès en boucle locale (FreeLLMAPI, LM Studio ou llama.cpp) dans les Réglages pour ajouter des réponses génératives. Le moteur intégré sert toujours de repli transparent.",
                                10.8,
                            )
                            .color(pal.muted),
                        )
                        .wrap(),
                    );
                }
                OllamaStatus::Checking => {}
            }

            ui.add_space(8.0);

            // Prefer switch.
            ui.horizontal(|ui| {
                ui.label(theme::semi("Préférer l'API si disponible", 11.3).color(pal.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    widgets::switch(ui, pal, &mut st.prefer);
                });
            });

            ui.add_space(8.0);
            widgets::divider(ui, pal);
            ui.add_space(8.0);

            // Summary length segmented control.
            ui.label(theme::semi("LONGUEUR DU RÉSUMÉ", 9.5).color(pal.muted));
            ui.add_space(4.0);
            segmented(
                ui,
                pal,
                &["short", "medium", "long"],
                &["Court", "Moyen", "Long"],
                &mut st.length,
                ui.available_width(),
            );

            ui.add_space(10.0);
            let endpoint = url.trim_start_matches("http://").trim_end_matches('/');
            ui.horizontal(|ui| {
                if widgets::button_ex(ui, pal, "Vérifier à nouveau", Some(Icon::Refresh), BtnKind::Secondary, true, 30.0, 11.0).clicked() {
                    st.refresh = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::mono(elide(endpoint, 22), 9.6).color(pal.faint));
                });
            });
        });
}

fn tiny_text_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let font = FontId::new(10.8, FontFamily::Name("Semi".into()));
    let tw = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), pal.accent).size().x);
    let (rect, resp) = ui.allocate_exact_size(vec2(tw + 12.0, 22.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, Rounding::same(7.0), pal.accent_soft);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        if resp.hovered() { pal.accent } else { pal.muted },
    );
    if resp.hovered() {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Segmented control used for Short / Medium / Long and elsewhere.
pub(crate) fn segmented(
    ui: &mut Ui,
    pal: &Palette,
    values: &[&str],
    labels: &[&str],
    current: &mut String,
    width: f32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(10.0), pal.surface2);
    let n = values.len().max(1) as f32;
    let seg_w = (rect.width() - 6.0) / n;
    let font = FontId::new(11.2, FontFamily::Name("Semi".into()));
    for (i, (val, lab)) in values.iter().zip(labels.iter()).enumerate() {
        let r = egui::Rect::from_min_size(
            pos2(rect.left() + 3.0 + i as f32 * seg_w, rect.top() + 3.0),
            vec2(seg_w, rect.height() - 6.0),
        );
        let resp = ui.interact(r, ui.id().with(("seg", labels.get(0).copied().unwrap_or(""), i)), Sense::click());
        let active = current.as_str() == *val;
        if active {
            ui.painter().rect_filled(r, Rounding::same(8.0), pal.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, Rounding::same(8.0), alpha(pal.accent, 24));
        }
        let col = if active { pal.on_accent } else { pal.muted };
        let g = ui.painter().layout_no_wrap((*lab).to_string(), font.clone(), col);
        ui.painter().galley(
            pos2(r.center().x - g.size().x * 0.5, r.center().y - g.size().y * 0.5),
            g,
            col,
        );
        if resp.clicked() {
            *current = (*val).to_string();
        }
        if resp.hovered() {
            let _ = resp.on_hover_cursor(CursorIcon::PointingHand);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ai_chat_panel(
    ui: &mut Ui,
    pal: &Palette,
    w: f32,
    h: f32,
    messages: &[ChatMsg],
    pending: Option<&(String, String)>,
    input: &mut String,
    _status: &OllamaStatus,
    models: &[String],
    left: &LeftState,
    anim_t: f32,
    dark: bool,
) -> Option<String> {
    let use_api = left.prefer && pick_model(&left.model, models).is_some();
    let active_model = pick_model(&left.model, models).unwrap_or_else(|| left.model.clone());
    let mut send: Option<String> = None;

    Frame::none()
        .fill(pal.surface)
        .rounding(Rounding::same(18.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(w - 2.0);
            ui.set_min_height(h - 2.0);
            ui.set_max_height(h - 2.0);

            // Chat header.
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                widgets::icon_tile(ui, Icon::Spark, 34.0, pal.accent_soft, pal.accent);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(theme::semi("Interrogez vos notes", 14.5).color(pal.text));
                    ui.label(
                        theme::semi("Les réponses sont composées sur cet ordinateur à partir de vos propres transcriptions.", 10.8)
                            .color(pal.muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(16.0);
                    if use_api {
                        widgets::dot_pill(
                            ui,
                            pal,
                            &format!("API · {}", active_model),
                            pal.success_soft,
                            if dark { pal.success } else { Color32::from_rgb(0x00, 0x7D, 0x63) },
                            pal.success,
                        );
                    } else {
                        widgets::dot_pill(ui, pal, "Moteur intégré", pal.accent_soft, pal.accent, pal.accent);
                    }
                });
            });
            ui.add_space(10.0);
            widgets::divider(ui, pal);

            // Chat messages.
            let remaining_h = ui.available_height();
            let footer_reserve = 142.0;
            let messages_h = (remaining_h - footer_reserve).max(120.0);
            ScrollArea::vertical()
                .id_salt("cv_chat_scroll")
                .max_height(messages_h)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.vertical(|ui| {
                            ui.set_width((w - 34.0).max(200.0));
                            for m in messages {
                                chat_bubble(ui, pal, m, dark, (w - 52.0).max(200.0));
                                ui.add_space(10.0);
                            }
                            if let Some((model, _q)) = pending {
                                typing_bubble(ui, pal, model, anim_t, (w - 52.0).max(200.0));
                                ui.add_space(10.0);
                            }
                        });
                        ui.add_space(4.0);
                    });
                });

            // Quick prompts.
            let pending_now = pending.is_some();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    ui.set_width((w - 28.0).max(200.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for p in QUICK_PROMPTS {
                            let resp = prompt_chip(ui, pal, p, !pending_now);
                            if resp.clicked() && !pending_now {
                                send = Some((*p).to_string());
                            }
                        }
                    });
                });
            });

            ui.add_space(4.0);

            // Composer.
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let composer_w = (w - 62.0).max(180.0);
                Frame::none()
                    .fill(pal.surface2)
                    .rounding(Rounding::same(14.0))
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::symmetric(12.0, 7.0))
                    .show(ui, |ui| {
                        ui.set_width(composer_w - 24.0);
                        ui.horizontal(|ui| {
                            let te = ui.add(
                                TextEdit::singleline(input)
                                    .frame(false)
                                    .hint_text(
                                        egui::RichText::new("Posez une question sur vos réunions… (français ou anglais)")
                                            .color(pal.faint)
                                            .size(12.8),
                                    )
                                    .desired_width(f32::INFINITY)
                                    .font(FontId::new(13.0, FontFamily::Proportional))
                                    .text_color(pal.text)
                                    .margin(Margin::symmetric(0.0, 6.0)),
                            );
                            if te.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !pending_now {
                                let q = input.trim().to_string();
                                if !q.is_empty() {
                                    input.clear();
                                    send = Some(q);
                                }
                            }
                        });
                    });
                let can_send = !pending_now && !input.trim().is_empty();
                if send_round_button(ui, pal, can_send).clicked() && can_send {
                    let q = input.trim().to_string();
                    if !q.is_empty() {
                        input.clear();
                        send = Some(q);
                    }
                }
                ui.add_space(2.0);
            });
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                widgets::icon_widget(ui, Icon::Lock, 11.0, pal.faint);
                ui.add_space(-3.0);
                let note = if pending_now {
                    format!("En attente de {} sur cet appareil…", active_model)
                } else if use_api {
                    format!("API · {} via boucle locale uniquement · repli automatique sur le moteur intégré", active_model)
                } else {
                    "Moteur extractif intégré · sans réseau, sans compte, sans télémétrie".to_string()
                };
                ui.label(theme::semi(note, 10.0).color(pal.faint));
            });
        });

    send
}

fn prompt_chip(ui: &mut Ui, pal: &Palette, label: &str, enabled: bool) -> Response {
    let font = FontId::new(11.0, FontFamily::Name("Semi".into()));
    let tw = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), pal.text).size().x);
    let (rect, resp) = ui.allocate_exact_size(vec2(tw + 22.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    ui.painter().rect_filled(
        rect,
        Rounding::same(14.0),
        if hovered { pal.accent_soft } else { pal.surface2 },
    );
    ui.painter().rect_stroke(
        rect,
        Rounding::same(14.0),
        Stroke::new(1.0_f32, if hovered { alpha(pal.accent, 120) } else { pal.border }),
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        if !enabled {
            pal.faint
        } else if hovered {
            pal.accent
        } else {
            pal.text
        },
    );
    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn send_round_button(ui: &mut Ui, pal: &Palette, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let fill = if !enabled {
        alpha(pal.accent, 80)
    } else if hovered {
        pal.accent_hover
    } else {
        pal.accent
    };
    ui.painter().circle_filled(rect.center(), 18.0, fill);
    widgets::paint_icon(ui.painter(), egui::Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), Icon::Send, pal.on_accent);
    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn chat_bubble(ui: &mut Ui, pal: &Palette, msg: &ChatMsg, dark: bool, max_bubble: f32) {
    match msg.role {
        ChatRole::User => {
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                widgets::avatar(ui, "AM", pal.accent, Color32::WHITE, 26.0);
                ui.add_space(2.0);
                Frame::none()
                    .fill(pal.accent)
                    .rounding(Rounding::same(14.0))
                    .inner_margin(Margin::symmetric(13.0, 9.0))
                    .show(ui, |ui| {
                        ui.set_max_width((max_bubble - 34.0).max(120.0));
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&msg.content)
                                    .size(12.8)
                                    .color(Color32::WHITE),
                            )
                            .wrap(),
                        );
                    });
            });
        }
        ChatRole::Assistant => {
            let (bg, fg) = widgets::avatar_tint(pal, "Assistant IA", dark);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                widgets::avatar(ui, "IA", bg, fg, 26.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    Frame::none()
                        .fill(pal.surface2)
                        .rounding(Rounding::same(14.0))
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .inner_margin(Margin::symmetric(13.0, 9.0))
                        .show(ui, |ui| {
                            ui.set_max_width((max_bubble - 34.0).max(120.0));
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&msg.content)
                                        .size(12.8)
                                        .color(pal.text),
                                )
                                .wrap(),
                            );
                        });
                    if let Some(engine) = &msg.engine {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            widgets::icon_widget(ui, Icon::Lock, 10.5, pal.faint);
                            ui.label(theme::semi(engine.clone(), 9.8).color(pal.faint));
                        });
                    }
                });
            });
        }
    }
}

fn typing_bubble(ui: &mut Ui, pal: &Palette, model: &str, anim_t: f32, _max_bubble: f32) {
    let (bg, fg) = (pal.accent_soft, pal.accent);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        widgets::avatar(ui, "IA", bg, fg, 26.0);
        Frame::none()
            .fill(pal.surface2)
            .rounding(Rounding::same(14.0))
            .stroke(Stroke::new(1.0_f32, pal.border))
            .inner_margin(Margin::symmetric(13.0, 10.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(theme::semi(format!("Réflexion locale avec {}", model), 12.0).color(pal.muted));
                    for i in 0..3 {
                        let phase = (anim_t * 4.5 - i as f32 * 0.55).sin() * 0.5 + 0.5;
                        let (r, _) = ui.allocate_exact_size(vec2(7.0, 15.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 2.4, alpha(pal.accent, (70.0 + 170.0 * phase) as u8));
                    }
                });
            });
    });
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

#[allow(dead_code)]
fn _keep_imports_used(_: &OllamaStatus, _: &Meeting, _: fn(&str) -> String) {
    let _ = model::fmt_duration_long(0);
    let _ = theme::alpha;
}
