use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Segment {
    pub speaker: String,
    pub start: u32,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ActionItem {
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Summary {
    pub overview: String,
    pub bullets: Vec<String>,
    pub action_items: Vec<ActionItem>,
    pub decisions: Vec<String>,
    pub risks: Vec<String>,
    pub engine: String,
    pub generated_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Meeting {
    pub id: u64,
    pub title: String,
    pub date: String,
    pub duration_secs: u32,
    pub source: String,
    pub segments: Vec<Segment>,
    pub summary: Option<Summary>,
}

impl Meeting {
    pub fn words(&self) -> usize {
        self.segments
            .iter()
            .map(|s| s.text.split_whitespace().count())
            .sum()
    }

    pub fn speakers(&self) -> Vec<String> {
        let mut list: Vec<String> = Vec::new();
        for s in &self.segments {
            if !list.iter().any(|x| x.eq_ignore_ascii_case(&s.speaker)) {
                list.push(s.speaker.clone());
            }
        }
        list
    }

    pub fn action_progress(&self) -> (usize, usize) {
        match &self.summary {
            Some(sum) => {
                let done = sum.action_items.iter().filter(|a| a.done).count();
                (done, sum.action_items.len())
            }
            None => (0, 0),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: String,
    pub page: String,
    pub device_mic: String,
    pub device_speaker: String,
    pub mic_nc: bool,
    pub noise_level: u8,
    pub prefer_ollama: bool,
    pub ollama_url: String,
    pub ollama_model: String,
    pub api_base: String,
    pub api_key: String,
    pub api_model: String,
    pub temperature: f32,
    pub summary_length: String,
    pub auto_summarize: bool,
    pub include_speakers: bool,
    #[serde(default = "accent_default")]
    pub accent_fix: bool,
    /// VAD-driven automatic gain on the processed voice.
    #[serde(default = "accent_default")]
    pub auto_gain: bool,
    /// Virtual cable used as call output. Empty picks the first detected cable;
    /// [`NO_CALL_OUTPUT`] keeps local monitoring only.
    #[serde(default)]
    pub call_output: String,
    /// Also play the processed voice locally while it is sent to calls.
    #[serde(default)]
    pub monitor_local: bool,
    #[serde(default)]
    pub seed_version: u32,
}

fn accent_default() -> bool {
    true
}

pub const NO_CALL_OUTPUT: &str = "none";
const SEED_VERSION: u32 = 3;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "light".into(),
            page: "home".into(),
            device_mic: String::new(),
            device_speaker: String::new(),
            mic_nc: true,
            noise_level: 90,
            prefer_ollama: true,
            ollama_url: "http://127.0.0.1:11434".into(),
            ollama_model: "llama3.2".into(),
            api_base: "http://127.0.0.1:31415/v1".into(),
            api_key: "".into(),
            api_model: "auto".into(),
            temperature: 0.2,
            summary_length: "medium".into(),
            auto_summarize: true,
            include_speakers: true,
            accent_fix: true,
            auto_gain: true,
            call_output: String::new(),
            monitor_local: false,
            seed_version: SEED_VERSION,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Persisted {
    pub settings: Settings,
    pub meetings: Vec<Meeting>,
    pub next_id: u64,
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Days since 1970-01-01 for the current UTC time.
pub fn days_since_epoch() -> i64 {
    (now_secs() / 86_400) as i64
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

const MONTHS: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];
const WEEKDAYS_LONG: [&str; 7] = [
    "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
];

pub fn date_short(days_ago: i64) -> String {
    let days = days_since_epoch() - days_ago;
    let (y, m, d) = civil_from_days(days);
    format!("{} {} {}", d, MONTHS[(m - 1) as usize], y)
}

pub fn date_weekday_long(days_ago: i64) -> String {
    let days = days_since_epoch() - days_ago;
    let (_, m, d) = civil_from_days(days);
    let wd = ((days % 7 + 7 + 4) % 7) as usize; // 1970-01-01 was Thursday (4)
    format!("{} {} {}", WEEKDAYS_LONG[wd], d, MONTHS[(m - 1) as usize])
}

pub fn time_now_label() -> String {
    let secs = now_secs() % 86_400;
    format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60)
}

pub fn fmt_duration_long(secs: u32) -> String {
    let m = secs / 60;
    if m >= 60 {
        format!("{} h {} min", m / 60, m % 60)
    } else {
        format!("{} min", m.max(1))
    }
}

pub fn fmt_clock(secs: u32) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Drop the built-in demo meetings that older versions saved. User imports stay.
fn strip_demo_meetings(p: &mut Persisted) {
    p.settings.seed_version = SEED_VERSION;
    p.meetings.retain(|m| !is_demo_meeting(m));
    if p.next_id == 0 {
        p.next_id = 1;
    }
}

fn is_demo_meeting(m: &Meeting) -> bool {
    if m.source.starts_with("Exemple") {
        return true;
    }
    let title = m.title.as_str();
    if matches!(
        title,
        "Q4 Product Roadmap Sync"
            | "Client Onboarding — Northwind"
            | "Client Onboarding - Northwind"
            | "Point roadmap produit T4"
            | "Intégration client — Northwind"
            | "Intégration client - Northwind"
    ) {
        return true;
    }
    let Some(first) = m.segments.first() else { return false };
    const LEGACY: &[&str] = &[
        "Good morning everyone. Thanks for joining the Q4 roadmap sync.",
        "Thanks for making time today. We want to align on the onboarding plan",
        "Bonjour à tous. Merci de participer au point roadmap du quatrième trimestre.",
        "Merci d'avoir pris le temps aujourd'hui. Nous voulons nous accorder sur le plan d'intégration",
    ];
    LEGACY.iter().any(|l| first.text.starts_with(l))
}

fn empty_state() -> Persisted {
    Persisted {
        settings: Settings::default(),
        meetings: Vec::new(),
        next_id: 1,
    }
}

fn local_app_data() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn data_dir_override() -> Option<PathBuf> {
    std::env::var("CLEARVOICE_DATA_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = data_dir_override() {
        return dir;
    }
    if let Some(local) = local_app_data() {
        return local.join("AlloPro Écoute");
    }
    PathBuf::from("allopro_ecoute_data")
}

fn legacy_state_path() -> Option<PathBuf> {
    if data_dir_override().is_some() {
        return None;
    }
    local_app_data().map(|local| local.join("ClearVoice").join("state.json"))
}

pub fn state_path() -> PathBuf {
    data_dir().join("state.json")
}

/// Path shown in Settings: environment roots stay readable instead of a long absolute path.
pub fn display_state_path() -> String {
    let path = state_path();
    let raw = path.to_string_lossy();
    if let Some(local) = local_app_data() {
        let prefix = local.to_string_lossy();
        if raw.len() >= prefix.len() && raw[..prefix.len()].eq_ignore_ascii_case(&prefix) {
            return format!("%LOCALAPPDATA%{}", &raw[prefix.len()..]);
        }
    }
    raw.into_owned()
}

pub fn fresh_state() -> Persisted {
    empty_state()
}

fn read_persisted(path: &std::path::Path) -> Option<Persisted> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<Persisted>(&text).ok()
}

pub fn load_state() -> Persisted {
    let path = state_path();
    let mut loaded = read_persisted(&path);
    if loaded.is_none() && !path.exists() {
        if let Some(legacy) = legacy_state_path() {
            loaded = read_persisted(&legacy);
        }
    }
    let mut p = loaded.unwrap_or_else(empty_state);
    strip_demo_meetings(&mut p);
    p
}

pub fn save_state(p: &Persisted) {
    let path = state_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(p) {
        let _ = fs::write(path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_settings_load_with_auto_gain() {
        let mut v = serde_json::to_value(Settings::default()).unwrap();
        let o = v.as_object_mut().unwrap();
        for k in ["auto_gain", "call_output", "monitor_local"] {
            o.remove(k);
        }
        o.insert("voice_boost_db".into(), 12.into());
        o.insert("echo_cancel".into(), true.into());
        let s: Settings = serde_json::from_value(v).unwrap();
        assert!(s.auto_gain);
        assert!(s.call_output.is_empty());
        assert!(!s.monitor_local);
    }

    fn meeting(id: u64, title: &str, source: &str, first: &str) -> Meeting {
        Meeting {
            id,
            title: title.into(),
            date: "test".into(),
            duration_secs: 10,
            source: source.into(),
            segments: vec![Segment {
                speaker: "Locuteur".into(),
                start: 0,
                text: first.into(),
            }],
            summary: None,
        }
    }

    #[test]
    fn missing_file_starts_empty() {
        let p = empty_state();
        assert!(p.meetings.is_empty());
        assert_eq!(p.next_id, 1);
        assert_eq!(p.settings.seed_version, SEED_VERSION);
    }

    #[test]
    fn saved_demo_meetings_are_removed() {
        let mut p = empty_state();
        p.settings.seed_version = 1;
        p.meetings = vec![
            meeting(
                100,
                "Q4 Product Roadmap Sync",
                "Local mic + system audio",
                "Good morning everyone. Thanks for joining the Q4 roadmap sync.",
            ),
            meeting(
                101,
                "Client Onboarding — Northwind",
                "Pasted transcript",
                "Thanks for making time today. We want to align on the onboarding plan",
            ),
            meeting(102, "Appel importé", "Transcription importée", "Le client a confirmé le rappel."),
        ];
        strip_demo_meetings(&mut p);
        assert_eq!(p.meetings.len(), 1);
        assert_eq!(p.meetings[0].title, "Appel importé");
        assert_eq!(p.settings.seed_version, SEED_VERSION);
    }

    #[test]
    fn default_data_folder_is_allopro() {
        if data_dir_override().is_some() {
            return;
        }
        let dir = data_dir();
        assert!(
            dir.ends_with("AlloPro Écoute") || dir.ends_with("allopro_ecoute_data"),
            "{}",
            dir.display()
        );
        assert!(!dir.ends_with("ClearVoice"));
    }
}
