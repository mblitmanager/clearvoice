//! Meeting Notes workspace: meetings list, transcript view and
//! on-device summaries (key points, action items with checkboxes, decisions, risks).

use crate::app::{ClearVoiceApp, NotesTab};
use crate::model::{self, Meeting, Segment, Summary};
use crate::theme::{self, alpha, Palette};
use crate::widgets::{self, BtnKind, Icon};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontFamily, FontId, Frame, Layout,
    Margin, Rect, Response, Rounding, ScrollArea, Sense, Stroke, Ui,
};

#[derive(Default)]
struct DetailAction {
    regenerate: bool,
    followup: bool,
    toggle_action: Option<usize>,
    open_import: bool,
}

impl ClearVoiceApp {
    pub(crate) fn notes_page(&mut self, ui: &mut Ui, pal: &Palette) {
        let dark = self.dark;
        let mut open_import = false;
        let mut select_idx: Option<usize> = None;

        // ---------- Page header ----------
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(theme::semi("Notes de réunion", 24.0).color(pal.text));
                ui.label(
                    theme::semi(
                        "Importez et résumez les transcriptions de vos appels — chaque note reste sur cet appareil.",
                        12.5,
                    )
                    .color(pal.muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, pal, "Importer une transcription", Some(Icon::Import), BtnKind::Primary, true).clicked() {
                    open_import = true;
                }
            });
        });

        ui.add_space(10.0);

        // ---------- Split layout ----------
        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let gap = 12.0;
        let list_w = 286.0_f32.min((avail_w * 0.36).max(240.0));
        let detail_w = (avail_w - list_w - gap).max(320.0);
        let mut detail_action = DetailAction::default();

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Left: recordings list.
            ui.allocate_ui_with_layout(vec2(list_w, avail_h), Layout::top_down(Align::LEFT), |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::semi("RÉUNIONS", 10.0).color(pal.faint));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            theme::semi(format!("{} enregistrées", self.meetings.len()), 10.5).color(pal.muted),
                        );
                    });
                });
                ui.add_space(2.0);
                let scroll_h = (ui.available_height() - 4.0).max(80.0);
                ScrollArea::vertical()
                    .id_salt("cv_notes_list")
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(list_w - 8.0);
                        if self.meetings.is_empty() {
                            Frame::none()
                                .fill(pal.surface)
                                .rounding(Rounding::same(14.0))
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .inner_margin(Margin::same(16.0))
                                .show(ui, |ui| {
                                    ui.label(theme::semi("Aucune réunion pour l'instant", 13.0).color(pal.text));
                                    ui.add_space(3.0);
                                    ui.add(
                                        egui::Label::new(
                                            theme::semi(
                                                "Importez une transcription pour créer votre première note.",
                                                11.5,
                                            )
                                            .color(pal.muted),
                                        )
                                        .wrap(),
                                    );
                                });
                        }
                        for i in 0..self.meetings.len() {
                            let resp = meeting_card(
                                ui,
                                pal,
                                &self.meetings[i],
                                i == self.selected_meeting,
                                list_w - 8.0,
                            );
                            if resp.clicked() {
                                select_idx = Some(i);
                            }
                            ui.add_space(8.0);
                        }
                    });
            });

            // Right: selected meeting.
            ui.allocate_ui_with_layout(vec2(detail_w, avail_h), Layout::top_down(Align::LEFT), |ui| {
                if self.meetings.is_empty() {
                    Frame::none()
                        .fill(pal.surface)
                        .rounding(Rounding::same(18.0))
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .inner_margin(Margin::same(24.0))
                        .show(ui, |ui| {
                            ui.set_width(detail_w - 48.0);
                            ui.set_min_height(avail_h - 48.0);
                            ui.vertical_centered(|ui| {
                                ui.add_space(80.0);
                                widgets::icon_tile(ui, Icon::Notes, 52.0, pal.accent_soft, pal.accent);
                                ui.add_space(10.0);
                                ui.label(theme::semi("Vos notes apparaîtront ici", 16.0).color(pal.text));
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        theme::semi(
                                            "Importez une transcription existante pour la consulter et obtenir un résumé local.",
                                            12.0,
                                        )
                                        .color(pal.muted),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(12.0);
                                if widgets::button(ui, pal, "Importer une transcription", Some(Icon::Import), BtnKind::Primary, true).clicked() {
                                    detail_action.open_import = true;
                                }
                            });
                        });
                } else {
                    detail_action = self.meeting_detail(ui, pal, detail_w, avail_h, dark);
                }
            });
        });

        if let Some(i) = select_idx {
            self.selected_meeting = i;
            self.persist();
        }
        if open_import || detail_action.open_import {
            self.import_open = true;
            self.import_error = None;
        }
        if detail_action.regenerate {
            self.summarize_selected();
        }
        if let Some(ai) = detail_action.toggle_action {
            let idx = self.selected_meeting;
            if let Some(m) = self.meetings.get_mut(idx) {
                if let Some(sum) = m.summary.as_mut() {
                    if let Some(item) = sum.action_items.get_mut(ai) {
                        item.done = !item.done;
                    }
                }
            }
            self.persist();
        }
        if detail_action.followup {
            let idx = self.selected_meeting;
            self.draft_followup(idx);
        }
    }

    fn meeting_detail(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        detail_w: f32,
        avail_h: f32,
        dark: bool,
    ) -> DetailAction {
        let mut action = DetailAction::default();
        let idx = self.selected_meeting.min(self.meetings.len().saturating_sub(1));
        let meeting = &self.meetings[idx];
        let title = meeting.title.clone();
        let date = meeting.date.clone();
        let duration = model::fmt_duration_long(meeting.duration_secs);
        let source = meeting.source.clone();
        let summary = meeting.summary.clone();
        let segs: Vec<Segment> = meeting.segments.clone();
        let words = meeting.words();
        let speaker_count = meeting.speakers().len();
        let tab = self.notes_tab;

        Frame::none()
            .fill(pal.surface)
            .rounding(Rounding::same(18.0))
            .stroke(Stroke::new(1.0_f32, pal.border))
            .inner_margin(Margin::same(16.0))
            .show(ui, |ui| {
                ui.set_width(detail_w - 32.0);
                ui.set_min_height(avail_h - 32.0);
                ui.set_max_height(avail_h - 32.0);

                // Header row.
                ui.horizontal(|ui| {
                    let btn_area = 236.0;
                    let title_w = (ui.available_width() - btn_area).max(160.0);
                    ui.allocate_ui_with_layout(vec2(title_w, 46.0), Layout::top_down(Align::LEFT), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(
                            egui::Label::new(theme::semi(elide(&title, 34), 17.5).color(pal.text))
                                .truncate(),
                        );
                        ui.label(
                            theme::semi(format!("{} · {} · {}", date, duration, source), 11.0)
                                .color(pal.muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let can_regen = !segs.is_empty();
                        if widgets::button_ex(
                            ui,
                            pal,
                            "Suivi",
                            Some(Icon::Doc),
                            BtnKind::Secondary,
                            true,
                            32.0,
                            11.5,
                        )
                        .clicked()
                        {
                            action.followup = true;
                        }
                        if widgets::button_ex(
                            ui,
                            pal,
                            "Re-résumer",
                            Some(Icon::Refresh),
                            BtnKind::Soft,
                            can_regen,
                            32.0,
                            11.5,
                        )
                        .clicked()
                        {
                            action.regenerate = true;
                        }
                    });
                });

                ui.add_space(10.0);

                // Tabs.
                let mut clicked_tab: Option<NotesTab> = None;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let summary_label = "Résumé";
                    let transcript_label = format!("Transcription · {}", segs.len());
                    let (rect, _) = ui.allocate_exact_size(
                        vec2(
                            (ui.fonts(|f| {
                                f.layout_no_wrap(summary_label.into(), FontId::new(12.0, FontFamily::Name("Semi".into())), Color32::WHITE)
                                    .size()
                                    .x
                            }) + ui.fonts(|f| {
                                f.layout_no_wrap(transcript_label.clone(), FontId::new(12.0, FontFamily::Name("Semi".into())), Color32::WHITE)
                                    .size()
                                    .x
                            }) + 52.0)
                                .max(190.0),
                            34.0,
                        ),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(rect, Rounding::same(10.0), pal.surface2);
                    let tab_w = rect.width() / 2.0;
                    let r1 = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(tab_w - 4.0, rect.height() - 6.0));
                    let r2 = Rect::from_min_size(pos2(rect.left() + tab_w + 1.0, rect.top() + 3.0), vec2(tab_w - 4.0, rect.height() - 6.0));
                    let resp1 = ui.interact(r1, ui.id().with("tab_summary"), Sense::click());
                    let resp2 = ui.interact(r2, ui.id().with("tab_transcript"), Sense::click());
                    if tab == NotesTab::Summary {
                        ui.painter().rect_filled(r1, Rounding::same(8.0), pal.surface);
                        ui.painter().rect_stroke(r1, Rounding::same(8.0), Stroke::new(1.0_f32, pal.border));
                    } else if resp1.hovered() {
                        ui.painter().rect_filled(r1, Rounding::same(8.0), alpha(pal.surface, 120));
                    }
                    if tab == NotesTab::Transcript {
                        ui.painter().rect_filled(r2, Rounding::same(8.0), pal.surface);
                        ui.painter().rect_stroke(r2, Rounding::same(8.0), Stroke::new(1.0_f32, pal.border));
                    } else if resp2.hovered() {
                        ui.painter().rect_filled(r2, Rounding::same(8.0), alpha(pal.surface, 120));
                    }
                    let font = FontId::new(12.0, FontFamily::Name("Semi".into()));
                    let g1 = ui.painter().layout_no_wrap(summary_label.into(), font.clone(), if tab == NotesTab::Summary { pal.accent } else { pal.muted });
                    ui.painter().galley(pos2(r1.center().x - g1.size().x * 0.5, r1.center().y - g1.size().y * 0.5), g1, if tab == NotesTab::Summary { pal.accent } else { pal.muted });
                    let g2 = ui.painter().layout_no_wrap(transcript_label, font, if tab == NotesTab::Transcript { pal.accent } else { pal.muted });
                    ui.painter().galley(pos2(r2.center().x - g2.size().x * 0.5, r2.center().y - g2.size().y * 0.5), g2, if tab == NotesTab::Transcript { pal.accent } else { pal.muted });
                    if resp1.clicked() {
                        clicked_tab = Some(NotesTab::Summary);
                    }
                    if resp2.clicked() {
                        clicked_tab = Some(NotesTab::Transcript);
                    }
                });
                if let Some(t) = clicked_tab {
                    self.notes_tab = t;
                }
                let tab = self.notes_tab;

                ui.add_space(8.0);

                // Scrollable content.
                let content_h = ui.available_height().max(120.0);
                ScrollArea::vertical()
                    .id_salt("cv_meeting_detail")
                    .max_height(content_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if tab == NotesTab::Summary {
                            match &summary {
                                None => {
                                    empty_summary_state(
                                        ui,
                                        pal,
                                        !segs.is_empty(),
                                        &mut action,
                                    );
                                }
                                Some(sum) => {
                                    summary_tab(
                                        ui,
                                        pal,
                                        sum,
                                        &mut action,
                                    );
                                }
                            }
                        } else {
                            transcript_tab(
                                ui,
                                pal,
                                &segs,
                                words,
                                speaker_count,
                                dark,
                                &mut action,
                            );
                        }
                        ui.add_space(12.0);
                    });
            });
        action
    }
}

fn empty_summary_state(ui: &mut Ui, pal: &Palette, has_transcript: bool, action: &mut DetailAction) {
    ui.add_space(18.0);
    Frame::none()
        .fill(pal.surface2)
        .rounding(Rounding::same(14.0))
        .inner_margin(Margin::same(22.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                widgets::icon_tile(ui, Icon::Spark, 46.0, pal.accent_soft, pal.accent);
                ui.add_space(10.0);
                ui.label(
                    theme::semi(
                        if has_transcript { "Pas encore de résumé" } else { "Rien à résumer pour l'instant" },
                        15.0,
                    )
                    .color(pal.text),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        theme::semi(
                            if has_transcript {
                                "Générez les points clés, actions, décisions et risques avec le moteur intégré sur cet appareil. Cela prend un instant et vos notes ne sont jamais envoyées."
                            } else {
                                "Importez une transcription depuis un appel. Le moteur intégré la résumera ensuite sur cet appareil."
                            },
                            12.0,
                        )
                        .color(pal.muted),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);
                if has_transcript {
                    if widgets::button(ui, pal, "Générer le résumé", Some(Icon::Spark), BtnKind::Primary, true).clicked() {
                        action.regenerate = true;
                    }
                } else if widgets::button(ui, pal, "Importer une transcription", Some(Icon::Import), BtnKind::Primary, true).clicked() {
                    action.open_import = true;
                }
            });
        });
}

fn section_title(ui: &mut Ui, pal: &Palette, title: &str, badge: Option<(String, Color32, Color32)>) {
    ui.horizontal(|ui| {
        ui.label(theme::semi(title, 13.0).color(pal.text));
        if let Some((txt, bg, fg)) = badge {
            widgets::pill(ui, pal, &txt, bg, fg);
        }
    });
}

fn summary_tab(ui: &mut Ui, pal: &Palette, sum: &Summary, action: &mut DetailAction) {
    // Overview panel.
    Frame::none()
        .fill(pal.accent_soft)
        .rounding(Rounding::same(12.0))
        .stroke(Stroke::new(1.0_f32, alpha(pal.accent, 45)))
        .inner_margin(Margin::symmetric(13.0, 11.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::icon_widget(ui, Icon::Spark, 13.0, pal.accent);
                ui.add_space(-3.0);
                ui.label(theme::semi("VUE D'ENSEMBLE", 9.8).color(pal.accent));
            });
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(theme::semi(&sum.overview, 12.8).color(pal.text)).wrap(),
            );
        });

    ui.add_space(12.0);

    // Key points.
    section_title(
        ui,
        pal,
        "Points clés",
        Some((format!("{}", sum.bullets.len()), pal.surface2, pal.muted)),
    );
    ui.add_space(5.0);
    if sum.bullets.is_empty() {
        ui.label(theme::semi("Aucun point clé n'a pu être extrait de cette transcription.", 12.0).color(pal.muted));
    } else {
        for b in &sum.bullets {
            bullet_row(ui, pal, pal.accent, b, 12.5, 18.0);
            ui.add_space(4.0);
        }
    }

    ui.add_space(10.0);

    // Action items.
    let done_count = sum.action_items.iter().filter(|a| a.done).count();
    section_title(
        ui,
        pal,
        "Actions à mener",
        Some((
            format!("{}/{} faites", done_count, sum.action_items.len()),
            if done_count == sum.action_items.len() && !sum.action_items.is_empty() {
                pal.success_soft
            } else {
                pal.accent_soft
            },
            if done_count == sum.action_items.len() && !sum.action_items.is_empty() {
                pal.success
            } else {
                pal.accent
            },
        )),
    );
    ui.add_space(5.0);
    if sum.action_items.is_empty() {
        ui.label(theme::semi("Aucune action explicite n'a été relevée.", 12.0).color(pal.muted));
    } else {
        for (i, item) in sum.action_items.iter().enumerate() {
            let mut done = item.done;
            ui.horizontal_top(|ui| {
                ui.add_space(1.0);
                let chk = widgets::checkbox(ui, pal, &mut done);
                if chk.clicked() || done != item.done {
                    action.toggle_action = Some(i);
                }
                ui.add_space(2.0);
                let text = if done {
                    theme::semi(&item.text, 12.3).color(pal.faint).strikethrough()
                } else {
                    theme::semi(&item.text, 12.3).color(pal.text)
                };
                let resp = ui.add(egui::Label::new(text).wrap());
                let _ = resp;
            });
            ui.add_space(4.0);
        }
    }

    ui.add_space(8.0);

    // Decisions / Risks columns.
    ui.columns(2, |cols| {
        mini_summary_card(
            &mut cols[0],
            pal,
            "Décisions",
            Icon::Check,
            pal.success,
            pal.success_soft,
            &sum.decisions,
            "Aucune décision relevée.",
        );
        mini_summary_card(
            &mut cols[1],
            pal,
            "Risques et points de vigilance",
            Icon::Warn,
            pal.warning_text,
            pal.warning_soft,
            &sum.risks,
            "Aucun risque ni point de vigilance signalé.",
        );
    });

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        widgets::icon_widget(ui, Icon::Lock, 12.0, pal.faint);
        ui.add_space(-3.0);
        ui.label(
            theme::semi(
                format!(
                    "{} · généré {} · rien n'a quitté cet appareil",
                    sum.engine, sum.generated_at
                ),
                10.3,
            )
            .color(pal.faint),
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn mini_summary_card(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    icon: Icon,
    fg: Color32,
    bg: Color32,
    items: &[String],
    empty: &str,
) {
    let w = ui.available_width();
    Frame::none()
        .fill(pal.surface2)
        .rounding(Rounding::same(12.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::same(11.0))
        .show(ui, |ui| {
            ui.set_width((w - 22.0).max(60.0));
            ui.set_min_height(46.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                ui.painter().rect_filled(rect, Rounding::same(7.0), bg);
                widgets::paint_icon(ui.painter(), rect.shrink(5.0), icon, fg);
                ui.add_space(1.0);
                ui.label(theme::semi(title, 12.0).color(pal.text));
            });
            ui.add_space(5.0);
            if items.is_empty() {
                ui.add(egui::Label::new(theme::semi(empty, 11.3).color(pal.muted)).wrap());
            } else {
                for (i, it) in items.iter().take(5).enumerate() {
                    if i > 0 {
                        ui.add_space(4.0);
                    }
                    bullet_row(ui, pal, fg, it, 11.4, 13.0);
                }
            }
        });
}

fn bullet_row(ui: &mut Ui, pal: &Palette, dot: Color32, text: &str, font_size: f32, row_min_h: f32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(vec2(9.0, row_min_h), Sense::hover());
        ui.painter().circle_filled(pos2(r.center().x, r.top() + 7.0), 2.8, dot);
        ui.add(egui::Label::new(theme::semi(text, font_size).color(pal.text)).wrap());
    });
}

fn transcript_tab(
    ui: &mut Ui,
    pal: &Palette,
    segs: &[Segment],
    words: usize,
    speaker_count: usize,
    dark: bool,
    action: &mut DetailAction,
) {
    if segs.is_empty() {
        ui.add_space(14.0);
        Frame::none()
            .fill(pal.surface2)
            .rounding(Rounding::same(14.0))
            .inner_margin(Margin::same(22.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    widgets::icon_tile(ui, Icon::Mic, 46.0, pal.accent_soft, pal.accent);
                    ui.add_space(10.0);
                    ui.label(theme::semi("Aucune transcription pour l'instant", 15.0).color(pal.text));
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            theme::semi(
                                "Importez une transcription pour consulter la conversation ici.",
                                12.0,
                            )
                            .color(pal.muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    if widgets::button(ui, pal, "Importer une transcription", Some(Icon::Import), BtnKind::Primary, true).clicked() {
                        action.open_import = true;
                    }
                });
            });
        return;
    }

    ui.horizontal(|ui| {
        ui.label(theme::semi("TRANSCRIPTION", 10.0).color(pal.faint));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                theme::semi(
                    format!("{} tours · {} locuteurs · {} mots", segs.len(), speaker_count, words),
                    10.5,
                )
                .color(pal.muted),
            );
        });
    });
    ui.add_space(4.0);

    let total = segs.len();
    for (i, seg) in segs.iter().enumerate() {
        let is_last = i + 1 == total;
        let (bg, fg) = widgets::avatar_tint(pal, &seg.speaker, dark);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // Timestamp column.
            let (tr, _) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::hover());
            ui.painter().text(
                pos2(tr.right(), tr.center().y),
                Align2::RIGHT_CENTER,
                model::fmt_clock(seg.start),
                FontId::new(10.2, FontFamily::Monospace),
                pal.faint,
            );
            widgets::avatar(ui, &widgets::initials(&seg.speaker), bg, fg, 28.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.label(theme::semi(seg.speaker.clone(), 12.0).color(pal.text));
                });
                ui.add(
                    egui::Label::new(theme::semi(seg.text.clone(), 12.6).color(pal.text)).wrap(),
                );
            });
        });
        if !is_last {
            ui.add_space(8.0);
            // Light separator aligned with the text column.
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            let x0 = r.left() + 84.0;
            ui.painter().line_segment([pos2(x0, r.top()), pos2(r.right(), r.top())], Stroke::new(1.0_f32, alpha(pal.border, 170)));
            ui.add_space(8.0);
        }
    }
}

fn meeting_card(
    ui: &mut Ui,
    pal: &Palette,
    m: &Meeting,
    selected: bool,
    w: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 92.0), Sense::click());
    let hovered = resp.hovered();
    let p = ui.painter();
    let bg = if selected {
        pal.accent_soft
    } else if hovered {
        pal.surface2
    } else {
        pal.surface
    };
    p.rect_filled(rect, Rounding::same(14.0), bg);
    let border = if selected {
        alpha(pal.accent, 130)
    } else if hovered {
        pal.border_strong
    } else {
        pal.border
    };
    p.rect_stroke(rect, Rounding::same(14.0), Stroke::new(if selected { 1.3_f32 } else { 1.0_f32 }, border));
    if selected {
        let marker = Rect::from_center_size(pos2(rect.left() + 0.0, rect.center().y), vec2(3.0, 34.0));
        p.rect_filled(marker, Rounding::same(1.5), pal.accent);
    }

    let title_col = if selected { pal.accent } else { pal.text };
    p.text(
        pos2(rect.left() + 14.0, rect.top() + 21.0),
        Align2::LEFT_CENTER,
        elide(&m.title, 26),
        FontId::new(12.8, FontFamily::Name("Semi".into())),
        title_col,
    );
    p.text(
        pos2(rect.left() + 14.0, rect.top() + 39.5),
        Align2::LEFT_CENTER,
        elide(&format!("{} · {}", m.date, model::fmt_duration_long(m.duration_secs)), 34),
        FontId::new(10.3, FontFamily::Name("Semi".into())),
        pal.muted,
    );

    // Bottom chips.
    let chip_y = rect.bottom() - 18.5;
    let speaker_count = m.speakers().len();
    let p = ui.painter();
    let mut x = rect.left() + 14.0;
    let chip_bg = if selected { alpha(pal.accent, 22) } else { pal.surface2 };
    let chip_fg = if selected { pal.accent } else { pal.muted };
    x += chip(p, x, chip_y, &format!("{} locuteurs", speaker_count), chip_bg, chip_fg) + 6.0;
    let (done, total) = m.action_progress();
    if total > 0 {
        let bg = if selected { alpha(pal.accent, 28) } else { pal.success_soft };
        let fg = if selected { pal.accent } else { pal.success };
        let _ = chip(p, x, chip_y, &format!("{}/{} actions", done, total), bg, fg);
    } else if m.summary.is_some() {
        let _ = chip(p, x, chip_y, "Résumé prêt", chip_bg, chip_fg);
    } else {
        let _ = chip(p, x, chip_y, "Non résumé", chip_bg, chip_fg);
    }

    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn chip(p: &egui::Painter, x: f32, cy: f32, text: &str, bg: Color32, fg: Color32) -> f32 {
    let galley = p.layout_no_wrap(
        text.to_owned(),
        FontId::new(9.6, FontFamily::Name("Semi".into())),
        fg,
    );
    let w = galley.size().x + 14.0;
    let r = Rect::from_min_size(pos2(x, cy - 9.5), vec2(w, 19.0));
    p.rect_filled(r, Rounding::same(9.5), bg);
    p.galley(
        pos2(x + 7.0, cy - galley.size().y * 0.5),
        galley,
        fg,
    );
    w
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
