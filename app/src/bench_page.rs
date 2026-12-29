//! Banc d'essai : enregistrement de la voix, débruitage RNNoise hors ligne et écoute A/B.
//!
//! L'utilisateur choisit une durée, parle dans le microphone sélectionné, puis peut
//! écouter l'enregistrement brut ou la sortie débruitée par RNNoise. Tout reste en
//! mémoire : aucun fichier audio n'est écrit sur le disque.

use crate::app::ClearVoiceApp;
use crate::assistant::segmented;
use crate::noise::{auto_playback_gain, db_to_linear, TakeAnalysis};
use crate::theme::{self, alpha, Palette};
use crate::widgets::{self, BtnKind, Icon};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontFamily, FontId, Frame, Layout, Margin, Rounding,
    Sense, Stroke, Ui,
};
use std::sync::mpsc;
use std::time::Duration;

/// Which buffer is currently being played back on the test bench.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BenchPlayKind {
    Original,
    Denoised,
}

/// A finished take: the raw microphone signal and its offline RNNoise output.
#[derive(Clone)]
pub struct BenchTake {
    pub raw: Vec<f32>,
    pub denoised: Vec<f32>,
    pub sample_rate: u32,
    pub duration_secs: f32,
    pub removed_pct: f32,
    pub vad: f32,
    pub in_rms: f32,
    pub out_rms: f32,
    pub noise_level: u8,
}

impl BenchTake {
    pub fn from_parts(raw: Vec<f32>, noise_level: u8, analysis: TakeAnalysis) -> Self {
        Self {
            raw,
            denoised: analysis.denoised,
            sample_rate: analysis.sample_rate,
            duration_secs: analysis.duration_secs,
            removed_pct: analysis.removed_pct,
            vad: analysis.vad,
            in_rms: analysis.in_rms,
            out_rms: analysis.out_rms,
            noise_level,
        }
    }

    /// Process a raw take synchronously (used by tests and the screenshot QA hook).
    #[allow(dead_code)]
    pub fn from_raw(raw: Vec<f32>, sample_rate: u32, noise_level: u8) -> Self {
        let analysis = crate::noise::analyze_take(&raw, sample_rate, noise_level);
        Self::from_parts(raw, noise_level, analysis)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BenchAction {
    None,
    Record,
    StopRecord,
    CancelRecord,
    Play(BenchPlayKind),
    StopPlayback,
}

impl ClearVoiceApp {
    pub(crate) fn start_bench_recording(&mut self) {
        if self.bench_recorder.is_some() || self.bench_pending.is_some() {
            return;
        }
        self.stop_bench_playback();
        if self.noise.is_some() {
            self.stop_noise_engine();
        }
        self.bench_error = None;
        match crate::noise::Recorder::start(&self.settings.device_mic, self.bench_duration) {
            Ok(rec) => {
                self.bench_recorder = Some(rec);
                self.bench_take = None;
            }
            Err(e) => {
                eprintln!("bench recorder: {e}");
                self.bench_error = Some(e.clone());
                self.toast(format!("Microphone indisponible : {e}"));
            }
        }
    }

    pub(crate) fn stop_bench_recording(&mut self) {
        let Some(rec) = self.bench_recorder.take() else {
            return;
        };
        match rec.finish() {
            Ok(audio) => {
                if audio.samples.len() < (audio.sample_rate as usize / 3).max(1) {
                    self.bench_error =
                        Some("Enregistrement trop court — parlez au moins une seconde.".into());
                    return;
                }
                self.bench_error = None;
                self.stop_bench_playback();
                let level = self.settings.noise_level;
                let (tx, rx) = mpsc::channel::<Result<BenchTake, String>>();
                let spawned = std::thread::Builder::new()
                    .name("cv-bench-analyze".into())
                    .spawn(move || {
                        let analysis =
                            crate::noise::analyze_take(&audio.samples, audio.sample_rate, level);
                        let take = BenchTake::from_parts(audio.samples, level, analysis);
                        let _ = tx.send(Ok(take));
                    });
                match spawned {
                    Ok(_) => self.bench_pending = Some(rx),
                    Err(e) => {
                        let msg = format!("Impossible de lancer le traitement audio : {e}");
                        self.bench_error = Some(msg.clone());
                        self.toast(msg);
                    }
                }
            }
            Err(e) => {
                eprintln!("bench recorder finish: {e}");
                self.bench_error = Some(e.clone());
                self.toast(format!("Enregistrement impossible : {e}"));
            }
        }
    }

    pub(crate) fn cancel_bench_recording(&mut self) {
        self.bench_recorder = None;
    }

    pub(crate) fn stop_bench_playback(&mut self) {
        if let Some((pb, _)) = self.bench_playing.take() {
            pb.stop();
        }
    }

    pub(crate) fn play_bench(&mut self, kind: BenchPlayKind) {
        if let Some((_, current)) = self.bench_playing.as_ref() {
            if *current == kind {
                self.stop_bench_playback();
                return;
            }
        }
        self.stop_bench_playback();
        let (samples, sample_rate) = match self.bench_take.as_ref() {
            Some(take) => {
                let buf = match kind {
                    BenchPlayKind::Original => &take.raw,
                    BenchPlayKind::Denoised => &take.denoised,
                };
                (buf.clone(), take.sample_rate)
            }
            None => return,
        };
        if samples.is_empty() {
            return;
        }
        if self.noise.is_some() {
            self.stop_noise_engine();
        }
        let gain = boost_gain(&self.bench_boost, &samples);
        match crate::noise::Playback::start(
            &samples,
            sample_rate,
            &self.settings.device_speaker,
            gain,
        ) {
            Ok(pb) => {
                self.bench_error = None;
                self.bench_playing = Some((pb, kind));
            }
            Err(e) => {
                eprintln!("bench playback: {e}");
                self.bench_error = Some(e.clone());
                self.toast(format!("Lecture impossible : {e}"));
            }
        }
    }

    /// Called from `tick`: polls the recorder, the offline analysis worker and playback.
    pub(crate) fn poll_bench(&mut self, ctx: &egui::Context) {
        if let Some(rec) = self.bench_recorder.as_ref() {
            if rec.elapsed() >= rec.max_secs() - 0.001 || !rec.is_active() {
                self.stop_bench_recording();
            } else {
                ctx.request_repaint_after(Duration::from_millis(33));
            }
        }

        let ev: Option<Result<BenchTake, String>> = match self.bench_pending.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Le traitement audio s'est arrêté de façon inattendue".into()))
                }
            },
            None => None,
        };
        if let Some(res) = ev {
            self.bench_pending = None;
            match res {
                Ok(take) => {
                    self.bench_take = Some(take);
                    self.toast(
                        "Enregistrement prêt · écoutez l'original ou la sortie débruitée",
                    );
                }
                Err(e) => {
                    eprintln!("bench analyze: {e}");
                    self.bench_error = Some(e.clone());
                    self.toast(format!("Traitement audio impossible : {e}"));
                }
            }
        } else if self.bench_pending.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }

        let finished = match self.bench_playing.as_ref() {
            Some((pb, _)) => !pb.is_playing(),
            None => false,
        };
        if finished {
            self.bench_playing = None;
        } else if self.bench_playing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    pub(crate) fn bench_page(&mut self, ui: &mut Ui, pal: &Palette) {
        let mut action = BenchAction::None;
        let mut new_duration: Option<f32> = None;
        let mut boost_sel = self.bench_boost.clone();
        let boost_mode = self.bench_boost.clone();

        egui::ScrollArea::vertical()
            .id_salt("cv_bench_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

        // ---------- Header ----------
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(theme::semi("Banc d'essai", 24.0).color(pal.text));
                ui.label(
                    theme::semi(
                        "Enregistrez votre voix, boostez-la si besoin, puis écoutez l'original et la sortie débruitée.",
                        12.5,
                    )
                    .color(pal.muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::dot_pill(
                    ui,
                    pal,
                    "Traitement local · RNNoise",
                    pal.surface,
                    pal.muted,
                    pal.accent,
                );
            });
        });

        ui.add_space(12.0);

        let rec_state = self
            .bench_recorder
            .as_ref()
            .map(|r| (r.elapsed(), r.max_secs(), r.level()));
        let processing = self.bench_pending.is_some();
        let has_take = self.bench_take.is_some();
        let mut dur_sel = format!("{}", self.bench_duration.round() as i32);
        let anim_t = self.anim_t;

        // ---------- Recording card ----------
        Frame::none()
            .fill(pal.surface)
            .rounding(Rounding::same(18.0))
            .stroke(Stroke::new(1.0_f32, pal.border))
            .inner_margin(Margin::same(16.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::icon_tile(ui, Icon::Mic, 36.0, pal.accent_soft, pal.accent);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(theme::semi("Enregistrement", 15.5).color(pal.text));
                        ui.label(
                            theme::semi(
                                "Un court message suffit : parlez normalement, avec le bruit de fond habituel.",
                                11.5,
                            )
                            .color(pal.muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if rec_state.is_some() {
                            widgets::dot_pill(
                                ui,
                                pal,
                                "Enregistrement",
                                pal.danger_soft,
                                pal.danger,
                                pal.danger,
                            );
                        } else if processing {
                            widgets::dot_pill(
                                ui,
                                pal,
                                "Traitement",
                                pal.accent_soft,
                                pal.accent,
                                pal.accent,
                            );
                        } else if has_take {
                            widgets::dot_pill(
                                ui,
                                pal,
                                "Prêt à écouter",
                                pal.success_soft,
                                pal.success,
                                pal.success,
                            );
                        } else {
                            widgets::dot_pill(ui, pal, "En attente", pal.surface2, pal.muted, pal.faint);
                        }
                    });
                });

                ui.add_space(10.0);

                let half = (ui.available_width() - 10.0) / 2.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    device_chip(
                        ui,
                        pal,
                        half,
                        Icon::Mic,
                        "MICROPHONE",
                        &self.settings.device_mic,
                    );
                    device_chip(
                        ui,
                        pal,
                        half,
                        Icon::Speaker,
                        "HAUT-PARLEUR",
                        &self.settings.device_speaker,
                    );
                });

                ui.add_space(10.0);

                if let Some((elapsed, max_secs, level)) = rec_state {
                    let pulse = 0.5 + 0.5 * (anim_t * 5.0).sin();
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                        ui.painter().circle_filled(
                            r.center(),
                            6.5,
                            alpha(pal.danger, (60.0 + 120.0 * pulse) as u8),
                        );
                        ui.painter().circle_filled(r.center(), 3.6, pal.danger);
                        ui.add_space(2.0);
                        ui.label(
                            theme::semi(
                                format!(
                                    "Enregistrement en cours… {:.1} s / {:.0} s",
                                    elapsed, max_secs
                                ),
                                13.5,
                            )
                            .color(pal.text),
                        );
                    });
                    ui.add_space(8.0);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, Rounding::same(6.0), pal.surface2);
                    let frac = level.clamp(0.03, 1.0);
                    let fill =
                        egui::Rect::from_min_size(rect.min, vec2(rect.width() * frac, rect.height()));
                    p.rect_filled(fill, Rounding::same(6.0), alpha(pal.danger, 200));
                    ui.add_space(6.0);
                    ui.label(
                        theme::semi(
                            "Parlez à voix normale : le témoin doit bouger avec votre voix.",
                            10.8,
                        )
                        .color(pal.muted),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if widgets::button(
                            ui,
                            pal,
                            "Arrêter et traiter",
                            Some(Icon::Stop),
                            BtnKind::Danger,
                            true,
                        )
                        .clicked()
                        {
                            action = BenchAction::StopRecord;
                        }
                        if widgets::button(ui, pal, "Annuler", None, BtnKind::Secondary, true).clicked()
                        {
                            action = BenchAction::CancelRecord;
                        }
                    });
                } else if processing {
                    let dots = ((anim_t * 3.0) as usize) % 4;
                    ui.horizontal(|ui| {
                        ui.label(
                            theme::semi(
                                format!("Traitement RNNoise en cours{}", ".".repeat(dots.max(1))),
                                13.5,
                            )
                            .color(pal.text),
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        theme::semi(
                            "Le débruitage s'exécute localement sur votre enregistrement.",
                            11.0,
                        )
                        .color(pal.muted),
                    );
                } else {
                    ui.horizontal(|ui| {
                        ui.label(theme::semi("Durée d'enregistrement", 12.0).color(pal.text));
                        ui.add_space(2.0);
                        ui.allocate_ui_with_layout(
                            vec2(220.0, 32.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                segmented(
                                    ui,
                                    pal,
                                    &["15", "30", "60"],
                                    &["15 s", "30 s", "60 s"],
                                    &mut dur_sel,
                                    220.0,
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let label = if has_take {
                                "Réenregistrer"
                            } else {
                                "Enregistrer ma voix"
                            };
                            if widgets::button(ui, pal, label, Some(Icon::Record), BtnKind::Primary, true)
                                .clicked()
                            {
                                action = BenchAction::Record;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    // Voice boost for playback: quiet takes are barely audible at raw level.
                    ui.horizontal(|ui| {
                        widgets::icon_tile(ui, Icon::Speaker, 26.0, pal.accent_soft, pal.accent);
                        ui.add_space(2.0);
                        ui.label(theme::semi("Boost de la voix", 12.0).color(pal.text));
                        ui.add_space(2.0);
                        ui.allocate_ui_with_layout(
                            vec2(360.0, 32.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                segmented(
                                    ui,
                                    pal,
                                    &["auto", "0", "12", "24"],
                                    &["Auto", "Normal", "+12 dB", "+24 dB"],
                                    &mut boost_sel,
                                    360.0,
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let hint = match boost_sel.as_str() {
                                "auto" => "Normalise les prises faibles (jusqu'à +40 dB, limiteur intégré)",
                                "12" => "Gain fixe +12 dB à la lecture",
                                "24" => "Gain fixe +24 dB à la lecture",
                                _ => "Aucun boost : volume brut du micro",
                            };
                            ui.label(theme::semi(hint, 10.5).color(pal.muted));
                        });
                    });
                    ui.add_space(6.0);
                    ui.label(
                        theme::semi(
                            "L'enregistrement reste en mémoire uniquement : aucun fichier audio n'est écrit sur le disque.",
                            10.8,
                        )
                        .color(pal.muted),
                    );
                }

                if let Some(err) = &self.bench_error {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        widgets::icon_widget(ui, Icon::Warn, 14.0, pal.danger);
                        ui.add_space(-2.0);
                        ui.label(theme::semi(err.clone(), 11.2).color(pal.danger));
                    });
                }

                if let Some(take) = self.bench_take.as_ref() {
                    ui.add_space(12.0);
                    widgets::divider(ui, pal);
                    ui.add_space(10.0);
                    let gap = 10.0;
                    let tw = (ui.available_width() - gap * 3.0) / 4.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        bench_stat(
                            ui,
                            pal,
                            tw,
                            Icon::Wave,
                            pal.success_soft,
                            pal.success,
                            &format!("{}%", take.removed_pct.round().clamp(0.0, 100.0) as u32),
                            "Bruit retiré",
                        );
                        bench_stat(
                            ui,
                            pal,
                            tw,
                            Icon::Mic,
                            pal.accent_soft,
                            pal.accent,
                            &format!("{}%", (take.vad * 100.0).round().clamp(0.0, 100.0) as u32),
                            "Voix détectée",
                        );
                        bench_stat(
                            ui,
                            pal,
                            tw,
                            Icon::Play,
                            pal.info_soft,
                            pal.info,
                            &format!("{:.1} s", take.duration_secs),
                            "Durée",
                        );
                        bench_stat(
                            ui,
                            pal,
                            tw,
                            Icon::Shield,
                            pal.accent_soft,
                            pal.accent,
                            &format!("{}%", take.noise_level),
                            "Intensité RNNoise",
                        );
                    });
                }
            });

        if let Ok(sel) = dur_sel.parse::<f32>() {
            if (sel - self.bench_duration).abs() > 0.01 {
                new_duration = Some(sel.clamp(15.0, 60.0));
            }
        }

        ui.add_space(12.0);

        // ---------- A/B players ----------
        let playing_kind = self.bench_playing.as_ref().map(|(_, k)| *k);
        if self.bench_take.is_some() {
            let gap = 12.0;
            let col_w = (ui.available_width() - gap) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if let Some(take) = self.bench_take.as_ref() {
                    // Original.
                    let raw_playing = playing_kind == Some(BenchPlayKind::Original);
                    let border = if raw_playing {
                        alpha(pal.muted, 170)
                    } else {
                        pal.border
                    };
                    Frame::none()
                        .fill(pal.surface)
                        .rounding(Rounding::same(18.0))
                        .stroke(Stroke::new(
                            if raw_playing { 1.6_f32 } else { 1.0_f32 },
                            border,
                        ))
                        .inner_margin(Margin::same(16.0))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                            ui.set_width((col_w - 34.0).max(120.0));
                            ui.horizontal(|ui| {
                                widgets::icon_tile(ui, Icon::Mic, 34.0, pal.surface2, pal.muted);
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(
                                        theme::semi("Original · micro brut", 14.5).color(pal.text),
                                    );
                                    ui.label(
                                        theme::semi("Ce que le micro a capté, sans traitement.", 10.8)
                                            .color(pal.muted),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    widgets::pill(ui, pal, "BRUT", pal.surface2, pal.muted);
                                });
                            });
                            ui.add_space(10.0);
                            paint_waveform(
                                ui,
                                pal,
                                &take.raw,
                                pal.muted,
                                raw_playing,
                                anim_t,
                                86.0,
                            );
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                let (label, icon, kind) = if raw_playing {
                                    ("Arrêter la lecture", Icon::Stop, BtnKind::Danger)
                                } else {
                                    ("Écouter l'original", Icon::Play, BtnKind::Secondary)
                                };
                                if widgets::button(ui, pal, label, Some(icon), kind, true).clicked() {
                                    action = if raw_playing {
                                        BenchAction::StopPlayback
                                    } else {
                                        BenchAction::Play(BenchPlayKind::Original)
                                    };
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        theme::semi(
                                            format!(
                                                "{:.1} s · {}",
                                                take.duration_secs,
                                                gain_label(boost_gain(&boost_mode, &take.raw))
                                            ),
                                            10.5,
                                        )
                                        .color(pal.faint),
                                    );
                                });
                            });
                            });
                        });

                    // Denoised.
                    let den_playing = playing_kind == Some(BenchPlayKind::Denoised);
                    let border = if den_playing {
                        alpha(pal.success, 180)
                    } else {
                        pal.border
                    };
                    Frame::none()
                        .fill(pal.surface)
                        .rounding(Rounding::same(18.0))
                        .stroke(Stroke::new(
                            if den_playing { 1.6_f32 } else { 1.0_f32 },
                            border,
                        ))
                        .inner_margin(Margin::same(16.0))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                            ui.set_width((col_w - 34.0).max(120.0));
                            ui.horizontal(|ui| {
                                widgets::icon_tile(ui, Icon::Shield, 34.0, pal.success_soft, pal.success);
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(
                                        theme::semi("Sortie débruitée", 14.5).color(pal.text),
                                    );
                                    ui.label(
                                        theme::semi(
                                            format!(
                                                "RNNoise · intensité {}% · {}% de bruit retiré",
                                                take.noise_level,
                                                take.removed_pct.round().clamp(0.0, 100.0) as u32
                                            ),
                                            10.8,
                                        )
                                        .color(pal.muted),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    widgets::pill(
                                        ui,
                                        pal,
                                        "DÉBRUITÉ",
                                        pal.success_soft,
                                        pal.success,
                                    );
                                });
                            });
                            ui.add_space(10.0);
                            paint_waveform(
                                ui,
                                pal,
                                &take.denoised,
                                pal.success,
                                den_playing,
                                anim_t,
                                86.0,
                            );
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                let (label, icon, kind) = if den_playing {
                                    ("Arrêter la lecture", Icon::Stop, BtnKind::Danger)
                                } else {
                                    ("Écouter la sortie", Icon::Play, BtnKind::Primary)
                                };
                                if widgets::button(ui, pal, label, Some(icon), kind, true).clicked() {
                                    action = if den_playing {
                                        BenchAction::StopPlayback
                                    } else {
                                        BenchAction::Play(BenchPlayKind::Denoised)
                                    };
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        theme::semi(
                                            format!(
                                                "{} · {}",
                                                elide(&self.settings.device_speaker, 22),
                                                gain_label(boost_gain(&boost_mode, &take.denoised))
                                            ),
                                            10.5,
                                        )
                                        .color(pal.faint),
                                    );
                                });
                            });
                            });
                        });
                }
            });
        } else if !rec_state.is_some() && !processing {
            Frame::none()
                .fill(pal.surface2)
                .rounding(Rounding::same(18.0))
                .stroke(Stroke::new(1.0_f32, pal.border))
                .inner_margin(Margin::same(22.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.0);
                        widgets::icon_tile(ui, Icon::Wave, 42.0, pal.accent_soft, pal.accent);
                        ui.add_space(8.0);
                        ui.label(
                            theme::semi("Votre enregistrement apparaîtra ici", 14.5)
                                .color(pal.text),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            theme::semi(
                                "Enregistrez votre voix pour comparer l'original et la sortie débruitée.",
                                11.5,
                            )
                            .color(pal.muted),
                        );
                        ui.add_space(16.0);
                    });
                });
        }

            });

        if boost_sel != self.bench_boost {
            self.bench_boost = boost_sel;
            // Apply the new boost live if a take is currently playing.
            if let (Some(take), Some((pb, kind))) =
                (self.bench_take.as_ref(), self.bench_playing.as_ref())
            {
                let buf = match kind {
                    BenchPlayKind::Original => &take.raw,
                    BenchPlayKind::Denoised => &take.denoised,
                };
                pb.set_gain(boost_gain(&self.bench_boost, buf));
            }
        }
        if let Some(d) = new_duration {
            self.bench_duration = d;
        }
        match action {
            BenchAction::None => {}
            BenchAction::Record => self.start_bench_recording(),
            BenchAction::StopRecord => self.stop_bench_recording(),
            BenchAction::CancelRecord => self.cancel_bench_recording(),
            BenchAction::Play(kind) => self.play_bench(kind),
            BenchAction::StopPlayback => self.stop_bench_playback(),
        }
    }
}

/// Linear playback gain for the selected boost mode ("auto", "0", "12", "24").
fn boost_gain(mode: &str, samples: &[f32]) -> f32 {
    match mode {
        "auto" => auto_playback_gain(samples),
        "12" => db_to_linear(12.0),
        "24" => db_to_linear(24.0),
        _ => 1.0,
    }
}

/// Short label for a linear playback gain: "sans boost" or "+18 dB".
fn gain_label(gain: f32) -> String {
    let db = 20.0 * gain.max(1.0).log10();
    if db < 0.5 {
        "sans boost".to_string()
    } else {
        format!("+{:.0} dB", db)
    }
}

fn device_chip(ui: &mut Ui, pal: &Palette, w: f32, icon: Icon, label: &str, value: &str) {
    Frame::none()
        .fill(pal.surface2)
        .rounding(Rounding::same(11.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::symmetric(10.0, 6.0))
        .show(ui, |ui| {
            ui.set_width((w - 20.0).max(80.0));
            ui.horizontal(|ui| {
                widgets::icon_tile(ui, icon, 26.0, pal.surface, pal.accent);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(theme::semi(label, 9.0).color(pal.muted));
                    ui.label(theme::semi(elide(value, 36), 11.2).color(pal.text));
                });
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn bench_stat(
    ui: &mut Ui,
    pal: &Palette,
    w: f32,
    icon: Icon,
    icon_bg: Color32,
    icon_fg: Color32,
    value: &str,
    label: &str,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 60.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(13.0), pal.surface2);
    p.rect_stroke(rect, Rounding::same(13.0), Stroke::new(1.0_f32, pal.border));
    let tile = egui::Rect::from_center_size(pos2(rect.left() + 30.0, rect.center().y), vec2(32.0, 32.0));
    p.rect_filled(tile, Rounding::same(10.0), icon_bg);
    widgets::paint_icon(p, tile.shrink(8.0), icon, icon_fg);
    p.text(
        pos2(rect.left() + 54.0, rect.center().y - 9.5),
        Align2::LEFT_CENTER,
        value,
        FontId::new(15.5, FontFamily::Name("Semi".into())),
        pal.text,
    );
    p.text(
        pos2(rect.left() + 54.0, rect.center().y + 9.5),
        Align2::LEFT_CENTER,
        label,
        FontId::new(10.2, FontFamily::Name("Semi".into())),
        pal.muted,
    );
}

/// Paints a compact waveform (peak envelope) for a recorded buffer.
#[allow(clippy::too_many_arguments)]
fn paint_waveform(
    ui: &mut Ui,
    pal: &Palette,
    samples: &[f32],
    color: Color32,
    playing: bool,
    anim_t: f32,
    height: f32,
) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(12.0), pal.surface2);
    p.rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0_f32, pal.border));
    let inner = rect.shrink2(vec2(12.0, 10.0));
    let mid = inner.center().y;
    p.line_segment(
        [pos2(inner.left(), mid), pos2(inner.right(), mid)],
        Stroke::new(1.0_f32, alpha(pal.border_strong, 110)),
    );
    if samples.is_empty() {
        return;
    }
    let bars = ((inner.width() / 4.2).floor() as usize).clamp(12, 240);
    let step = inner.width() / bars as f32;
    let per = (samples.len() / bars).max(1);
    let mut max_amp = 1e-4f32;
    for v in samples.iter().step_by((samples.len() / 4000).max(1)) {
        max_amp = max_amp.max(v.abs());
    }
    let scale = max_amp.max(0.02);
    let base_alpha = if playing { 240 } else { 185 };
    for i in 0..bars {
        let start = i * per;
        if start >= samples.len() {
            break;
        }
        let end = ((i + 1) * per).min(samples.len());
        let mut peak = 0f32;
        for v in &samples[start..end] {
            peak = peak.max(v.abs());
        }
        let h = ((peak / scale) * inner.height() * 0.5).clamp(1.4, inner.height() * 0.5);
        let x = inner.left() + (i as f32 + 0.5) * step;
        let bar = egui::Rect::from_min_max(pos2(x - 1.35, mid - h), pos2(x + 1.35, mid + h));
        p.rect_filled(bar, Rounding::same(1.4), alpha(color, base_alpha));
    }
    if playing {
        let t = (anim_t * 0.55).fract();
        let x = inner.left() + inner.width() * t;
        p.line_segment(
            [pos2(x, rect.top() + 7.0), pos2(x, rect.bottom() - 7.0)],
            Stroke::new(1.5_f32, alpha(color, 190)),
        );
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
