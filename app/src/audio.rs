//! Audio device discovery through the system audio host (cpal).
//! Device names are enumerated on a worker thread and refreshed periodically.
//! No audio stream is opened here.

use cpal::traits::{DeviceTrait, HostTrait};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REFRESH_EVERY: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub default_input: Option<String>,
    pub default_output: Option<String>,
    /// False until the first enumeration has finished.
    pub ready: bool,
}

enum Cmd {
    Refresh,
    Stop,
}

pub struct AudioMonitor {
    devices: Arc<Mutex<Devices>>,
    tx: Sender<Cmd>,
}

impl AudioMonitor {
    pub fn start() -> Self {
        let devices = Arc::new(Mutex::new(Devices::default()));
        let (tx, rx) = mpsc::channel::<Cmd>();
        let shared = devices.clone();
        let _ = std::thread::Builder::new()
            .name("cv-audio-devices".into())
            .spawn(move || enumerate_thread(shared, rx));
        Self { devices, tx }
    }

    /// Latest device lists discovered from the OS.
    pub fn devices(&self) -> Devices {
        self.devices.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Ask the worker to enumerate devices again now.
    pub fn refresh(&self) {
        let _ = self.tx.send(Cmd::Refresh);
    }
}

impl Drop for AudioMonitor {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
    }
}

/// Devices in one direction. Checking only the default format is much cheaper on
/// WASAPI than `input_devices()` / `output_devices()`, which probe every format.
pub fn list_devices(host: &cpal::Host, input: bool) -> Vec<(String, cpal::Device)> {
    let mut out: Vec<(String, cpal::Device)> = Vec::new();
    for dev in host.devices().into_iter().flatten() {
        let usable = if input {
            dev.default_input_config().is_ok()
        } else {
            dev.default_output_config().is_ok()
        };
        if !usable {
            continue;
        }
        if let Ok(name) = dev.name() {
            if !name.trim().is_empty() && !out.iter().any(|(n, _)| *n == name) {
                out.push((name, dev));
            }
        }
    }
    out
}

fn enumerate() -> Devices {
    let host = cpal::default_host();
    let names = |input| list_devices(&host, input).into_iter().map(|(n, _)| n).collect();
    Devices {
        inputs: names(true),
        outputs: names(false),
        default_input: host.default_input_device().and_then(|d| d.name().ok()),
        default_output: host.default_output_device().and_then(|d| d.name().ok()),
        ready: true,
    }
}

fn enumerate_thread(devices: Arc<Mutex<Devices>>, rx: Receiver<Cmd>) {
    loop {
        let found = enumerate();
        if let Ok(mut g) = devices.lock() {
            *g = found;
        }
        match rx.recv_timeout(REFRESH_EVERY) {
            Ok(Cmd::Refresh) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Rank of a known virtual audio cable, lower is preferred.
fn cable_rank(name: &str) -> Option<u8> {
    let n = name.to_lowercase();
    if n.contains("vb-audio virtual cable") || n.starts_with("cable input") || n.starts_with("cable output") {
        Some(0)
    } else if n.contains("vb-audio cable") || n.contains("vb-audio hi-fi cable") || n.contains("virtual audio cable") {
        Some(1)
    } else if n.contains("voicemeeter") {
        Some(2)
    } else {
        None
    }
}

/// Steam's virtual endpoints are not a usable call path for this product.
pub fn has_steam_streaming(names: &[String]) -> bool {
    names.iter().any(|n| n.to_lowercase().contains("steam streaming"))
}

pub fn is_virtual_cable(name: &str) -> bool {
    cable_rank(name).is_some()
}

/// Output devices that feed a virtual audio cable, best candidates first.
/// Stereo `CABLE Input` ranks ahead of `CABLE In 16ch`; the 16-channel endpoint
/// stays available only when the stereo input is missing.
pub fn virtual_cables(outputs: &[String]) -> Vec<String> {
    let mut found: Vec<(u8, u8, String)> = outputs
        .iter()
        .filter_map(|n| cable_rank(n).map(|r| (r, cable_variant(n), n.clone())))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    found.into_iter().map(|(_, _, n)| n).collect()
}

fn cable_variant(name: &str) -> u8 {
    let n = name.to_lowercase();
    if n.contains("16ch") || n.contains("16 ch") {
        1
    } else {
        0
    }
}

/// The microphone that call apps should select to hear what is sent to `cable`.
pub fn cable_microphone(cable: &str, inputs: &[String]) -> Option<String> {
    let rank = cable_rank(cable)?;
    let adapter = |s: &str| s.rsplit_once('(').map(|(_, a)| a.to_lowercase());
    let want = adapter(cable);
    inputs
        .iter()
        .filter(|n| cable_rank(n) == Some(rank))
        .find(|n| adapter(n) == want)
        .or_else(|| inputs.iter().find(|n| cable_rank(n) == Some(rank)))
        .cloned()
}

/// Keep `current` when it is available, otherwise fall back to the OS default.
pub fn resolve_device(current: &str, available: &[String], default: Option<&str>) -> String {
    if available.iter().any(|d| d == current) {
        return current.to_string();
    }
    default
        .filter(|d| available.iter().any(|a| a == d))
        .map(str::to_string)
        .or_else(|| available.first().cloned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn detects_virtual_cables_in_preference_order() {
        let outs = list(&[
            "Speaker (Realtek(R) Audio)",
            "Haut-parleurs (Steam Streaming Speakers)",
            "Haut-parleurs (Steam Streaming Microphone)",
            "CABLE Input (VB-Audio Virtual Cable)",
        ]);
        assert_eq!(
            virtual_cables(&outs),
            list(&["CABLE Input (VB-Audio Virtual Cable)"])
        );
        assert!(virtual_cables(&list(&["Haut-parleurs (Jabra BIZ 2300)"])).is_empty());
        assert!(virtual_cables(&list(&[
            "Haut-parleurs (Steam Streaming Speakers)",
            "Haut-parleurs (Steam Streaming Microphone)",
        ]))
        .is_empty());
        assert!(has_steam_streaming(&outs));
        assert!(!is_virtual_cable("Haut-parleurs (Steam Streaming Microphone)"));
        let both = list(&[
            "CABLE In 16ch (VB-Audio Virtual Cable)",
            "CABLE Input (VB-Audio Virtual Cable)",
        ]);
        assert_eq!(
            virtual_cables(&both),
            list(&[
                "CABLE Input (VB-Audio Virtual Cable)",
                "CABLE In 16ch (VB-Audio Virtual Cable)",
            ])
        );
        assert_eq!(
            virtual_cables(&list(&["CABLE In 16ch (VB-Audio Virtual Cable)"])),
            list(&["CABLE In 16ch (VB-Audio Virtual Cable)"])
        );
    }

    #[test]
    fn pairs_cable_with_its_microphone() {
        let ins = list(&["Microphone (Jabra)", "CABLE Output (VB-Audio Virtual Cable)"]);
        assert_eq!(
            cable_microphone("CABLE Input (VB-Audio Virtual Cable)", &ins).as_deref(),
            Some("CABLE Output (VB-Audio Virtual Cable)")
        );
        assert_eq!(cable_microphone("Speaker (Realtek)", &ins), None);
    }

    #[test]
    fn resolves_missing_devices_to_the_default() {
        let avail = list(&["A", "B"]);
        assert_eq!(resolve_device("B", &avail, Some("A")), "B");
        assert_eq!(resolve_device("Missing device", &avail, Some("B")), "B");
        assert_eq!(resolve_device("", &avail, Some("Z")), "A");
        assert_eq!(resolve_device("A", &[], None), "");
    }

    /// Manual hardware probe: `cargo test probe_audio_devices -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn probe_audio_devices() {
        let t = std::time::Instant::now();
        let monitor = AudioMonitor::start();
        while !monitor.devices().ready && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("enumerated in {:?}", t.elapsed());
        let d = monitor.devices();
        println!("{d:#?}");
        println!("cables: {:#?}", virtual_cables(&d.outputs));
    }
}
