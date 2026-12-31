//! Page « Studio voix » : synthèse vocale locale (Hortense, Piper Siwis, KittenTTS 2,
//! VoxCPM2) et mode direct de voix française (Whisper → Hortense), séparé du débruitage.

use crate::app::ClearVoiceApp;
use crate::model;
use crate::noise::Playback;
use crate::theme::{self, alpha, Palette};
use crate::tts::{self, TtsEngine, TtsRequest, TtsResult, TtsService};
use crate::widgets::{self, BtnKind, Icon};
use eframe::egui::{
    pos2, vec2, Align, Align2, CursorIcon, FontFamily, FontId, Frame, Layout, Margin, Rounding,
    ScrollArea, Sense, Stroke, Ui,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub struct StudioPending {
    pub rx: Receiver<Result<TtsResult, String>>,
    pub engine: TtsEngine,
    pub started: Instant,
}

/// État de la page Studio voix (persisté le temps de la session).
pub struct StudioState {
    pub engine: TtsEngine,
    pub voice: String,
    pub text: String,
    pub control: String,
    pub speed_key: String,
    pub service: TtsService,
    pub pending: Option<StudioPending>,
    pub result: Option<TtsResult>,
    pub playing: Option<Playback>,
    pub exported: Option<PathBuf>,
    pub error: Option<String>,
}

impl Default for StudioState {
    fn default() -> Self {
        let engine = TtsEngine::Hortense;
        Self {
            engine,
            voice: engine.default_voice().to_string(),
            text: "Bonjour à tous, merci d'être présents pour cette réunion.".into(),
            control: "Une voix féminine française, claire, chaleureuse et naturelle".into(),
            speed_key: "1.0".into(),
            service: TtsService::new(),
            pending: None,
            result: None,
            playing: None,
            exported: None,
            error: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StudioAction {
    None,
    SelectEngine(TtsEngine),
    Generate,
    Cancel,
    TogglePlay,
    Export,
    FreeMemory,
    StartLive,
    StopLive,
}

impl ClearVoiceApp {
    pub(crate) fn voice_fr_page(&mut self, ui: &mut Ui, pal: &Palette) {
        ScrollArea::vertical()
            .id_salt("cv_studio_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut action = StudioAction::None;

                // ---------- Header ----------
                let live_running = self.voice_session.is_some();
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(theme::semi("Studio voix", 24.0).color(pal.text));
                        ui.label(
                            theme::semi(
                                "Générez une phrase avec cinq moteurs de synthèse locaux, écoutez le rendu et exportez-le en WAV. Rien ne quitte cet ordinateur.",
                                12.5,
                            )
                            .color(pal.muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        widgets::dot_pill(
                            ui,
                            pal,
                            if live_running { "Voix française en direct" } else { "Synthèse locale" },
                            pal.surface,
                            pal.muted,
                            if live_running { pal.success } else { pal.accent },
                        );
                    });
                });

                ui.add_space(14.0);

                let live_error = self.voice_error.clone();
                let live_status = self.voice_status.clone();
                let live_last = self.voice_last_text.clone();
                let mic_name = self.settings.device_mic.clone();
                let spk_name = self.settings.device_speaker.clone();
                let studio = &mut self.studio;
                let busy = studio.pending.is_some();

                // ---------- Carte : moteur ----------
                Frame::none()
                    .fill(pal.surface)
                    .rounding(Rounding::same(18.0))
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::same(16.0))
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.set_width(w);
                        ui.horizontal(|ui| {
                            widgets::icon_tile(ui, Icon::Wave, 36.0, pal.accent_soft, pal.accent);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(theme::semi("Moteur de synthèse", 15.5).color(pal.text));
                                ui.label(
                                    theme::semi(
                                        "Choisissez le moteur : les points verts indiquent ceux qui sont installés sur ce poste.",
                                        11.3,
                                    )
                                    .color(pal.muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let installed = TtsEngine::ALL
                                    .iter()
                                    .filter(|e| tts::engine_status(**e).is_ok())
                                    .count();
                                widgets::dot_pill(
                                    ui,
                                    pal,
                                    &format!("{installed} / {} prêts", TtsEngine::ALL.len()),
                                    pal.surface2,
                                    pal.muted,
                                    pal.faint,
                                );
                            });
                        });

                        ui.add_space(12.0);
                        let spacing = 8.0;
                        let card_w =
                            ((ui.available_width() - spacing * 4.0) / 5.0).max(104.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = spacing;
                            for engine in TtsEngine::ALL {
                                let selected = studio.engine == engine;
                                if engine_card(ui, pal, card_w, engine, selected, !busy) {
                                    action = StudioAction::SelectEngine(engine);
                                }
                            }
                        });

                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                theme::semi(studio.engine.label(), 13.0).color(pal.text),
                            );
                            ui.label(
                                theme::semi(studio.engine.description(), 11.8).color(pal.muted),
                            );
                        });

                        if let Err(problem) = tts::engine_status(studio.engine) {
                            ui.add_space(8.0);
                            Frame::none()
                                .fill(pal.warning_soft)
                                .rounding(Rounding::same(10.0))
                                .inner_margin(Margin::symmetric(10.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        theme::semi(
                                            format!("Moteur non installé : {problem}"),
                                            11.5,
                                        )
                                        .color(pal.warning_text),
                                    );
                                });
                        }

                        if studio.engine == TtsEngine::VoxCpm2 {
                            ui.add_space(8.0);
                            Frame::none()
                                .fill(pal.warning_soft)
                                .rounding(Rounding::same(10.0))
                                .inner_margin(Margin::symmetric(10.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        theme::semi(
                                            "Rendu hors ligne : VoxCPM2 (2 milliards de paramètres) demande plusieurs minutes par phrase sur ce PC sans GPU et environ 5 Go de mémoire. Utilisez-le pour un rendu final ; pour le direct, préférez Piper Siwis ou KittenTTS 2.",
                                            11.5,
                                        )
                                        .color(pal.warning_text),
                                    );
                                });
                        }

                        if studio.engine == TtsEngine::VoxCpm2 && live_running {
                            ui.add_space(6.0);
                            ui.label(
                                theme::semi(
                                    "Le mode direct consomme déjà de la mémoire (Whisper) : il sera arrêté automatiquement avant la génération.",
                                    11.2,
                                )
                                .color(pal.warning_text),
                            );
                        }
                    });

                ui.add_space(12.0);

                // ---------- Carte : texte et voix ----------
                Frame::none()
                    .fill(pal.surface)
                    .rounding(Rounding::same(18.0))
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::same(16.0))
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.set_width(w);
                        ui.horizontal(|ui| {
                            widgets::icon_tile(ui, Icon::Notes, 36.0, pal.accent_soft, pal.accent);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(theme::semi("Texte à lire", 15.5).color(pal.text));
                                ui.label(
                                    theme::semi(
                                        "Le texte est traité par le moteur choisi, uniquement sur cet ordinateur.",
                                        11.3,
                                    )
                                    .color(pal.muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let chars = studio.text.trim().chars().count();
                                widgets::dot_pill(
                                    ui,
                                    pal,
                                    &format!("{chars} caractères"),
                                    pal.surface2,
                                    pal.muted,
                                    pal.faint,
                                );
                            });
                        });

                        ui.add_space(12.0);
                        let voices = studio.engine.voices();
                        if !voices.is_empty() {
                            field_label(ui, "VOIX", pal);
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.spacing_mut().item_spacing.y = 6.0;
                                for voice in voices {
                                    let selected = studio.voice == *voice;
                                    let kind = if selected { BtnKind::Primary } else { BtnKind::Secondary };
                                    if widgets::button_ex(
                                        ui,
                                        pal,
                                        voice,
                                        None,
                                        kind,
                                        !busy,
                                        30.0,
                                        11.8,
                                    )
                                    .clicked()
                                        && !selected
                                    {
                                        studio.voice = (*voice).to_string();
                                    }
                                }
                            });
                            ui.add_space(10.0);
                        } else {
                            field_label(ui, "DESCRIPTION DE LA VOIX", pal);
                            ui.add_space(4.0);
                            let _ = crate::app::text_input(
                                ui,
                                pal,
                                &mut studio.control,
                                "Une voix féminine française, claire, chaleureuse et naturelle",
                            );
                            ui.add_space(4.0);
                            ui.label(
                                theme::semi(
                                    "VoxCPM2 n'a pas de voix prédéfinies : décrivez le timbre souhaité (âge, genre, humeur, débit), ou laissez vide pour une voix neutre.",
                                    10.8,
                                )
                                .color(pal.muted),
                            );
                            ui.add_space(10.0);
                        }

                        field_label(ui, "TEXTE À LIRE", pal);
                        ui.add_space(4.0);
                        let _ = crate::app::text_area(
                            ui,
                            pal,
                            &mut studio.text,
                            "Écrivez ici la phrase à lire…",
                            3,
                        );

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let available = tts::engine_status(studio.engine).is_ok();
                            let can_generate =
                                !busy && available && !studio.text.trim().is_empty();
                            let label = if busy {
                                "Génération en cours…"
                            } else {
                                "Générer"
                            };
                            if widgets::button(
                                ui,
                                pal,
                                label,
                                Some(Icon::Spark),
                                BtnKind::Primary,
                                can_generate,
                            )
                            .clicked()
                            {
                                action = StudioAction::Generate;
                            }
                            if busy {
                                if widgets::button(
                                    ui,
                                    pal,
                                    "Annuler",
                                    Some(Icon::Stop),
                                    BtnKind::Secondary,
                                    true,
                                )
                                .clicked()
                                {
                                    action = StudioAction::Cancel;
                                }
                            }

                            let supports_speed = matches!(
                                studio.engine,
                                TtsEngine::Piper | TtsEngine::KittenNano | TtsEngine::KittenMini
                            );
                            if supports_speed {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    crate::assistant::segmented(
                                        ui,
                                        pal,
                                        &["0.9", "1.0", "1.15"],
                                        &["Lent", "Normal", "Rapide"],
                                        &mut studio.speed_key,
                                        204.0,
                                    );
                                    ui.add_space(4.0);
                                    ui.label(theme::semi("Débit", 11.2).color(pal.muted));
                                });
                            }
                        });
                    });

                ui.add_space(12.0);

                // ---------- Carte : rendu ----------
                Frame::none()
                    .fill(pal.surface)
                    .rounding(Rounding::same(18.0))
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::same(16.0))
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.set_width(w);
                        ui.horizontal(|ui| {
                            widgets::icon_tile(ui, Icon::Speaker, 36.0, pal.accent_soft, pal.accent);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(theme::semi("Rendu", 15.5).color(pal.text));
                                ui.label(
                                    theme::semi(
                                        "Écoutez le résultat, puis exportez-le en WAV dans le dossier de données local.",
                                        11.3,
                                    )
                                    .color(pal.muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if busy {
                                    widgets::dot_pill(
                                        ui,
                                        pal,
                                        "Génération",
                                        pal.accent_soft,
                                        pal.accent,
                                        pal.accent,
                                    );
                                } else if studio.result.is_some() {
                                    widgets::dot_pill(
                                        ui,
                                        pal,
                                        "Prêt à écouter",
                                        pal.success_soft,
                                        pal.success,
                                        pal.success,
                                    );
                                } else {
                                    widgets::dot_pill(
                                        ui,
                                        pal,
                                        "En attente",
                                        pal.surface2,
                                        pal.muted,
                                        pal.faint,
                                    );
                                }
                            });
                        });

                        ui.add_space(12.0);

                        if let Some(pending) = studio.pending.as_ref() {
                            let elapsed = pending.started.elapsed().as_secs_f32();
                            let pulse = 0.5 + 0.5 * (elapsed * 4.0).sin();
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                                ui.painter().circle_filled(
                                    r.center(),
                                    6.0,
                                    alpha(pal.accent, (60.0 + 120.0 * pulse) as u8),
                                );
                                ui.painter().circle_filled(r.center(), 3.4, pal.accent);
                                ui.add_space(2.0);
                                ui.label(
                                    theme::semi(
                                        format!(
                                            "Génération avec {}… {}",
                                            pending.engine.label(),
                                            fmt_elapsed(elapsed)
                                        ),
                                        13.5,
                                    )
                                    .color(pal.text),
                                );
                            });
                            ui.add_space(8.0);
                            let hint = match pending.engine {
                                TtsEngine::VoxCpm2 => {
                                    "Le modèle VoxCPM2 se charge en une quinzaine de secondes, puis la phrase est générée token par token : plusieurs minutes sont normales sur ce processeur. Vous pouvez annuler à tout moment."
                                }
                                TtsEngine::KittenNano | TtsEngine::KittenMini => {
                                    "Au premier lancement, le modèle français est téléchargé une fois dans le cache local (accès réseau nécessaire) ; les rendus suivants sont hors ligne."
                                }
                                TtsEngine::Piper => {
                                    "Le modèle Piper Siwis (63 Mo) est chargé au premier rendu, puis réutilisé pour les suivants."
                                }
                                TtsEngine::Hortense => {
                                    "La voix Windows Hortense répond en quelques dizaines de millisecondes."
                                }
                            };
                            ui.label(theme::semi(hint, 11.5).color(pal.muted));

                            if let Some(error) = &studio.error {
                                ui.add_space(8.0);
                                error_banner(ui, pal, error);
                            }
                        } else if let Some(result) = studio.result.as_ref() {
                            let gap = 8.0;
                            let metric_w = ((ui.available_width() - gap * 3.0) / 4.0).max(90.0);
                            let ratio = result.synth_ms as f32 / 1000.0 / result.seconds.max(0.05);
                            let voice_shown = if result.voice.trim().is_empty() {
                                "—"
                            } else {
                                result.voice.trim()
                            };
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                studio_metric(
                                    ui,
                                    pal,
                                    metric_w,
                                    &fmt_seconds(result.seconds),
                                    "Durée audio",
                                );
                                studio_metric(
                                    ui,
                                    pal,
                                    metric_w,
                                    &fmt_ms(result.synth_ms),
                                    "Temps de synthèse",
                                );
                                studio_metric(
                                    ui,
                                    pal,
                                    metric_w,
                                    &format!("×{}", fmt_decimal(ratio, 1)),
                                    "Facteur temps réel",
                                );
                                studio_metric(ui, pal, metric_w, voice_shown, "Voix");
                            });
                            ui.add_space(6.0);
                            ui.label(
                                theme::semi(
                                    format!(
                                        "{} · {} Hz · fichier {}",
                                        result.engine.label(),
                                        result.sample_rate,
                                        result
                                            .out
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("rendu.wav")
                                    ),
                                    10.8,
                                )
                                .color(pal.muted),
                            );

                            ui.add_space(10.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.spacing_mut().item_spacing.y = 8.0;
                                let playing = studio.playing.is_some();
                                let (label, icon, kind) = if playing {
                                    ("Arrêter la lecture", Icon::Stop, BtnKind::Secondary)
                                } else {
                                    ("Écouter", Icon::Play, BtnKind::Primary)
                                };
                                if widgets::button(ui, pal, label, Some(icon), kind, true).clicked()
                                {
                                    action = StudioAction::TogglePlay;
                                }
                                if widgets::button(
                                    ui,
                                    pal,
                                    "Exporter le WAV",
                                    Some(Icon::Doc),
                                    BtnKind::Secondary,
                                    true,
                                )
                                .clicked()
                                {
                                    action = StudioAction::Export;
                                }
                                if result.engine == TtsEngine::VoxCpm2
                                    && studio.service.is_running(TtsEngine::VoxCpm2)
                                {
                                    if widgets::button(
                                        ui,
                                        pal,
                                        "Libérer la mémoire",
                                        Some(Icon::Trash),
                                        BtnKind::Secondary,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        action = StudioAction::FreeMemory;
                                    }
                                }
                            });

                            if let Some(path) = studio.exported.as_ref() {
                                ui.add_space(8.0);
                                ui.label(
                                    theme::semi(
                                        format!("Exporté : {}", path.display()),
                                        11.0,
                                    )
                                    .color(pal.muted),
                                );
                            }
                            if let Some(error) = &studio.error {
                                ui.add_space(8.0);
                                error_banner(ui, pal, error);
                            }
                        } else {
                            ui.label(
                                theme::semi(
                                    "Le rendu apparaîtra ici avec sa durée, son temps de synthèse et les boutons d'écoute et d'export.",
                                    12.0,
                                )
                                .color(pal.muted),
                            );
                            if let Some(error) = &studio.error {
                                ui.add_space(8.0);
                                error_banner(ui, pal, error);
                            }
                        }
                    });

                ui.add_space(12.0);

                // ---------- Carte : mode direct (Whisper → Hortense) ----------
                Frame::none()
                    .fill(pal.surface)
                    .rounding(Rounding::same(18.0))
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::same(16.0))
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.set_width(w);
                        let running = live_running;
                        ui.horizontal(|ui| {
                            widgets::icon_tile(ui, Icon::Mic, 36.0, pal.accent_soft, pal.accent);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    theme::semi("Mode direct : voix française en réunion", 15.5)
                                        .color(pal.text),
                                );
                                ui.label(
                                    theme::semi(
                                        "La parole est transcrite par Whisper, puis relue par la voix Hortense. Le débruitage RNNoise reste disponible à part.",
                                        11.3,
                                    )
                                    .color(pal.muted),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if running {
                                    widgets::dot_pill(
                                        ui,
                                        pal,
                                        "En cours",
                                        pal.success_soft,
                                        pal.success,
                                        pal.success,
                                    );
                                } else {
                                    widgets::dot_pill(
                                        ui,
                                        pal,
                                        "Arrêté",
                                        pal.surface2,
                                        pal.muted,
                                        pal.faint,
                                    );
                                }
                            });
                        });

                        ui.add_space(10.0);
                        let half = ((ui.available_width() - 10.0) / 2.0).max(120.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            live_device_chip(
                                ui,
                                pal,
                                half,
                                Icon::Mic,
                                "MICROPHONE",
                                &mic_name,
                            );
                            live_device_chip(
                                ui,
                                pal,
                                half,
                                Icon::Speaker,
                                "SORTIE",
                                &spk_name,
                            );
                        });

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let (label, icon, kind) = if running {
                                ("Arrêter la voix française", Icon::Stop, BtnKind::Danger)
                            } else {
                                ("Démarrer la voix française", Icon::Play, BtnKind::Primary)
                            };
                            if widgets::button(ui, pal, label, Some(icon), kind, true).clicked() {
                                action = if running {
                                    StudioAction::StopLive
                                } else {
                                    StudioAction::StartLive
                                };
                            }
                            if !live_status.is_empty() {
                                ui.add_space(6.0);
                                ui.label(theme::semi(&live_status, 11.5).color(pal.muted));
                            }
                        });

                        ui.add_space(10.0);
                        ui.label(theme::semi("Dernière phrase", 10.5).color(pal.muted));
                        let shown = if live_last.is_empty() {
                            "Aucune phrase relue pour le moment."
                        } else {
                            live_last.as_str()
                        };
                        ui.label(theme::semi(shown, 13.5).color(pal.text));
                        ui.add_space(6.0);
                        ui.label(
                            theme::semi(
                                "Ce mode ajoute le délai de Whisper et de la synthèse : il convient aux phrases terminées par une pause.",
                                11.0,
                            )
                            .color(pal.muted),
                        );
                        if let Some(error) = &live_error {
                            ui.add_space(8.0);
                            error_banner(ui, pal, error);
                        }
                    });

                match action {
                    StudioAction::None => {}
                    StudioAction::SelectEngine(engine) => self.select_studio_engine(engine),
                    StudioAction::Generate => self.generate_studio(),
                    StudioAction::Cancel => self.cancel_studio(),
                    StudioAction::TogglePlay => self.toggle_studio_playback(),
                    StudioAction::Export => self.export_studio(),
                    StudioAction::FreeMemory => self.free_studio_memory(),
                    StudioAction::StartLive => self.start_voice_fr(),
                    StudioAction::StopLive => self.stop_voice_fr(),
                }
            });
    }

    fn select_studio_engine(&mut self, engine: TtsEngine) {
        if self.studio.pending.is_some() {
            return;
        }
        self.studio.engine = engine;
        self.studio.voice = engine.default_voice().to_string();
        self.studio.error = None;
    }

    fn generate_studio(&mut self) {
        if self.studio.pending.is_some() {
            return;
        }
        let engine = self.studio.engine;
        if let Err(problem) = tts::engine_status(engine) {
            self.studio.error = Some(problem);
            return;
        }
        let text = self.studio.text.trim().to_string();
        if text.is_empty() {
            self.studio.error = Some("Écrivez une phrase à lire.".into());
            return;
        }
        // La mémoire est comptée sur ce poste : un seul gros moteur à la fois.
        if engine == TtsEngine::VoxCpm2 {
            if self.voice_session.is_some() {
                self.stop_voice_fr();
            }
            for other in TtsEngine::ALL {
                if other != TtsEngine::VoxCpm2 && self.studio.service.is_running(other) {
                    self.studio.service.shutdown_engine(other);
                }
            }
        } else if self.studio.service.is_running(TtsEngine::VoxCpm2) {
            // Un rendu léger n'a pas besoin de garder les 4,6 Go de VoxCPM2 en mémoire.
            self.studio.service.shutdown_engine(TtsEngine::VoxCpm2);
        }
        self.stop_studio_playback();
        self.stop_bench_playback();
        if self.noise.is_some() {
            self.stop_noise_engine();
        }
        let voice = if self.studio.voice.trim().is_empty() {
            engine.default_voice().to_string()
        } else {
            self.studio.voice.clone()
        };
        let mut request = TtsRequest::new(
            engine,
            text,
            tts::render_path(&format!("studio-{}", engine.key())),
        );
        request.voice = voice;
        request.control = self.studio.control.trim().to_string();
        request.speed = self.studio.speed_key.parse::<f32>().unwrap_or(1.0);
        let rx = self.studio.service.submit(request);
        self.studio.error = None;
        self.studio.exported = None;
        self.studio.pending = Some(StudioPending {
            rx,
            engine,
            started: Instant::now(),
        });
    }

    fn cancel_studio(&mut self) {
        if let Some(pending) = self.studio.pending.take() {
            self.studio.service.shutdown_engine(pending.engine);
            self.studio.error = Some("Génération annulée.".into());
            self.toast("Génération annulée");
        }
    }

    pub(crate) fn stop_studio_playback(&mut self) {
        if let Some(pb) = self.studio.playing.take() {
            pb.stop();
        }
    }

    fn toggle_studio_playback(&mut self) {
        if self.studio.playing.is_some() {
            self.stop_studio_playback();
            return;
        }
        let Some(result) = self.studio.result.clone() else {
            return;
        };
        let (samples, rate) = match tts::read_wav(&result.out) {
            Ok(data) => data,
            Err(error) => {
                self.studio.error = Some(error);
                return;
            }
        };
        if samples.is_empty() {
            self.studio.error = Some("Le fichier audio est vide.".into());
            return;
        }
        if self.noise.is_some() {
            self.stop_noise_engine();
        }
        self.stop_bench_playback();
        if self.voice_session.is_some() || self.voice_playing.is_some() {
            self.stop_voice_fr();
        }
        match Playback::start(&samples, rate, &self.settings.device_speaker) {
            Ok(pb) => {
                self.studio.error = None;
                self.studio.playing = Some(pb);
            }
            Err(error) => {
                self.studio.error = Some(format!("Lecture impossible : {error}"));
            }
        }
    }

    fn export_studio(&mut self) {
        let Some(result) = self.studio.result.clone() else {
            return;
        };
        let dir = model::data_dir().join("voix").join("exports");
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.studio.error = Some(format!("Dossier d'export indisponible : {error}"));
            return;
        }
        let stem = format!("studio-{}-{}", result.engine.key(), model::now_secs());
        let target = unique_export_path(&dir, &stem);
        match std::fs::copy(&result.out, &target) {
            Ok(_) => {
                self.studio.error = None;
                self.studio.exported = Some(target.clone());
                self.toast(format!("WAV exporté : {}", target.display()));
                reveal_in_folder(&target);
            }
            Err(error) => {
                self.studio.error = Some(format!("Export impossible : {error}"));
            }
        }
    }

    fn free_studio_memory(&mut self) {
        self.studio.service.shutdown_engine(TtsEngine::VoxCpm2);
        self.toast("VoxCPM2 déchargé · mémoire libérée");
    }

    pub(crate) fn start_voice_fr(&mut self) {
        self.stop_voice_fr();
        self.stop_studio_playback();
        if self.noise.is_some() {
            self.stop_noise_engine();
        }
        self.stop_bench_playback();
        match crate::voice_fr::VoiceSession::start(&self.settings.device_mic) {
            Ok(session) => {
                self.voice_session = Some(session);
                self.voice_error = None;
                self.voice_status = "Écoute en cours. Parlez, puis marquez une pause.".into();
            }
            Err(error) => {
                self.voice_error = Some(error);
                self.voice_status.clear();
            }
        }
    }

    pub(crate) fn stop_voice_fr(&mut self) {
        if let Some(session) = self.voice_session.take() {
            session.stop();
        }
        if let Some(playback) = self.voice_playing.take() {
            playback.stop();
        }
        if self.voice_status.starts_with("Écoute") || self.voice_status.starts_with("Lecture") {
            self.voice_status = "Voix française arrêtée.".into();
        }
    }

    pub(crate) fn poll_voice_fr(&mut self, ctx: &eframe::egui::Context) {
        // ---------- Studio voix ----------
        let studio_done = self
            .studio
            .playing
            .as_ref()
            .is_some_and(|playback| !playback.is_playing());
        if studio_done {
            self.studio.playing = None;
        }

        let studio_ev: Option<Result<TtsResult, String>> =
            match self.studio.pending.as_ref().map(|p| &p.rx) {
                Some(rx) => match rx.try_recv() {
                    Ok(result) => Some(result),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => {
                        Some(Err("Le moteur de voix s'est arrêté de façon inattendue.".into()))
                    }
                },
                None => None,
            };
        if let Some(ev) = studio_ev {
            self.studio.pending = None;
            match ev {
                Ok(result) => {
                    self.studio.error = None;
                    self.studio.exported = None;
                    let summary = format!(
                        "Rendu prêt : {} · {}",
                        result.engine.short(),
                        fmt_seconds(result.seconds)
                    );
                    self.studio.result = Some(result);
                    self.toast(summary);
                }
                Err(error) => {
                    self.studio.error = Some(error);
                }
            }
        }
        if self.studio.pending.is_some() || self.studio.playing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        // ---------- Mode direct ----------
        let finished = self
            .voice_playing
            .as_ref()
            .is_some_and(|playback| !playback.is_playing());
        if finished {
            self.voice_playing = None;
        }

        let event = self.voice_session.as_mut().and_then(|session| session.poll());
        if let Some(event) = event {
            match event {
                Ok(spoken) => {
                    self.voice_last_text = spoken.text.clone();
                    self.voice_status = format!(
                        "Whisper {} ms · Hortense {} ms",
                        spoken.whisper_ms, spoken.tts_ms
                    );
                    self.voice_error = None;
                    match crate::noise::Playback::start(
                        &spoken.samples,
                        spoken.sample_rate,
                        &self.settings.device_speaker,
                    ) {
                        Ok(playback) => self.voice_playing = Some(playback),
                        Err(error) => self.voice_error = Some(error),
                    }
                }
                Err(error) => {
                    self.voice_error = Some(error);
                }
            }
        }

        if self.voice_session.is_some() || self.voice_playing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }
}

// ---------------------------------------------------------------------------
// Éléments visuels du Studio voix
// ---------------------------------------------------------------------------

fn engine_card(
    ui: &mut Ui,
    pal: &Palette,
    width: f32,
    engine: TtsEngine,
    selected: bool,
    enabled: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 74.0), Sense::click());
    let installed = tts::engine_status(engine).is_ok();
    let hovered = resp.hovered() && enabled && !selected;
    let p = ui.painter();
    let fill = if selected {
        pal.accent_soft
    } else if hovered {
        pal.surface
    } else {
        pal.surface2
    };
    let stroke = if selected {
        Stroke::new(1.5_f32, pal.accent)
    } else {
        Stroke::new(1.0_f32, pal.border)
    };
    p.rect_filled(rect, Rounding::same(12.0), fill);
    p.rect_stroke(rect, Rounding::same(12.0), stroke);

    let dot_col = if !installed {
        pal.faint
    } else if selected {
        pal.accent
    } else {
        pal.success
    };
    p.circle_filled(pos2(rect.left() + 15.0, rect.top() + 20.0), 3.8, dot_col);
    p.text(
        pos2(rect.left() + 25.0, rect.top() + 20.0),
        Align2::LEFT_CENTER,
        engine.short(),
        FontId::new(12.0, FontFamily::Name("Semi".into())),
        if selected { pal.accent } else { pal.text },
    );
    p.text(
        pos2(rect.left() + 14.0, rect.top() + 43.0),
        Align2::LEFT_CENTER,
        engine_card_sub(engine),
        FontId::new(10.0, FontFamily::Name("Semi".into())),
        pal.muted,
    );
    p.text(
        pos2(rect.left() + 14.0, rect.top() + 60.0),
        Align2::LEFT_CENTER,
        if installed { "Installé" } else { "Non installé" },
        FontId::new(9.2, FontFamily::Name("Semi".into())),
        if installed { pal.muted } else { pal.warning },
    );

    if hovered {
        let _ = resp.clone().on_hover_cursor(CursorIcon::PointingHand);
    }
    let resp = resp.on_hover_text(engine.description());
    enabled && !selected && resp.clicked()
}

fn engine_card_sub(engine: TtsEngine) -> &'static str {
    match engine {
        TtsEngine::Hortense => "22 kHz · système",
        TtsEngine::Piper => "22 kHz · 1 voix",
        TtsEngine::KittenNano => "24 kHz · 3 voix",
        TtsEngine::KittenMini => "24 kHz · 8 voix",
        TtsEngine::VoxCpm2 => "48 kHz · hors ligne",
    }
}

fn studio_metric(ui: &mut Ui, pal: &Palette, width: f32, value: &str, label: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 62.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(12.0), pal.surface2);
    p.rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0_f32, pal.border));
    p.text(
        pos2(rect.left() + 12.0, rect.top() + 22.0),
        Align2::LEFT_CENTER,
        elide_text(value, 18),
        FontId::new(16.0, FontFamily::Name("Semi".into())),
        pal.text,
    );
    p.text(
        pos2(rect.left() + 12.0, rect.top() + 44.0),
        Align2::LEFT_CENTER,
        label,
        FontId::new(9.2, FontFamily::Name("Semi".into())),
        pal.muted,
    );
}

fn error_banner(ui: &mut Ui, pal: &Palette, message: &str) {
    Frame::none()
        .fill(pal.danger_soft)
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::semi(message, 11.8).color(pal.danger));
        });
}

fn field_label(ui: &mut Ui, text: &str, pal: &Palette) {
    ui.label(theme::semi(text, 10.0).color(pal.muted));
}

fn live_device_chip(
    ui: &mut Ui,
    pal: &Palette,
    width: f32,
    icon: Icon,
    label: &str,
    value: &str,
) {
    Frame::none()
        .fill(pal.surface2)
        .rounding(Rounding::same(11.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::symmetric(10.0, 6.0))
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(80.0));
            ui.horizontal(|ui| {
                widgets::icon_tile(ui, icon, 26.0, pal.surface, pal.accent);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(theme::semi(label, 9.0).color(pal.muted));
                    let shown = if value.trim().is_empty() {
                        "Aucun périphérique"
                    } else {
                        value
                    };
                    ui.label(theme::semi(elide_text(shown, 40), 11.2).color(pal.text));
                });
            });
        });
}

fn elide_text(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        let mut cut: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        cut.push('…');
        cut
    }
}

fn fmt_decimal(value: f32, decimals: usize) -> String {
    format!("{value:.decimals$}").replace('.', ",")
}

fn fmt_seconds(seconds: f32) -> String {
    format!("{} s", fmt_decimal(seconds.max(0.0), 2))
}

fn fmt_ms(ms: u32) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{} s", fmt_decimal(ms as f32 / 1000.0, 1))
    } else {
        let total = ms / 1000;
        format!("{} min {:02} s", total / 60, total % 60)
    }
}

fn fmt_elapsed(seconds: f32) -> String {
    let total = seconds.max(0.0) as u32;
    if total < 60 {
        format!("{total} s")
    } else {
        format!("{} min {:02} s", total / 60, total % 60)
    }
}

fn unique_export_path(dir: &Path, stem: &str) -> PathBuf {
    let mut candidate = dir.join(format!("{stem}.wav"));
    let mut index = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{stem}-{index}.wav"));
        index += 1;
    }
    candidate
}

#[cfg(target_os = "windows")]
fn reveal_in_folder(file: &Path) {
    let arg = format!("/select,{}", file.display());
    let _ = std::process::Command::new("explorer").arg(arg).spawn();
}

#[cfg(not(target_os = "windows"))]
fn reveal_in_folder(_file: &Path) {}
