//! Application state, lifecycle, sidebar shell, local assistant transport, import modal,
//! toast notifications and the required `--screenshot` capture pipeline.

use crate::audio::AudioMonitor;
use crate::llm;
use crate::llm_client;
use crate::bench_page::{BenchPlayKind, BenchTake};
use crate::noise::{NoiseEngine, NoiseStats};
use crate::model::{self, Meeting, Persisted, Segment, Settings, Summary};
use crate::theme::{self, alpha, Palette};
use crate::widgets::{self, BtnKind, Icon};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontFamily, FontId, Frame, Key, Layout, Margin,
    Order, Response, Rounding, Sense, Stroke, TextEdit, Ui,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Notes,
    Ai,
    Bench,
    Settings,
}

impl Page {
    pub fn from_str(s: &str) -> Self {
        match s {
            "notes" => Page::Notes,
            "ai" => Page::Ai,
            "bench" => Page::Bench,
            "settings" => Page::Settings,
            _ => Page::Home,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Page::Home => "home",
            Page::Notes => "notes",
            Page::Ai => "ai",
            Page::Bench => "bench",
            Page::Settings => "settings",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NotesTab {
    Summary,
    Transcript,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Clone)]
pub struct ChatMsg {
    pub role: ChatRole,
    pub content: String,
    pub engine: Option<String>,
}

pub struct PendingChat {
    pub rx: Receiver<Result<String, String>>,
    pub question: String,
    pub model: String,
}

pub struct PendingTags {
    pub rx: Receiver<Result<Vec<String>, String>>,
}

#[derive(Clone, Debug)]
pub enum OllamaStatus {
    Checking,
    Available(Vec<String>),
    Unavailable,
}

pub struct Recording {
    pub meeting_id: u64,
    pub script_idx: usize,
    pub elapsed: f32,
    pub next_line_at: f32,
    pub paused: bool,
}

pub struct ShotState {
    pub path: PathBuf,
    pub frames: u32,
    pub requested: bool,
    pub saved: bool,
}

#[derive(Default)]
pub struct AppOptions {
    pub shot: Option<PathBuf>,
    pub page: Option<Page>,
    pub theme_override: Option<String>,
}

/// Scripted demo conversation appended line by line while "New recording" is active.
pub const LIVE_SCRIPT: &[(&str, &str)] = &[
    ("Alex Chen", "Bonjour à tous, c'est le point produit du lundi. Soyons brefs et concentrons-nous sur le lancement de la bêta."),
    ("Maya Patel", "L'écran des autorisations reste confus pour les nouveaux utilisateurs. Je livrerai une version simplifiée avec une option « passer » avant jeudi."),
    ("Sam Rivera", "J'ai besoin de la liste finale des fonctionnalités avant mercredi pour que le marketing termine l'e-mail de lancement et la vidéo de démo."),
    ("Alex Chen", "D'accord. Gardons le lancement de la bêta le 28 et nous déciderons de l'intégration calendrier la semaine prochaine."),
    ("Jordan Lee", "Le support est un risque : les articles d'aide sont obsolètes et pourraient générer des tickets supplémentaires pendant la semaine de lancement."),
    ("Alex Chen", "Bon point, Jordan. Merci de mettre à jour les dix principaux articles d'aide avant mardi prochain."),
    ("Maya Patel", "Une question : faut-il inviter la liste d'attente à la bêta en même temps ?"),
    ("Sam Rivera", "Commençons par les deux cents premiers utilisateurs, puis ouvrons le reste après avoir vu le taux de plantage."),
    ("Alex Chen", "C'est le plan. J'enverrai le résumé après cet appel. Merci à tous."),
];

pub struct ClearVoiceApp {
    pub settings: Settings,
    pub meetings: Vec<Meeting>,
    pub next_id: u64,
    pub page: Page,
    pub dark: bool,
    pub pal: Palette,

    // Notes workspace
    pub selected_meeting: usize,
    pub notes_tab: NotesTab,
    pub recording: Option<Recording>,
    pub import_open: bool,
    pub import_title: String,
    pub import_text: String,
    pub import_error: Option<String>,

    // Local assistant
    pub scope: Vec<u64>,
    pub chat: Vec<ChatMsg>,
    pub chat_input: String,
    pub pending_chat: Option<PendingChat>,
    pub ollama_status: OllamaStatus,
    pub pending_tags: Option<PendingTags>,
    pub ai_scroll_to_bottom: bool,

    // Audio metering
    pub audio: AudioMonitor,
    pub mic_devices: Vec<String>,
    pub spk_devices: Vec<String>,

    // Real-time RNNoise microphone pipeline (started explicitly from the UI)
    pub noise: Option<NoiseEngine>,
    pub noise_error: Option<String>,

    // Banc d'essai : enregistrement de la voix, débruitage hors ligne, écoute A/B
    pub bench_duration: f32,
    pub bench_recorder: Option<crate::noise::Recorder>,
    pub bench_pending: Option<Receiver<Result<BenchTake, String>>>,
    pub bench_take: Option<BenchTake>,
    pub bench_playing: Option<(crate::noise::Playback, BenchPlayKind)>,
    pub bench_error: Option<String>,
    /// Boost vocal pour l'écoute du banc d'essai : "auto", "0", "12" ou "24" (dB).
    pub bench_boost: String,

    // Chrome
    pub toast: Option<(String, Instant)>,
    pub confirm_reset: bool,
    pub anim_t: f32,
    pub last_tick: Instant,
    pub allow_persist: bool,
    pub theme_ready: bool,
    pub shot: Option<ShotState>,
}

impl ClearVoiceApp {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: AppOptions) -> Self {
        theme::install_fonts(&cc.egui_ctx);

        let p = model::load_state();
        let mut settings = p.settings;
        let mut allow_persist = true;
        if opts.shot.is_some() {
            allow_persist = false;
        }
        if let Some(page) = opts.page {
            settings.page = page.as_str().to_string();
            allow_persist = false;
        }
        if let Some(theme_name) = opts.theme_override {
            settings.theme = if theme_name == "dark" { "dark".into() } else { "light".into() };
            allow_persist = false;
        }

        let dark = settings.theme == "dark";
        theme::apply_theme(&cc.egui_ctx, dark);
        let pal = if dark { Palette::dark() } else { Palette::light() };

        let audio = AudioMonitor::start();
        let (mic_real, spk_real) = audio.device_lists();
        let mic_devices = if mic_real.is_empty() {
            vec![
                settings.device_mic.clone(),
                "Micro casque USB".into(),
                "Haut-parleur de conférence".into(),
            ]
        } else {
            mic_real
        };
        let spk_devices = if spk_real.is_empty() {
            vec![
                settings.device_speaker.clone(),
                "Écouteurs micro USB".into(),
                "Haut-parleur de conférence".into(),
            ]
        } else {
            spk_real
        };
        // De-duplicate while preserving order.
        let mut mics: Vec<String> = Vec::new();
        for d in mic_devices {
            if !mics.contains(&d) {
                mics.push(d);
            }
        }
        let mut spks: Vec<String> = Vec::new();
        for d in spk_devices {
            if !spks.contains(&d) {
                spks.push(d);
            }
        }

        // Sanity check for a selected index in the notes workspace.
        let selected_meeting = 0usize.min(p.meetings.len().saturating_sub(1));
        let start_page = Page::from_str(&settings.page);

        let mut app = Self {
            scope: p.meetings.iter().map(|m| m.id).collect(),
            settings,
            meetings: p.meetings,
            next_id: p.next_id,
            page: start_page,
            dark,
            pal,
            selected_meeting,
            notes_tab: NotesTab::Summary,
            recording: None,
            import_open: false,
            import_title: String::new(),
            import_text: String::new(),
            import_error: None,
            chat: vec![ChatMsg {
                role: ChatRole::Assistant,
                content: "Bonjour ! Je suis votre assistant de réunion local. Je fonctionne entièrement sur cet appareil, vos notes ne quittent donc jamais votre ordinateur.\n\nDemandez-moi de résumer une réunion, de lister les points d'action, de trouver les décisions ou les risques, ou de rédiger un e-mail de suivi. Je comprends le français et l'anglais.".into(),
                engine: Some("Moteur intégré · hors-ligne".into()),
            }],
            chat_input: String::new(),
            pending_chat: None,
            ollama_status: OllamaStatus::Checking,
            pending_tags: None,
            ai_scroll_to_bottom: false,
            audio,
            mic_devices: mics,
            spk_devices: spks,
            noise: None,
            noise_error: None,
            bench_duration: 30.0,
            bench_recorder: None,
            bench_pending: None,
            bench_take: None,
            bench_playing: None,
            bench_error: None,
            bench_boost: "auto".into(),
            toast: None,
            confirm_reset: false,
            anim_t: 0.0,
            last_tick: Instant::now(),
            allow_persist,
            theme_ready: false,
            shot: opts.shot.map(|path| ShotState {
                path,
                frames: 0,
                requested: false,
                saved: false,
            }),
        };
        app.refresh_ollama();
        // Developer-only visual QA hook: lets the screenshot pipeline open harder-to-reach
        // states (modal, transcript tab, live capture, French chat) without persisting anything.
        #[cfg(debug_assertions)]
        if let Ok(qa) = std::env::var("CLEARVOICE_QA") {
            match qa.as_str() {
                "import" => {
                    app.page = Page::Notes;
                    app.import_open = true;
                    app.import_error = None;
                }
                "import_filled" => {
                    app.page = Page::Notes;
                    app.import_open = true;
                    app.import_title = "Revue de conception — intégration mobile".into();
                    app.import_text = SAMPLE_IMPORT.into();
                }
                "import_error" => {
                    app.page = Page::Notes;
                    app.import_open = true;
                    app.import_text = "   ".into();
                    app.finish_import();
                }
                "transcript" => {
                    app.page = Page::Notes;
                    app.notes_tab = NotesTab::Transcript;
                }
                "live" => {
                    app.start_recording();
                }
                "fr" => {
                    app.page = Page::Ai;
                    app.send_chat("Résume en français");
                }
                "email" => {
                    app.page = Page::Ai;
                    app.send_chat("Rédige un e-mail de suivi pour le lancement");
                }
                "empty" => {
                    app.meetings.clear();
                    app.scope.clear();
                    app.page = Page::Notes;
                    app.selected_meeting = 0;
                }
                "bench" => {
                    app.page = Page::Bench;
                    let rate = 48_000u32;
                    let n = rate as usize * 6;
                    let mut seed = 0x1234_5678u32;
                    let mut raw = Vec::with_capacity(n);
                    for i in 0..n {
                        let t = i as f32 / rate as f32;
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let noise = ((seed >> 8) as f32 / 16_777_216.0 * 2.0 - 1.0) * 0.05;
                        let syllable = 0.55 + 0.45 * (t * 7.0).sin();
                        let phrase = if (t % 2.2) < 1.55 {
                            0.7 + 0.3 * (t * 2.1).sin()
                        } else {
                            0.0
                        };
                        let voice = (t * std::f32::consts::TAU * 170.0).sin() * 0.16 * syllable * phrase
                            + (t * std::f32::consts::TAU * 340.0).sin() * 0.07 * syllable * phrase
                            + (t * std::f32::consts::TAU * 510.0).sin() * 0.03 * syllable * phrase;
                        raw.push((voice + noise).clamp(-1.0, 1.0));
                    }
                    app.bench_take = Some(BenchTake::from_raw(raw, rate, app.settings.noise_level));
                }
                _ => {}
            }
        }
        app
    }

    pub fn persist(&self) {
        if !self.allow_persist {
            return;
        }
        let snap = Persisted {
            settings: self.settings.clone(),
            meetings: self.meetings.clone(),
            next_id: self.next_id,
        };
        model::save_state(&snap);
    }

    /// Live metrics of the noise reduction engine (zeros when stopped).
    pub fn noise_stats(&self) -> NoiseStats {
        self.noise.as_ref().map(|e| e.stats()).unwrap_or_default()
    }

    /// True while the real-time denoising pipeline is capturing and playing audio.
    pub fn noise_running(&self) -> bool {
        self.noise.as_ref().map(|e| e.is_running()).unwrap_or(false)
    }

    /// Start the real-time RNNoise pipeline on the selected microphone and speaker.
    pub fn start_noise_engine(&mut self) {
        self.shutdown_noise_engine();
        match NoiseEngine::start(
            &self.settings.device_mic,
            &self.settings.device_speaker,
            self.settings.noise_level,
        ) {
            Ok(engine) => {
                engine.set_bypass(!self.settings.mic_nc);
                engine.set_boost_db(self.settings.voice_boost_db as f32);
                self.noise = Some(engine);
                self.noise_error = None;
                self.toast("Réduction du bruit démarrée · micro en direct vers le haut-parleur");
            }
            Err(e) => {
                eprintln!("noise engine: {e}");
                self.noise = None;
                self.noise_error = Some(e.clone());
                self.toast(format!("Moteur audio indisponible : {e}"));
            }
        }
    }

    /// Stop the pipeline and release the audio devices.
    pub fn stop_noise_engine(&mut self) {
        if self.shutdown_noise_engine() {
            self.toast("Réduction du bruit arrêtée");
        }
    }

    fn shutdown_noise_engine(&mut self) -> bool {
        match self.noise.take() {
            Some(engine) => {
                engine.stop();
                true
            }
            None => false,
        }
    }

    /// Start the engine if stopped, stop it if running.
    pub fn toggle_noise_engine(&mut self) {
        if self.noise.is_some() {
            self.stop_noise_engine();
        } else {
            self.start_noise_engine();
        }
    }

    /// Keep the running engine in sync with saved settings and device choices.
    fn sync_noise_engine(&mut self) {
        let Some(engine) = self.noise.as_ref() else {
            return;
        };
        if !engine.is_running() {
            self.noise = None;
            self.noise_error = Some("Flux audio interrompu (périphérique déconnecté ou occupé)".into());
            return;
        }
        engine.set_intensity(self.settings.noise_level);
        engine.set_bypass(!self.settings.mic_nc);
        engine.set_boost_db(self.settings.voice_boost_db as f32);
        let devices_changed = engine.mic_name() != self.settings.device_mic
            || engine.spk_name() != self.settings.device_speaker;
        if devices_changed {
            // Device selection changed while running: reopen streams on the new devices.
            self.start_noise_engine();
        }
    }

    pub fn set_page(&mut self, page: Page) {
        self.page = page;
        self.settings.page = page.as_str().to_string();
        self.persist();
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn refresh_ollama(&mut self) {
        // Discover models from the configured OpenAI-compatible endpoint.
        let base = self.settings.api_base.clone();
        let key = self.settings.api_key.clone();
        let (tx, rx) = mpsc::channel::<Result<Vec<String>, String>>();
        let _ = std::thread::Builder::new()
            .name("cv-api-models".into())
            .spawn(move || {
                let _ = tx.send(llm_client::list_models(&base, &key));
            });
        self.pending_tags = Some(PendingTags { rx });
        self.ollama_status = OllamaStatus::Checking;
    }

    pub fn ollama_models(&self) -> &[String] {
        match &self.ollama_status {
            OllamaStatus::Available(m) => m,
            _ => &[],
        }
    }

    /// Model selected for the configured OpenAI-compatible endpoint. Requires a
    /// successful model discovery so we know the endpoint is actually reachable.
    pub fn effective_api_model(&self) -> Option<String> {
        let models = self.ollama_models();
        if models.is_empty() {
            return None;
        }
        let want = self.settings.api_model.trim();
        if want.is_empty() {
            return None;
        }
        Some(pick_model(want, models).unwrap_or_else(|| want.to_string()))
    }

    /// Backwards-compatible alias for the active API model.
    pub fn effective_ollama_model(&self) -> Option<String> {
        self.effective_api_model()
    }

    /// True when the next chat turn should go to the configured API endpoint.
    pub fn will_use_ollama(&self) -> bool {
        self.settings.prefer_ollama && self.effective_api_model().is_some()
    }

    pub fn scope_refs(&self) -> Vec<&Meeting> {
        self.meetings
            .iter()
            .filter(|m| self.scope.contains(&m.id))
            .collect()
    }

    pub fn embedded_answer(&self, question: &str) -> String {
        let refs = self.scope_refs();
        let ans = llm::answer(
            question,
            &refs,
            &self.settings.summary_length,
            self.settings.include_speakers,
        );
        if self.settings.accent_fix {
            crate::accents::correct_text(&ans)
        } else {
            ans
        }
    }

    pub fn send_chat(&mut self, text: &str) {
        let q = text.trim().to_string();
        if q.is_empty() || self.pending_chat.is_some() {
            return;
        }
        self.chat.push(ChatMsg {
            role: ChatRole::User,
            content: q.clone(),
            engine: None,
        });
        self.chat_input.clear();
        self.ai_scroll_to_bottom = true;

        if self.will_use_ollama() {
            if let Some(model) = self.effective_api_model() {
                let refs = self.scope_refs();
                let context = llm::build_context(&refs, 12_000);
                let prompt = format!(
                    "Below are my meeting notes, on my own computer.\n\n{context}\n\n---\nMy question: {q}\n\nAnswer using only these notes. Reply in the same language as my question. Keep it concise and practical.",
                    context = if context.trim().is_empty() {
                        "(No notes are selected.)".to_string()
                    } else {
                        context
                    },
                    q = q
                );
                let base = self.settings.api_base.clone();
                let system = llm::system_prompt().to_string();
                let temp = self.settings.temperature;
                let model_thread = model.clone();
                let api_key = self.settings.api_key.clone();
                let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
                let _ = std::thread::Builder::new()
                    .name("cv-api-chat".into())
                    .spawn(move || {
                        let res = llm_client::chat(&base, &model_thread, &system, &prompt, temp, &api_key);
                        let _ = tx.send(res);
                    });
                self.pending_chat = Some(PendingChat {
                    rx,
                    question: q,
                    model,
                });
                return;
            }
        }

        let ans = self.embedded_answer(&q);
        self.chat.push(ChatMsg {
            role: ChatRole::Assistant,
            content: ans,
            engine: Some("Moteur intégré · hors-ligne".into()),
        });
    }

    pub fn summarize_idx(&mut self, idx: usize) {
        let length = self.settings.summary_length.clone();
        let speakers = self.settings.include_speakers;
        let stamp = format!("{} à {}", model::date_short(0), model::time_now_label());
        let accent_fix = self.settings.accent_fix;
        if let Some(m) = self.meetings.get_mut(idx) {
            let mut s = llm::summarize(m, &length, speakers, "Moteur intégré · extractif", &stamp);
            if accent_fix {
                correct_summary_accents(&mut s);
            }
            m.summary = Some(s);
        }
    }

    pub fn summarize_selected(&mut self) {
        let idx = self.selected_meeting;
        if idx < self.meetings.len() {
            self.summarize_idx(idx);
            self.notes_tab = NotesTab::Summary;
            self.toast("Résumé actualisé sur cet appareil");
            self.persist();
        }
    }

    pub fn start_recording(&mut self) {
        if self.recording.is_some() {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let title = format!("Nouvelle réunion — {}", model::date_weekday_long(0));
        let date = format!("{}, {}", model::date_short(0), model::time_now_label());
        let m = Meeting {
            id,
            title,
            date,
            duration_secs: 0,
            source: "Capture en direct · transcription de démo".into(),
            segments: Vec::new(),
            summary: None,
        };
        self.meetings.insert(0, m);
        self.scope.push(id);
        self.selected_meeting = 0;
        self.notes_tab = NotesTab::Transcript;
        self.recording = Some(Recording {
            meeting_id: id,
            script_idx: 0,
            elapsed: 0.0,
            next_line_at: 0.9,
            paused: false,
        });
        self.page = Page::Notes;
        self.settings.page = "notes".into();
        self.import_open = false;
        self.persist();
    }

    pub fn toggle_pause_recording(&mut self) {
        if let Some(rec) = self.recording.as_mut() {
            rec.paused = !rec.paused;
        }
    }

    pub fn stop_recording(&mut self, cancel: bool) {
        let Some(rec) = self.recording.take() else {
            return;
        };
        if cancel {
            if let Some(idx) = self.meetings.iter().position(|m| m.id == rec.meeting_id) {
                self.meetings.remove(idx);
                self.scope.retain(|id| *id != rec.meeting_id);
                self.selected_meeting = self.selected_meeting.min(self.meetings.len().saturating_sub(1));
            }
            self.notes_tab = NotesTab::Summary;
            self.toast("Enregistrement abandonné");
            self.persist();
            return;
        }
        let Some(idx) = self.meetings.iter().position(|m| m.id == rec.meeting_id) else {
            return;
        };
        if self.meetings[idx].segments.is_empty() {
            self.meetings.remove(idx);
            self.scope.retain(|id| *id != rec.meeting_id);
            self.selected_meeting = self.selected_meeting.min(self.meetings.len().saturating_sub(1));
            self.notes_tab = NotesTab::Summary;
            self.toast("Aucune parole captée — enregistrement abandonné");
        } else {
            self.meetings[idx].duration_secs = (rec.elapsed.ceil() as u32).max(1);
            if self.settings.auto_summarize {
                self.summarize_idx(idx);
                self.notes_tab = NotesTab::Summary;
                self.toast("Enregistrement arrêté · résumé prêt sur cet appareil");
            } else {
                self.notes_tab = NotesTab::Transcript;
                self.toast("Enregistrement sauvegardé · résumé auto désactivé");
            }
            self.selected_meeting = idx;
        }
        self.persist();
    }

    pub fn draft_followup(&mut self, meeting_idx: usize) {
        let Some(m) = self.meetings.get(meeting_idx) else {
            return;
        };
        let id = m.id;
        let has_any = self.meetings.iter().any(|m| self.scope.contains(&m.id));
        if !has_any || !self.scope.contains(&id) {
            self.scope = vec![id];
        } else {
            // Focus the follow-up on the meeting that was requested.
            self.scope = vec![id];
        }
        self.page = Page::Ai;
        self.settings.page = "ai".into();
        self.send_chat("Rédige un e-mail de suivi pour cette réunion.");
        self.persist();
    }

    pub fn reset_demo_data(&mut self) {
        let fresh = model::fresh_state();
        self.next_id = fresh.next_id;
        self.scope = fresh.meetings.iter().map(|m| m.id).collect();
        self.meetings = fresh.meetings;
        self.selected_meeting = 0;
        self.notes_tab = NotesTab::Summary;
        self.recording = None;
        self.chat.truncate(1);
        self.pending_chat = None;
        self.import_open = false;
        self.toast("Notes d'exemple et réglages par défaut restaurés");
        self.persist();
    }

    fn tick(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = (now.duration_since(self.last_tick).as_secs_f32()).clamp(0.0, 0.1);
        self.last_tick = now;
        self.anim_t += dt;

        if let Some(mut rec) = self.recording.take() {
            if !rec.paused {
                rec.elapsed += dt;
                while rec.script_idx < LIVE_SCRIPT.len() && rec.elapsed >= rec.next_line_at {
                    if let Some(m) = self.meetings.iter_mut().find(|m| m.id == rec.meeting_id) {
                        let (speaker, text) = LIVE_SCRIPT[rec.script_idx];
                        m.segments.push(Segment {
                            speaker: speaker.to_string(),
                            start: rec.elapsed as u32,
                            text: text.to_string(),
                        });
                        m.duration_secs = (rec.elapsed + 0.5) as u32;
                    }
                    rec.script_idx += 1;
                    rec.next_line_at += 2.1;
                }
            }
            if let Some(m) = self.meetings.iter_mut().find(|m| m.id == rec.meeting_id) {
                m.duration_secs = (rec.elapsed as u32).max(1);
            }
            self.recording = Some(rec);
            ctx.request_repaint_after(Duration::from_millis(40));
        }

        self.sync_noise_engine();
        if self.noise.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        self.poll_bench(ctx);

        // Pull freshly enumerated device names once the worker thread has them.
        let (mics, spks) = self.audio.device_lists();
        if !mics.is_empty() {
            self.mic_devices = mics;
        }
        if !spks.is_empty() {
            self.spk_devices = spks;
        }
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        // API model discovery (GET /v1/models).
        let tags_ev: Option<Result<Vec<String>, String>> = match self.pending_tags.as_ref() {
            Some(p) => match p.rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("Vérification de l'API interrompue".into())),
            },
            None => None,
        };
        if let Some(ev) = tags_ev {
            self.pending_tags = None;
            self.ollama_status = match ev {
                Ok(models) => OllamaStatus::Available(models),
                Err(e) => {
                    eprintln!("API discovery: {e}");
                    OllamaStatus::Unavailable
                }
            };
        } else if self.pending_tags.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        // Chat completion.
        let chat_ev: Option<Result<String, String>> = match self.pending_chat.as_ref() {
            Some(p) => match p.rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("Le traitement API s'est arrêté de façon inattendue".into())),
            },
            None => None,
        };
        if let Some(ev) = chat_ev {
            if let Some(pending) = self.pending_chat.take() {
                match ev {
                    Ok(reply) => {
                        let engine = format!("API · {} · boucle locale", pending.model);
                        let content = if self.settings.accent_fix {
                            crate::accents::correct_text(&reply)
                        } else {
                            reply
                        };
                        self.chat.push(ChatMsg {
                            role: ChatRole::Assistant,
                            content,
                            engine: Some(engine),
                        });
                    }
                    Err(err) => {
                        let ans = self.embedded_answer(&pending.question);
                        self.chat.push(ChatMsg {
                            role: ChatRole::Assistant,
                            content: ans,
                            engine: Some("Moteur intégré · secours".into()),
                        });
                        self.toast("API indisponible — réponse générée localement");
                        eprintln!("API chat fallback: {err}");
                    }
                }
                self.ai_scroll_to_bottom = true;
            }
        } else if self.pending_chat.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        // Expire toast.
        if let Some((_, at)) = &self.toast {
            if at.elapsed() > Duration::from_millis(2800) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let pal = self.pal;
        let current = self.page;
        let meetings_count = self.meetings.len();
        let shields = [
            self.settings.mic_nc,
            self.settings.speaker_nc,
            self.settings.echo_cancel,
            self.settings.voice_cancel,
        ]
        .iter()
        .filter(|x| **x)
        .count();
        let mut go: Option<Page> = None;

        egui::SidePanel::left("cv_sidebar")
            .exact_width(228.0)
            .resizable(false)
            .frame(
                Frame::none()
                    .fill(pal.sidebar)
                    .inner_margin(Margin {
                        left: 16.0,
                        right: 16.0,
                        top: 18.0,
                        bottom: 14.0,
                    }),
            )
            .show(ctx, |ui| {
                let right_edge = ui.max_rect().right() + 16.0;
                let top_edge = ui.max_rect().top() - 18.0;
                let bottom_edge = ui.max_rect().bottom() + 14.0;
                ui.painter().line_segment(
                    [pos2(right_edge, top_edge), pos2(right_edge, bottom_edge)],
                    Stroke::new(1.0_f32, pal.border),
                );

                // Brand block.
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                    widgets::paint_logo(ui.painter(), rect, 11.0);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(theme::semi("ClearVoice", 17.0).color(pal.text));
                            widgets::pill(ui, &pal, "LOCAL", pal.accent_soft, pal.accent);
                        });
                        ui.label(
                            theme::semi("Assistant de réunion local", 10.5).color(pal.muted),
                        );
                    });
                });

                ui.add_space(22.0);
                section_label(ui, "ESPACE DE TRAVAIL", &pal);
                ui.add_space(4.0);

                if nav_item(ui, &pal, Icon::Home, "Accueil", current == Page::Home, None) {
                    go = Some(Page::Home);
                }
                if nav_item(
                    ui,
                    &pal,
                    Icon::Notes,
                    "Notes de réunion",
                    current == Page::Notes,
                    Some(&meetings_count.to_string()),
                ) {
                    go = Some(Page::Notes);
                }
                if nav_item(ui, &pal, Icon::Spark, "Assistant IA", current == Page::Ai, Some("Local")) {
                    go = Some(Page::Ai);
                }
                if nav_item(ui, &pal, Icon::Wave, "Banc d'essai", current == Page::Bench, None) {
                    go = Some(Page::Bench);
                }

                ui.add_space(16.0);
                section_label(ui, "SYSTÈME", &pal);
                ui.add_space(4.0);
                if nav_item(ui, &pal, Icon::Settings, "Réglages", current == Page::Settings, None) {
                    go = Some(Page::Settings);
                }

                // Footer pinned near the bottom.
                let footer_space = (ui.available_height() - 132.0).max(10.0);
                ui.add_space(footer_space);

                let w = ui.available_width();
                Frame::none()
                    .fill(pal.surface2)
                    .rounding(Rounding::same(14.0))
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.set_width(w - 24.0);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                            let col = if shields > 0 { pal.success } else { pal.warning };
                            ui.painter().circle_filled(r.center(), 4.5, alpha(col, 55));
                            ui.painter().circle_filled(r.center(), 2.8, col);
                            ui.add_space(-2.0);
                            ui.label(
                                theme::semi(
                                    if shields > 0 { "Protection active" } else { "Protection en pause" },
                                    12.0,
                                )
                                .color(pal.text),
                            );
                        });
                        ui.add_space(2.0);
                        ui.label(
                            theme::semi(
                                format!("{} boucliers sur 4 actifs · l'audio reste local", shields),
                                10.5,
                            )
                            .color(pal.muted),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let labels = ["Micro", "Haut-parleur", "Écho", "Voix"];
                            let states = [
                                self.settings.mic_nc,
                                self.settings.speaker_nc,
                                self.settings.echo_cancel,
                                self.settings.voice_cancel,
                            ];
                            for i in 0..4 {
                                let (r, _) = ui.allocate_exact_size(vec2(18.0, 4.0), Sense::hover());
                                let col = if states[i] { pal.accent } else { pal.track };
                                ui.painter().rect_filled(r, Rounding::same(2.0), col);
                                let _ = labels[i];
                            }
                        });
                    });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label(theme::mono("v1.0.0", 10.0).color(pal.faint));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(theme::semi("Privé par conception", 10.0).color(pal.faint));
                    });
                });
            });

        if let Some(page) = go {
            if page != self.page {
                self.set_page(page);
            }
        }
    }

    fn import_modal(&mut self, ctx: &egui::Context) {
        if !self.import_open {
            return;
        }
        let pal = self.pal;
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("cv_modal_dim"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(rect, Rounding::ZERO, Color32::from_rgba_unmultiplied(10, 12, 24, 110));
            });

        let mut close = false;
        let mut do_import = false;
        let mut load_sample = false;

        egui::Window::new("cv_import_window")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(640.0)
            .max_width(640.0)
            .frame(
                Frame::none()
                    .fill(pal.surface)
                    .rounding(Rounding::same(18.0))
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::same(22.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    widgets::icon_tile(ui, Icon::Import, 36.0, pal.accent_soft, pal.accent);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(theme::semi("Importer une transcription", 17.0).color(pal.text));
                        ui.label(
                            theme::semi("Collez une conversation depuis n'importe quelle réunion ou appel.", 12.0)
                                .color(pal.muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if close_icon_button(ui, &pal) {
                            close = true;
                        }
                    });
                });
                ui.add_space(14.0);
                field_label(ui, "TITRE DE LA RÉUNION (FACULTATIF)", &pal);
                ui.add_space(4.0);
                text_input(
                    ui,
                    &pal,
                    &mut self.import_title,
                    "ex. Revue de conception — intégration mobile",
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    field_label(ui, "TRANSCRIPTION", &pal);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button_ex(ui, &pal, "Utiliser un exemple", None, BtnKind::Ghost, true, 26.0, 11.5).clicked() {
                            load_sample = true;
                        }
                    });
                });
                ui.add_space(4.0);
                text_area(
                    ui,
                    &pal,
                    &mut self.import_text,
                    "Maya : Nous avons convenu de livrer vendredi.\nSam : J'enverrai la liste finale des fonctionnalités avant mercredi.\nAlex : Un risque : les articles d'aide sont obsolètes.",
                    9,
                );
                ui.add_space(4.0);
                ui.label(
                    theme::semi("Une ligne par prise de parole, au format  Locuteur : ce qui a été dit.  Le moteur intégré extrait localement les notes, actions, décisions et risques.", 11.0)
                        .color(pal.muted),
                );
                if let Some(err) = &self.import_error {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        widgets::icon_widget(ui, Icon::Warn, 15.0, pal.danger);
                        ui.add_space(-2.0);
                        ui.label(theme::semi(err.clone(), 12.0).color(pal.danger));
                    });
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.label(theme::semi("Traité sur cet appareil · jamais envoyé", 11.0).color(pal.faint));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, &pal, "Importer et résumer", Some(Icon::Spark), BtnKind::Primary, true).clicked() {
                            do_import = true;
                        }
                        if widgets::button(ui, &pal, "Annuler", None, BtnKind::Secondary, true).clicked() {
                            close = true;
                        }
                    });
                });
            });

        if load_sample {
            self.import_title = "Revue de conception — intégration mobile".into();
            self.import_text = SAMPLE_IMPORT.to_string();
            self.import_error = None;
        }
        if do_import {
            self.finish_import();
        }
        if close || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.import_open = false;
            self.import_error = None;
        }
    }

    fn finish_import(&mut self) {
        let mut segments = parse_transcript(&self.import_text);
        if self.settings.accent_fix {
            for seg in &mut segments {
                seg.text = crate::accents::correct_text(&seg.text);
            }
        }
        if segments.is_empty() {
            self.import_error = Some("Ajoutez au moins une ligne du type « Maya : Nous avons convenu de livrer vendredi. »".into());
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let title = if self.import_title.trim().is_empty() {
            format!("Réunion importée — {}", model::date_short(0))
        } else {
            self.import_title.trim().to_string()
        };
        let last_start = segments.last().map(|s| s.start).unwrap_or(0);
        let mut meeting = Meeting {
            id,
            title,
            date: format!("{}, {}", model::date_short(0), model::time_now_label()),
            duration_secs: (last_start + 35).max(60),
            source: "Transcription importée".into(),
            segments,
            summary: None,
        };
        let length = self.settings.summary_length.clone();
        let speakers = self.settings.include_speakers;
        let stamp = format!("{} à {}", model::date_short(0), model::time_now_label());
        let mut summary = llm::summarize(
            &meeting,
            &length,
            speakers,
            "Moteur intégré · extractif",
            &stamp,
        );
        if self.settings.accent_fix {
            correct_summary_accents(&mut summary);
        }
        meeting.summary = Some(summary);
        self.meetings.insert(0, meeting);
        self.scope.push(id);
        self.selected_meeting = 0;
        self.notes_tab = NotesTab::Summary;
        self.import_open = false;
        self.import_title.clear();
        self.import_text.clear();
        self.import_error = None;
        self.page = Page::Notes;
        self.settings.page = "notes".into();
        self.toast("Transcription importée et résumée localement");
        self.persist();
    }

    fn toast_layer(&mut self, ctx: &egui::Context) {
        let Some((msg, at)) = self.toast.clone() else {
            return;
        };
        if at.elapsed() > Duration::from_millis(2800) {
            self.toast = None;
            return;
        }
        let pal = self.pal;
        egui::Area::new(egui::Id::new("cv_toast"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, [-24.0, -20.0])
            .show(ctx, |ui| {
                Frame::none()
                    .fill(if self.dark { pal.surface2 } else { Color32::from_rgb(0x1C, 0x1F, 0x20) })
                    .rounding(Rounding::same(12.0))
                    .stroke(Stroke::new(1.0_f32, if self.dark { pal.border_strong } else { Color32::from_rgb(0x2E, 0x31, 0x33) }))
                    .inner_margin(Margin::symmetric(14.0, 10.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            widgets::icon_widget(ui, Icon::Check, 15.0, Color32::from_rgb(0x4E, 0xD9, 0xBC));
                            ui.add_space(-2.0);
                            ui.label(theme::semi(msg, 12.5).color(Color32::WHITE));
                        });
                    });
            });
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.as_mut() else {
            return;
        };
        ctx.request_repaint();
        shot.frames += 1;
        if shot.frames == 100 && !shot.requested {
            shot.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        let mut captured: Option<std::sync::Arc<egui::ColorImage>> = None;
        if shot.requested {
            ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Screenshot { image, .. } = ev {
                        captured = Some(image.clone());
                        break;
                    }
                }
            });
        }
        if let Some(img) = captured {
            match save_png(&img, &shot.path) {
                Ok(()) => {
                    shot.saved = true;
                    eprintln!(
                        "screenshot saved after {} frames: {} ({}x{})",
                        shot.frames,
                        shot.path.display(),
                        img.size[0],
                        img.size[1]
                    );
                }
                Err(e) => eprintln!("screenshot save failed: {e}"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if shot.frames > 600 {
            eprintln!("screenshot timed out after {} frames", shot.frames);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for ClearVoiceApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        self.poll_background(ctx);

        let want_dark = self.settings.theme == "dark";
        if self.dark != want_dark {
            self.dark = want_dark;
            self.pal = if want_dark { Palette::dark() } else { Palette::light() };
        }
        // eframe applies its own default style after the creator closure returns, so make
        // sure our palette-derived style is re-applied on the first real frame as well.
        if !self.theme_ready || self.dark != want_dark {
            theme::apply_theme(ctx, self.dark);
            self.theme_ready = true;
        }
        let pal = self.pal;

        self.sidebar(ctx);

        egui::CentralPanel::default()
            .frame(
                Frame::none()
                    .fill(pal.bg)
                    .inner_margin(Margin {
                        left: 24.0,
                        right: 24.0,
                        top: 18.0,
                        bottom: 16.0,
                    }),
            )
            .show(ctx, |ui| match self.page {
                Page::Home => self.home_page(ui, &pal),
                Page::Notes => self.notes_page(ui, &pal),
                Page::Ai => self.ai_page(ui, &pal),
                Page::Bench => self.bench_page(ui, &pal),
                Page::Settings => self.settings_page(ui, &pal),
            });

        self.import_modal(ctx);
        self.toast_layer(ctx);

        // Keep the wave visualiser alive on the dashboard.
        let any_shield = self.settings.mic_nc
            || self.settings.speaker_nc
            || self.settings.echo_cancel
            || self.settings.voice_cancel;
        if self.shot.is_some() {
            ctx.request_repaint();
        } else if self.page == Page::Home && any_shield {
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        self.handle_screenshot(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist();
    }
}

// ---------------------------------------------------------------------------
// Shared helpers (free functions)
// ---------------------------------------------------------------------------

pub fn pick_model(want: &str, models: &[String]) -> Option<String> {
    if models.is_empty() {
        return None;
    }
    if let Some(m) = models.iter().find(|m| m.as_str() == want) {
        return Some(m.clone());
    }
    let want_base = want.split(':').next().unwrap_or(want);
    if let Some(m) = models.iter().find(|m| m.split(':').next().unwrap_or(m) == want_base) {
        return Some(m.clone());
    }
    Some(models[0].clone())
}

fn section_label(ui: &mut Ui, text: &str, pal: &Palette) {
    ui.label(theme::semi(text, 10.0).color(pal.faint));
}

fn field_label(ui: &mut Ui, text: &str, pal: &Palette) {
    ui.label(theme::semi(text, 10.0).color(pal.muted));
}

fn nav_item(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, selected: bool, badge: Option<&str>) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, Rounding::same(11.0), pal.accent_soft);
        // Small accent marker on the left.
        let marker = egui::Rect::from_center_size(pos2(rect.left() + 5.0, rect.center().y), vec2(3.0, 18.0));
        painter.rect_filled(marker, Rounding::same(1.5), pal.accent);
    } else if hovered {
        painter.rect_filled(rect, Rounding::same(11.0), pal.surface2);
    }
    let color = if selected { pal.accent } else if hovered { pal.text } else { pal.muted };
    let icon_rect = egui::Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(18.0, 18.0));
    widgets::paint_icon(painter, icon_rect, icon, color);
    painter.text(
        pos2(rect.left() + 46.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(13.5, FontFamily::Name("Semi".into())),
        if selected { pal.accent } else { pal.text },
    );
    if let Some(b) = badge {
        let is_local = b == "Local";
        let (bg, fg) = if is_local {
            (if selected { alpha(pal.accent, 26) } else { pal.accent_soft }, pal.accent)
        } else {
            (pal.surface2, pal.muted)
        };
        let font = FontId::new(10.0, FontFamily::Name("Semi".into()));
        let galley = ui.fonts(|f| f.layout_no_wrap(b.to_owned(), font, fg));
        let w = (galley.size().x + 14.0).max(24.0);
        let r = egui::Rect::from_center_size(pos2(rect.right() - 12.0 - w * 0.5, rect.center().y), vec2(w, 20.0));
        painter.rect_filled(r, Rounding::same(10.0), bg);
        painter.galley(pos2(r.center().x - galley.size().x * 0.5, r.center().y - galley.size().y * 0.5), galley, fg);
    }
    if hovered {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    } else {
        resp.clicked()
    }
}

/// Full-width single-line input with a soft rounded container. Returns the inner response.
pub fn text_input(ui: &mut Ui, pal: &Palette, value: &mut String, hint: &str) -> Response {
    let w = ui.available_width();
    let mut inner: Option<Response> = None;
    Frame::none()
        .fill(pal.surface2)
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::symmetric(11.0, 8.0))
        .show(ui, |ui| {
            ui.set_min_width((w - 24.0).max(20.0));
            ui.set_max_width((w - 24.0).max(20.0));
            let r = ui.add(
                TextEdit::singleline(value)
                    .frame(false)
                    .hint_text(egui::RichText::new(hint).color(pal.faint).size(12.5))
                    .desired_width(f32::INFINITY)
                    .font(FontId::new(13.0, FontFamily::Proportional))
                    .text_color(pal.text),
            );
            inner = Some(r);
        });
    inner.unwrap_or_else(|| ui.interact(ui.max_rect(), ui.id().with("missing_input"), Sense::hover()))
}

/// Full-width multi-line editor with the same container style.
pub fn text_area(ui: &mut Ui, pal: &Palette, value: &mut String, hint: &str, rows: usize) -> Response {
    let w = ui.available_width();
    let mut inner: Option<Response> = None;
    Frame::none()
        .fill(pal.surface2)
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::symmetric(11.0, 8.0))
        .show(ui, |ui| {
            ui.set_min_width((w - 24.0).max(20.0));
            ui.set_max_width((w - 24.0).max(20.0));
            let r = ui.add(
                TextEdit::multiline(value)
                    .frame(false)
                    .hint_text(egui::RichText::new(hint).color(pal.faint).size(12.5))
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .font(FontId::new(13.0, FontFamily::Proportional))
                    .text_color(pal.text),
            );
            inner = Some(r);
        });
    inner.unwrap_or_else(|| ui.interact(ui.max_rect(), ui.id().with("missing_area"), Sense::hover()))
}

pub fn close_icon_button(ui: &mut Ui, pal: &Palette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, Rounding::same(8.0), pal.surface2);
    }
    widgets::paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
        Icon::Close,
        if resp.hovered() { pal.text } else { pal.muted },
    );
    if resp.hovered() {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    } else {
        resp.clicked()
    }
}

const SAMPLE_IMPORT: &str = "Maya : Merci d'avoir rejoint le point d'intégration. Nous avons convenu de décaler le lancement à lundi pour importer d'abord les données clients.\nSam : J'enverrai le brouillon de l'e-mail de bienvenue vendredi et je partagerai la liste de contrôle avec l'équipe support.\nMaya : Un point m'inquiète : la vidéo de formation est trop longue, les nouveaux administrateurs risquent de la passer. Il faudrait la découper en trois modules courts.\nAlex : D'accord. Je mets à jour l'article du centre d'aide avant mercredi et je confirme la liste finale des participants demain.\nSam : Planifions aussi deux sessions de questions-réponses en direct la première semaine pour que l'équipe de la côte ouest puisse participer.";

fn parse_mmss(s: &str) -> Option<u32> {
    let t = s.trim().trim_matches(|c| c == '[' || c == ']' || c == '(' || c == ')').trim();
    let mut parts = t.split(':');
    let a: u32 = parts.next()?.trim().parse().ok()?;
    let b: u32 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || b >= 60 {
        return None;
    }
    Some(a * 60 + b)
}

/// Parses loose "Speaker: text" transcripts, supporting bracketed or leading timestamps
/// and continuation lines. Falls back to a single speaker for unlabelled text.

/// Apply the offline French accent correction to every text field of a summary.
fn correct_summary_accents(s: &mut Summary) {
    s.overview = crate::accents::correct_text(&s.overview);
    for b in &mut s.bullets {
        *b = crate::accents::correct_text(b);
    }
    for a in &mut s.action_items {
        a.text = crate::accents::correct_text(&a.text);
    }
    for d in &mut s.decisions {
        *d = crate::accents::correct_text(d);
    }
    for r in &mut s.risks {
        *r = crate::accents::correct_text(r);
    }
}

pub fn parse_transcript(text: &str) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let mut last_start: u32 = 0;
    for raw in text.lines() {
        let mut line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let mut explicit_start: Option<u32> = None;
        // Leading "[00:12]" or "00:12 -" / "00:12:" style timestamps.
        if line.starts_with('[') {
            if let Some(end) = line.find(']') {
                if let Some(sec) = parse_mmss(&line[1..end]) {
                    explicit_start = Some(sec);
                    line = line[end + 1..].trim_start();
                }
            }
        } else if line.len() >= 6 && line.as_bytes().get(2) == Some(&b':') {
            let head = &line[..5.min(line.len())];
            if let Some(sec) = parse_mmss(head) {
                let rest = line[5..].trim_start_matches(|c: char| c == '-' || c == '–' || c == '—' || c == '|' || c == ' ' || c == ':');
                explicit_start = Some(sec);
                line = rest;
            }
        }
        if line.is_empty() {
            continue;
        }
        let mut handled = false;
        if let Some((spk, rest)) = line.split_once(':') {
            let cand = spk.trim();
            let rest_trim = rest.trim();
            let looks_like_time = cand.chars().all(|c| c.is_ascii_digit() || c == ':');
            if !looks_like_time
                && !cand.is_empty()
                && cand.chars().count() <= 32
                && cand.split_whitespace().count() <= 3
                && cand.chars().any(|c| c.is_alphabetic())
                && !rest_trim.is_empty()
            {
                let start = explicit_start.unwrap_or(if out.is_empty() { 0 } else { last_start + 24 });
                last_start = start;
                out.push(Segment {
                    speaker: cand.to_string(),
                    start,
                    text: rest_trim.to_string(),
                });
                handled = true;
            }
        }
        if !handled {
            if let Some(last) = out.last_mut() {
                if !last.text.is_empty() {
                    last.text.push(' ');
                }
                last.text.push_str(line);
            } else {
                let start = explicit_start.unwrap_or(0);
                last_start = start;
                out.push(Segment {
                    speaker: "Speaker 1".into(),
                    start,
                    text: line.to_string(),
                });
            }
        }
    }
    // Trim whitespace from every utterance.
    for s in &mut out {
        s.speaker = s.speaker.trim().to_string();
        s.text = s.text.trim().to_string();
    }
    out.retain(|s| !s.text.is_empty());
    out
}

fn save_png(img: &egui::ColorImage, path: &Path) -> Result<(), String> {
    let [w, h] = img.size;
    if w == 0 || h == 0 {
        return Err("empty screenshot".into());
    }
    let mut buf: Vec<u8> = Vec::with_capacity(w * h * 4);
    for p in &img.pixels {
        buf.push(p.r());
        buf.push(p.g());
        buf.push(p.b());
        buf.push(p.a());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("cannot create folder: {e}"))?;
        }
    }
    ::image::save_buffer(path, &buf, w as u32, h as u32, ::image::ColorType::Rgba8)
        .map_err(|e| format!("cannot write PNG: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_speaker_transcripts_with_timestamps() {
        let segs = parse_transcript(
            "Maya: We agreed to ship on Friday.\nSam: I will send the final feature list by Wednesday.\n\n[01:10] Alex: One risk is that support articles are outdated.",
        );
        assert_eq!(segs.len(), 3);
        assert_eq!(segs[0].speaker, "Maya");
        assert_eq!(segs[0].start, 0);
        assert!(segs[1].text.starts_with("I will send"));
        assert_eq!(segs[2].speaker, "Alex");
        assert_eq!(segs[2].start, 70);

        let with_leading_time = parse_transcript("00:05 Maya: Hello team.\n00:09 - Sam: Ready when you are.\nContinuation line.");
        assert_eq!(with_leading_time.len(), 2);
        assert_eq!(with_leading_time[1].speaker, "Sam");
        assert_eq!(with_leading_time[1].start, 9);
        assert!(with_leading_time[1].text.ends_with("Continuation line."));

        let single = parse_transcript("Just a block of text without speaker labels.");
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].speaker, "Speaker 1");
        assert!(parse_transcript("   \n\n ").is_empty());
    }

    #[test]
    fn picks_matching_or_first_ollama_model() {
        let models = vec!["qwen2.5:3b".to_string(), "llama3.2:latest".to_string()];
        assert_eq!(pick_model("llama3.2", &models).as_deref(), Some("llama3.2:latest"));
        assert_eq!(pick_model("qwen2.5:3b", &models).as_deref(), Some("qwen2.5:3b"));
        assert_eq!(pick_model("unknown", &models).as_deref(), Some("qwen2.5:3b"));
        assert_eq!(pick_model("llama3.2", &[]), None);
    }

    #[test]
    fn summary_accent_correction_applies_to_every_field() {
        use crate::model::ActionItem;
        let mut sum = Summary {
            overview: "resume de la reunion de l equipe".into(),
            bullets: vec!["tres important pour la securite".into()],
            action_items: vec![ActionItem {
                text: "verifier les numeros avant demain".into(),
                done: false,
            }],
            decisions: vec!["la reunion est reportee a demain".into()],
            risks: vec!["aucun risque majeur".into()],
            engine: "Built-in engine".into(),
            generated_at: "now".into(),
        };
        correct_summary_accents(&mut sum);
        assert_eq!(sum.overview, "résumé de la réunion de l'équipe");
        assert_eq!(sum.bullets[0], "très important pour la sécurité");
        assert_eq!(sum.action_items[0].text, "vérifier les numéros avant demain");
        assert_eq!(sum.decisions[0], "la réunion est reportée à demain");
        // Neutral text and the engine label are untouched.
        assert_eq!(sum.risks[0], "aucun risque majeur");
        assert_eq!(sum.engine, "Built-in engine");
    }
}

