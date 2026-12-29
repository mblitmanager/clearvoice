//! ClearVoice Local — a local-first noise cancellation, meeting notes and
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
mod widgets;

use app::{AppOptions, ClearVoiceApp, Page};
use eframe::egui;

const HELP: &str = "ClearVoice Local 1.0.0

USAGE:
    clearvoice-local [OPTIONS]

OPTIONS:
    --screenshot <FILE>     Launch, render ~100 frames, save a PNG of the window to FILE and exit
    --page <PAGE>           Initial page for this launch: home | notes | ai | bench | settings
    --dark                  Start in the dark appearance for this launch
    -h, --help              Print this help

Everything runs on this device. Notes and settings are stored in
%LOCALAPPDATA%\\ClearVoice\\state.json (override the folder with CLEARVOICE_DATA_DIR).";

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
                    "home" | "notes" | "ai" | "bench" | "settings" => {
                        opts.page = Some(Page::from_str(&page));
                    }
                    other => return Err(format!("unknown page '{other}'")),
                }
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
                        "home" | "notes" | "ai" | "bench" | "settings" => {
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

    let shot_mode = opts.shot.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("ClearVoice Local")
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
        "ClearVoice Local",
        native_options,
        Box::new(move |cc| Ok(Box::new(ClearVoiceApp::new(cc, opts)))),
    )
}
