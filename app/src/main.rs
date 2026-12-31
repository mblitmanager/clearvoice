//! AlloPro Écoute — a local-first noise cancellation, meeting notes and
//! on-device AI assistant desktop app built with Rust + eframe/egui.

mod accents;
mod app;
mod assistant;
mod audio;
mod bench_page;
mod home;
mod llm;
mod llm_client;
mod noise;
mod model;
mod notes;
mod ollama;
mod settings_page;
mod theme;
mod tts;
mod voice_fr;
mod voice_fr_page;
mod widgets;

use app::{AppOptions, ClearVoiceApp, Page};
use eframe::egui;

const HELP: &str = "AlloPro Écoute 1.0.0

USAGE:
    clearvoice-local [OPTIONS]

OPTIONS:
    --screenshot <FILE>     Launch, render ~100 frames, save a PNG of the window to FILE and exit
    --page <PAGE>           Initial page for this launch: home | notes | ai | bench | voice | settings
    --voice-fr-verify <WAV> Transcribe one finished phrase and write the Hortense reading
    --voice-fr-out <WAV>    Output WAV for --voice-fr-verify
    --tts-say <ENGINE>      Studio voice render then exit: hortense | piper | kitten-nano |
                            kitten-mini | voxcpm2
    --tts-text <TEXT>       Text to read with --tts-say
    --tts-out <WAV>         Output WAV for --tts-say (default: local data folder)
    --tts-voice <NAME>      Voice name for --tts-say (Piper: Siwis, Kitten: Juliette…)
    --tts-control <TEXT>    Voice description for VoxCPM2
    --dark                  Start in the dark appearance for this launch
    -h, --help              Print this help

Everything runs on this device. Notes and settings are stored in
%LOCALAPPDATA%\\AlloPro Écoute\\state.json (override the folder with CLEARVOICE_DATA_DIR).
The previous ClearVoice file is read once if the new file is absent.";

fn parse_args() -> Result<AppOptions, String> {
    let mut opts = AppOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            "--screenshot" => {
                let path = args
                    .next()
                    .ok_or_else(|| "--screenshot requires a file path".to_string())?;
                opts.shot = Some(std::path::PathBuf::from(path));
            }
            "--page" => {
                let page = args
                    .next()
                    .ok_or_else(|| "--page requires home, notes, ai or settings".to_string())?;
                match page.as_str() {
                    "home" | "notes" | "ai" | "bench" | "voice" | "settings" => {
                        opts.page = Some(Page::from_str(&page));
                    }
                    other => return Err(format!("unknown page '{other}'")),
                }
            }
            "--voice-fr-verify" => {
                let path = args
                    .next()
                    .ok_or_else(|| "--voice-fr-verify requires a WAV path".to_string())?;
                opts.voice_verify = Some(std::path::PathBuf::from(path));
            }
            "--voice-fr-out" => {
                let path = args
                    .next()
                    .ok_or_else(|| "--voice-fr-out requires a WAV path".to_string())?;
                opts.voice_out = Some(std::path::PathBuf::from(path));
            }
            "--tts-say" => {
                let engine = args
                    .next()
                    .ok_or_else(|| "--tts-say requires hortense, piper, kitten-nano, kitten-mini or voxcpm2".to_string())?;
                opts.tts_engine = Some(engine);
            }
            "--tts-text" => {
                let text = args
                    .next()
                    .ok_or_else(|| "--tts-text requires a phrase".to_string())?;
                opts.tts_text = Some(text);
            }
            "--tts-out" => {
                let path = args
                    .next()
                    .ok_or_else(|| "--tts-out requires a WAV path".to_string())?;
                opts.tts_out = Some(std::path::PathBuf::from(path));
            }
            "--tts-voice" => {
                let voice = args
                    .next()
                    .ok_or_else(|| "--tts-voice requires a voice name".to_string())?;
                opts.tts_voice = Some(voice);
            }
            "--tts-control" => {
                let control = args
                    .next()
                    .ok_or_else(|| "--tts-control requires a voice description".to_string())?;
                opts.tts_control = Some(control);
            }
            "--dark" => opts.theme_override = Some("dark".into()),
            other => {
                if let Some(path) = other.strip_prefix("--screenshot=") {
                    if path.is_empty() {
                        return Err("--screenshot requires a file path".into());
                    }
                    opts.shot = Some(std::path::PathBuf::from(path));
                } else if let Some(page) = other.strip_prefix("--page=") {
                    match page {
                        "home" | "notes" | "ai" | "bench" | "voice" | "settings" => {
                            opts.page = Some(Page::from_str(page));
                        }
                        _ => return Err(format!("unknown page '{page}'")),
                    }
                } else {
                    return Err(format!("unknown argument '{other}' (try --help)"));
                }
            }
        }
    }
    Ok(opts)
}

fn main() -> eframe::Result<()> {
    let opts = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("clearvoice-local: {e}");
            std::process::exit(2);
        }
    };

    if let Some(input) = opts.voice_verify.clone() {
        let Some(output) = opts.voice_out.clone() else {
            eprintln!("clearvoice-local: --voice-fr-verify requires --voice-fr-out");
            std::process::exit(2);
        };
        match voice_fr::verify_wav(&input, &output) {
            Ok(report) => {
                println!("text {}", report.text);
                println!("hangover_ms {}", report.hangover_ms);
                println!("process_ms {}", report.process_ms);
                println!("leading_ms {}", report.leading_ms);
                println!("delay_ms {}", report.delay_ms);
                println!("whisper_ms {}", report.whisper_ms);
                println!("tts_ms {}", report.tts_ms);
                println!("first_audio_ms {}", report.first_audio_ms);
                println!("output_secs {:.3}", report.output_secs);
                return Ok(());
            }
            Err(error) => {
                eprintln!("clearvoice-local: {error}");
                std::process::exit(1);
            }
        }
    }

    if let Some(engine_key) = opts.tts_engine.clone() {
        let text = opts.tts_text.clone().unwrap_or_default();
        if text.trim().is_empty() {
            eprintln!("clearvoice-local: --tts-say requires --tts-text");
            std::process::exit(2);
        }
        let engine = match engine_key.trim().to_lowercase().as_str() {
            "hortense" | "piper" | "kitten-nano" | "kitten-mini" | "voxcpm2" => {
                tts::TtsEngine::from_key(&engine_key)
            }
            other => {
                eprintln!("clearvoice-local: unknown --tts-say engine '{other}'");
                std::process::exit(2);
            }
        };
        let out = opts
            .tts_out
            .clone()
            .unwrap_or_else(|| tts::render_path(&format!("cli-{}", engine.key())));
        let mut request = tts::TtsRequest::new(engine, text, out);
        if let Some(voice) = opts.tts_voice.clone() {
            if !voice.trim().is_empty() {
                request.voice = voice;
            }
        }
        if let Some(control) = opts.tts_control.clone() {
            request.control = control;
        }
        match tts::synthesize_once(request) {
            Ok(result) => {
                println!("engine {}", result.engine.key());
                println!("engine_label {}", result.engine.label());
                println!("out {}", result.out.display());
                println!("sample_rate {}", result.sample_rate);
                println!("seconds {:.2}", result.seconds);
                println!("synth_ms {}", result.synth_ms);
                println!("voice {}", result.voice);
                return Ok(());
            }
            Err(error) => {
                eprintln!("clearvoice-local: {error}");
                std::process::exit(1);
            }
        }
    }

    let shot_mode = opts.shot.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AlloPro · Écoute")
        .with_inner_size([1200.0, 840.0])
        .with_min_inner_size([1020.0, 700.0])
        .with_resizable(true)
        .with_app_id("clearvoice-local");

    if shot_mode {

        // Never steal focus while capturing; keep rendering while unfocused and
        // sit behind other windows so the capture pipeline works unattended.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }

    let native_options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "AlloPro · Écoute",
        native_options,
        Box::new(move |cc| Ok(Box::new(ClearVoiceApp::new(cc, opts)))),
    )
}
