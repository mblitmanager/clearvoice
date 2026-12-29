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
    pub speaker_nc: bool,
    pub echo_cancel: bool,
    pub voice_cancel: bool,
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
    /// Voice boost applied at the output of the real-time engine, in dB (0..=24).
    #[serde(default = "boost_default")]
    pub voice_boost_db: u8,
    #[serde(default)]
    pub seed_version: u32,
}

fn accent_default() -> bool {
    true
}

fn boost_default() -> u8 {
    12
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "light".into(),
            page: "home".into(),
            device_mic: "Microphone Array (Built-in)".into(),
            device_speaker: "Speakers (Built-in)".into(),
            mic_nc: true,
            speaker_nc: true,
            echo_cancel: true,
            voice_cancel: true,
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
            voice_boost_db: 12,
            seed_version: 1,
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

pub fn sample_meetings(next_id: &mut u64) -> Vec<Meeting> {
    let mut out = Vec::new();

    let m1 = Meeting {
        id: *next_id,
        title: "Point roadmap produit T4".into(),
        date: format!("{}, {}", date_short(0), time_now_label()),
        duration_secs: 1560,
        source: "Micro local + audio système".into(),
        segments: vec![
            Segment { speaker: "Alex Chen".into(), start: 0, text: "Good morning everyone. Thanks for joining the Q4 roadmap sync. We have three topics today: the launch date, the beta feedback, and the marketing plan.".into() },
            Segment { speaker: "Maya Patel".into(), start: 18, text: "The beta feedback is positive overall. Activation improved by twelve percent, but new users are dropping off on the permissions screen.".into() },
            Segment { speaker: "Alex Chen".into(), start: 41, text: "What do we need to fix before launch?".into() },
            Segment { speaker: "Maya Patel".into(), start: 48, text: "We need to simplify the permissions screen and add a skip option. I can finish the redesign by Thursday.".into() },
            Segment { speaker: "Sam Rivera".into(), start: 72, text: "Marketing needs the final feature list by Wednesday so we can prepare the launch announcement and the demo video.".into() },
            Segment { speaker: "Alex Chen".into(), start: 96, text: "Let's keep the launch date on November 28th. Sam, please share the feature list by Wednesday, and Maya will send the permissions fix by Thursday.".into() },
            Segment { speaker: "Jordan Lee".into(), start: 128, text: "Customer support flagged one risk: the help center articles are still outdated. That could create a spike in tickets during launch week.".into() },
            Segment { speaker: "Alex Chen".into(), start: 154, text: "Good catch. Jordan, please update the top ten help articles by next Tuesday. We will submit the app store build on the 20th to leave a buffer.".into() },
            Segment { speaker: "Sam Rivera".into(), start: 186, text: "Agreed. We will also send a short email to beta customers on Friday with what is changing.".into() },
            Segment { speaker: "Maya Patel".into(), start: 208, text: "One open question: do we include the calendar integration in the first release or wait for version 4.1?".into() },
            Segment { speaker: "Alex Chen".into(), start: 220, text: "Let's keep the calendar integration out of the first release. We decided to ship it in version 4.1 so the core experience stays stable.".into() },
            Segment { speaker: "Jordan Lee".into(), start: 244, text: "That works for support. I will add the 4.1 note to the release FAQ.".into() },
        ],
        summary: None,
    };
    *next_id += 1;
    out.push(m1);

    let m2 = Meeting {
        id: *next_id,
        title: "Intégration client — Northwind".into(),
        date: format!("{}, 15:20", date_short(1)),
        duration_secs: 780,
        source: "Transcription collée".into(),
        segments: vec![
            Segment { speaker: "Priya Nair".into(), start: 0, text: "Thanks for making time today. We want to align on the onboarding plan for Northwind's forty-person sales team.".into() },
            Segment { speaker: "Lucas Meyer".into(), start: 13, text: "Our goal is to have everyone live before the new quarter starts on January 5th.".into() },
            Segment { speaker: "Priya Nair".into(), start: 27, text: "We will import the existing contacts first and send welcome emails on Monday.".into() },
            Segment { speaker: "Lucas Meyer".into(), start: 48, text: "Two concerns came up in the pilot: single sign-on setup took two days, and the training video is too long.".into() },
            Segment { speaker: "Priya Nair".into(), start: 72, text: "Let's split the training video into three short modules. I will share the script by Friday.".into() },
            Segment { speaker: "Lucas Meyer".into(), start: 91, text: "Agreed. Northwind will provide the list of admin users by Wednesday, and we will schedule the live training session for December 30th.".into() },
            Segment { speaker: "Priya Nair".into(), start: 118, text: "We decided to offer two live sessions so the West Coast team can join in the morning. I will send the calendar invites today.".into() },
        ],
        summary: None,
    };
    *next_id += 1;
    out.push(m2);

    out
}

fn sample_state() -> Persisted {
    let mut next_id = 100;
    let mut meetings = sample_meetings(&mut next_id);
    let settings = Settings::default();
    for m in meetings.iter_mut() {
        let sum = crate::llm::summarize(m, &settings.summary_length, settings.include_speakers, "Moteur intégré · extractif", "Généré sur cet appareil");
        m.summary = Some(sum);
    }
    Persisted { settings, meetings, next_id }
}

pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CLEARVOICE_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            return PathBuf::from(local).join("ClearVoice");
        }
    }
    PathBuf::from("clearvoice_data")
}

pub fn state_path() -> PathBuf {
    data_dir().join("state.json")
}

pub fn fresh_state() -> Persisted {
    sample_state()
}

pub fn load_state() -> Persisted {
    let path = state_path();
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<Persisted>(&text) {
            Ok(mut p) => {
                if p.settings.seed_version == 0 {
                    p.settings.seed_version = 1;
                }
                p
            }
            Err(_) => sample_state(),
        },
        Err(_) => sample_state(),
    }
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
