//! Moteurs de synthèse vocale locale (Studio voix et lecture en direct).
//!
//! Chaque moteur tourne dans son propre environnement Python sous `app/tools` et parle
//! un même protocole JSON par ligne : une ligne `ready` au démarrage, puis une réponse
//! par requête `say`. Un fil dédié par moteur garde le worker chargé entre deux phrases
//! (Hortense, Piper, KittenTTS 2) ; VoxCPM2 peut être libéré à tout moment.

use crate::model;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TtsEngine {
    Hortense,
    Piper,
    KittenNano,
    KittenMini,
    VoxCpm2,
}

impl TtsEngine {
    /// Tous les moteurs, dans l'ordre d'affichage du Studio.
    pub const ALL: [TtsEngine; 5] = [
        TtsEngine::Hortense,
        TtsEngine::Piper,
        TtsEngine::KittenNano,
        TtsEngine::KittenMini,
        TtsEngine::VoxCpm2,
    ];
    /// Moteurs assez rapides pour remplacer la voix en direct.
    #[allow(dead_code)]
    pub const LIVE: [TtsEngine; 4] = [
        TtsEngine::Hortense,
        TtsEngine::Piper,
        TtsEngine::KittenNano,
        TtsEngine::KittenMini,
    ];

    pub fn key(self) -> &'static str {
        match self {
            TtsEngine::Hortense => "hortense",
            TtsEngine::Piper => "piper",
            TtsEngine::KittenNano => "kitten-nano",
            TtsEngine::KittenMini => "kitten-mini",
            TtsEngine::VoxCpm2 => "voxcpm2",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key.trim().to_lowercase().as_str() {
            "piper" => TtsEngine::Piper,
            "kitten-nano" | "kitten_nano" | "nano" => TtsEngine::KittenNano,
            "kitten-mini" | "kitten_mini" | "mini" => TtsEngine::KittenMini,
            "voxcpm2" | "voxcpm" => TtsEngine::VoxCpm2,
            _ => TtsEngine::Hortense,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TtsEngine::Hortense => "Hortense",
            TtsEngine::Piper => "Piper Siwis",
            TtsEngine::KittenNano => "KittenTTS 2 · Nano",
            TtsEngine::KittenMini => "KittenTTS 2 · Mini",
            TtsEngine::VoxCpm2 => "VoxCPM2 · Studio",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            TtsEngine::Hortense => "Hortense",
            TtsEngine::Piper => "Piper Siwis",
            TtsEngine::KittenNano => "Kitten Nano",
            TtsEngine::KittenMini => "Kitten Mini",
            TtsEngine::VoxCpm2 => "VoxCPM2",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            TtsEngine::Hortense => "Voix Windows intégrée. Instantanée, robotique mais très légère.",
            TtsEngine::Piper => "Voix Siwis (fr_FR-medium). Rapide, claire et naturelle.",
            TtsEngine::KittenNano => "17 M de paramètres, 3 voix françaises. Quasi temps réel sur ce PC.",
            TtsEngine::KittenMini => "82 M de paramètres, 8 voix françaises. Plus lente que le temps réel.",
            TtsEngine::VoxCpm2 => "2 milliards de paramètres, 48 kHz. Rendu hors ligne : plusieurs minutes par phrase, ~5 Go de mémoire.",
        }
    }

    #[allow(dead_code)]
    pub fn live_capable(self) -> bool {
        !matches!(self, TtsEngine::VoxCpm2)
    }

    pub fn voices(self) -> &'static [&'static str] {
        match self {
            TtsEngine::Hortense => &["Hortense"],
            TtsEngine::Piper => &["Siwis"],
            TtsEngine::KittenNano => &["Juliette", "Gabriel", "Nicolas"],
            TtsEngine::KittenMini => &[
                "Camille", "Chloe", "Manon", "Louis", "Antoine", "Julien", "Mathis", "Etienne",
            ],
            TtsEngine::VoxCpm2 => &[],
        }
    }

    pub fn default_voice(self) -> &'static str {
        self.voices().first().copied().unwrap_or("")
    }

    fn load_timeout(self) -> Duration {
        match self {
            TtsEngine::Hortense | TtsEngine::Piper => Duration::from_secs(120),
            TtsEngine::KittenNano | TtsEngine::KittenMini => Duration::from_secs(600),
            TtsEngine::VoxCpm2 => Duration::from_secs(600),
        }
    }

    fn say_timeout(self) -> Duration {
        match self {
            TtsEngine::Hortense => Duration::from_secs(120),
            TtsEngine::Piper => Duration::from_secs(240),
            TtsEngine::KittenNano | TtsEngine::KittenMini => Duration::from_secs(300),
            TtsEngine::VoxCpm2 => Duration::from_secs(3600),
        }
    }
}

/// Racine des outils locaux (interpréteurs et scripts des moteurs).
pub fn tools_dir() -> PathBuf {
    if let Ok(explicit) = std::env::var("CLEARVOICE_TOOLS_DIR") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(app_dir) = exe.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
            candidates.push(app_dir.join("tools"));
        }
        if let Some(profile) = exe
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
        {
            candidates.push(profile.join("tools"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("tools"));
        candidates.push(cwd.join("app").join("tools"));
    }
    candidates
        .into_iter()
        .find(|path| path.is_dir())
        .unwrap_or_else(|| PathBuf::from("tools"))
}

/// Interpréteur Python du poste (Whisper et voix SAPI Hortense).
pub fn system_python() -> PathBuf {
    if let Ok(explicit) = std::env::var("ALLOPRO_PYTHON") {
        let path = PathBuf::from(explicit.trim());
        if path.is_file() {
            return path;
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local);
        let mut candidates = vec![base.join("Python").join("bin").join("python.exe")];
        for version in ["314", "313", "312", "311", "310"] {
            candidates.push(
                base.join("Programs")
                    .join("Python")
                    .join(format!("Python{version}"))
                    .join("python.exe"),
            );
        }
        if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
            return found;
        }
    }
    PathBuf::from("python")
}

fn venv_python(tools: &Path, tool: &str) -> PathBuf {
    tools.join(tool).join("venv").join("Scripts").join("python.exe")
}

struct WorkerSpec {
    program: PathBuf,
    args: Vec<String>,
    envs: Vec<(String, String)>,
}

fn worker_spec(engine: TtsEngine) -> Result<WorkerSpec, String> {
    let tools = tools_dir();
    match engine {
        TtsEngine::Hortense => {
            let script = tools.join("tts").join("hortense_worker.py");
            if !script.is_file() {
                return Err(format!("Script Hortense introuvable : {}", script.display()));
            }
            let python = system_python();
            Ok(WorkerSpec {
                program: python,
                args: vec![
                    "-u".into(),
                    "-X".into(),
                    "utf8".into(),
                    script.to_string_lossy().into_owned(),
                ],
                envs: Vec::new(),
            })
        }
        TtsEngine::Piper => {
            let python = venv_python(&tools, "piper");
            let script = tools.join("tts").join("piper_worker.py");
            let model = tools
                .join("piper")
                .join("voices")
                .join("fr_FR-siwis-medium.onnx");
            if !python.is_file() {
                return Err(
                    "Piper n'est pas installé (app/tools/piper/venv absent). Voir le README, section Voix."
                        .into(),
                );
            }
            if !script.is_file() {
                return Err(format!("Script Piper introuvable : {}", script.display()));
            }
            if !model.is_file() {
                return Err(format!("Voix Siwis introuvable : {}", model.display()));
            }
            Ok(WorkerSpec {
                program: python,
                args: vec![
                    "-u".into(),
                    "-X".into(),
                    "utf8".into(),
                    script.to_string_lossy().into_owned(),
                    "--model".into(),
                    model.to_string_lossy().into_owned(),
                ],
                envs: Vec::new(),
            })
        }
        TtsEngine::KittenNano | TtsEngine::KittenMini => {
            let python = venv_python(&tools, "kitten");
            let script = tools.join("kitten").join("kitten_worker.py");
            if !python.is_file() {
                return Err(
                    "KittenTTS 2 n'est pas installé (app/tools/kitten/venv absent). Voir le README, section Voix."
                        .into(),
                );
            }
            if !script.is_file() {
                return Err(format!("Script KittenTTS introuvable : {}", script.display()));
            }
            let model = if engine == TtsEngine::KittenNano { "nano" } else { "mini" };
            let mut envs = vec![(
                "HF_HOME".to_string(),
                tools.join("kitten").join("hf-cache").to_string_lossy().into_owned(),
            )];
            envs.push(("HF_HUB_DISABLE_SYMLINKS_WARNING".into(), "1".into()));
            Ok(WorkerSpec {
                program: python,
                args: vec![
                    "-u".into(),
                    "-X".into(),
                    "utf8".into(),
                    script.to_string_lossy().into_owned(),
                    "--model".into(),
                    model.into(),
                ],
                envs,
            })
        }
        TtsEngine::VoxCpm2 => {
            let python = venv_python(&tools, "voxcpm");
            let script = tools.join("voxcpm").join("voxcpm_runner.py");
            let model = tools.join("voxcpm").join("models").join("VoxCPM2");
            if !python.is_file() {
                return Err(
                    "VoxCPM2 n'est pas installé (app/tools/voxcpm/venv absent). Voir le README, section Voix."
                        .into(),
                );
            }
            if !script.is_file() {
                return Err(format!("Script VoxCPM2 introuvable : {}", script.display()));
            }
            if !model.join("model.safetensors").is_file() {
                return Err(format!(
                    "Poids VoxCPM2 introuvables dans {} (voir le README, section Voix).",
                    model.display()
                ));
            }
            Ok(WorkerSpec {
                program: python,
                args: vec![
                    "-u".into(),
                    "-X".into(),
                    "utf8".into(),
                    script.to_string_lossy().into_owned(),
                    "--serve".into(),
                    "--threads".into(),
                    "6".into(),
                    "--model-dir".into(),
                    model.to_string_lossy().into_owned(),
                ],
                envs: vec![(
                    "HF_HOME".to_string(),
                    tools.join("voxcpm").join("hf-cache").to_string_lossy().into_owned(),
                )],
            })
        }
    }
}

/// Vérifie que les fichiers du moteur sont présents, sans lancer de processus.
pub fn engine_status(engine: TtsEngine) -> Result<(), String> {
    worker_spec(engine).map(|_| ())
}

#[derive(Clone, Debug)]
pub struct TtsRequest {
    pub engine: TtsEngine,
    pub text: String,
    pub voice: String,
    pub control: String,
    pub reference: String,
    pub out: PathBuf,
    pub speed: f32,
}

impl TtsRequest {
    pub fn new(engine: TtsEngine, text: impl Into<String>, out: PathBuf) -> Self {
        Self {
            engine,
            text: text.into(),
            voice: engine.default_voice().to_string(),
            control: String::new(),
            reference: String::new(),
            out,
            speed: 1.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TtsResult {
    pub engine: TtsEngine,
    pub out: PathBuf,
    pub sample_rate: u32,
    pub seconds: f32,
    pub synth_ms: u32,
    pub voice: String,
}

enum WorkerCmd {
    Say(TtsRequest, Sender<Result<TtsResult, String>>),
    Quit,
}

struct EngineSlot {
    tx: Sender<WorkerCmd>,
    pid: Arc<AtomicU32>,
}

/// Gestionnaire des workers de synthèse, un fil par moteur.
#[derive(Default)]
pub struct TtsService {
    slots: HashMap<TtsEngine, EngineSlot>,
}

impl TtsService {
    pub fn new() -> Self {
        Self::default()
    }

    fn spawn_engine(&mut self, engine: TtsEngine) {
        let (tx, rx) = mpsc::channel::<WorkerCmd>();
        let pid = Arc::new(AtomicU32::new(0));
        let thread_pid = pid.clone();
        let spawned = thread::Builder::new()
            .name(format!("cv-tts-{}", engine.key()))
            .spawn(move || engine_thread(engine, rx, thread_pid));
        if spawned.is_ok() {
            self.slots.insert(engine, EngineSlot { tx, pid });
        }
    }

    /// Envoie une synthèse au moteur ; la réponse arrive sur le canal retourné.
    pub fn submit(&mut self, request: TtsRequest) -> Receiver<Result<TtsResult, String>> {
        let engine = request.engine;
        let (reply_tx, reply_rx) = mpsc::channel();
        if !self.slots.contains_key(&engine) {
            self.spawn_engine(engine);
        }
        let mut msg = Some(WorkerCmd::Say(request, reply_tx));
        if let Some(slot) = self.slots.get(&engine) {
            match slot.tx.send(msg.take().unwrap()) {
                Ok(()) => return reply_rx,
                Err(mpsc::SendError(returned)) => msg = Some(returned),
            }
        }
        // Le fil du moteur s'était arrêté : on le relance une fois.
        self.slots.remove(&engine);
        self.spawn_engine(engine);
        match (self.slots.get(&engine), msg) {
            (Some(slot), Some(message)) => {
                if let Err(mpsc::SendError(WorkerCmd::Say(_, tx))) = slot.tx.send(message) {
                    let _ = tx.send(Err("Le moteur de voix n'a pas pu démarrer.".into()));
                }
            }
            (None, Some(WorkerCmd::Say(_, tx))) => {
                let _ = tx.send(Err("Le moteur de voix n'a pas pu démarrer.".into()));
            }
            _ => {}
        }
        reply_rx
    }

    /// Arrête le worker d'un moteur et libère sa mémoire (utile pour VoxCPM2).
    pub fn shutdown_engine(&mut self, engine: TtsEngine) {
        if let Some(slot) = self.slots.remove(&engine) {
            let _ = slot.tx.send(WorkerCmd::Quit);
            let pid = slot.pid.load(Ordering::Relaxed);
            if pid != 0 {
                kill_pid(pid);
            }
        }
    }

    pub fn is_running(&self, engine: TtsEngine) -> bool {
        self.slots.contains_key(&engine)
    }

    pub fn shutdown_all(&mut self) {
        let engines: Vec<TtsEngine> = self.slots.keys().copied().collect();
        for engine in engines {
            self.shutdown_engine(engine);
        }
    }
}

impl Drop for TtsService {
    fn drop(&mut self) {
        self.shutdown_all();
    }
}

fn kill_pid(pid: u32) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
}

fn engine_thread(engine: TtsEngine, rx: Receiver<WorkerCmd>, pid: Arc<AtomicU32>) {
    let mut worker: Option<ChildWorker> = None;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            WorkerCmd::Quit => break,
            WorkerCmd::Say(request, reply) => {
                if worker.is_none() {
                    match ChildWorker::start(engine, pid.clone()) {
                        Ok(started) => worker = Some(started),
                        Err(error) => {
                            let _ = reply.send(Err(error));
                            continue;
                        }
                    }
                }
                let outcome = match worker.as_mut() {
                    Some(child) => child.say(&request),
                    None => Err("Moteur de voix indisponible.".to_string()),
                };
                match outcome {
                    Ok(result) => {
                        let _ = reply.send(Ok(result));
                    }
                    Err(error) => {
                        let _ = reply.send(Err(error));
                        if let Some(mut child) = worker.take() {
                            child.kill();
                        }
                    }
                }
            }
        }
    }
    if let Some(mut child) = worker.take() {
        child.quit();
    }
    pid.store(0, Ordering::Relaxed);
}

struct ChildWorker {
    engine: TtsEngine,
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    pid: Arc<AtomicU32>,
    log_path: PathBuf,
}

impl ChildWorker {
    fn start(engine: TtsEngine, pid: Arc<AtomicU32>) -> Result<Self, String> {
        let spec = worker_spec(engine)?;
        let log_dir = model::data_dir().join("logs");
        let _ = fs::create_dir_all(&log_dir);
        let log_path = log_dir.join(format!("voix-{}.log", engine.key()));
        let log = File::create(&log_path)
            .map_err(|e| format!("Journal du moteur de voix indisponible : {e}"))?;
        let mut command = Command::new(&spec.program);
        command
            .args(&spec.args)
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log));
        for (key, value) in &spec.envs {
            command.env(key, value);
        }
        let mut child = command.spawn().map_err(|e| {
            format!(
                "Impossible de lancer {} ({}) : {e}",
                engine.label(),
                spec.program.display()
            )
        })?;
        pid.store(child.id(), Ordering::Relaxed);
        let stdin = child.stdin.take().ok_or("Worker sans entrée standard")?;
        let stdout = child.stdout.take().ok_or("Worker sans sortie standard")?;
        let (line_tx, line_rx) = mpsc::channel::<String>();
        thread::Builder::new()
            .name(format!("cv-tts-{}-read", engine.key()))
            .spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines() {
                    match line {
                        Ok(text) => {
                            if line_tx.send(text).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("Lecture du moteur de voix : {e}"))?;
        let mut worker = Self {
            engine,
            child,
            stdin,
            lines: line_rx,
            pid,
            log_path,
        };
        let ready = worker.wait_json(engine.load_timeout(), false)?;
        if ready.get("ready").and_then(|v| v.as_bool()) == Some(true)
            && ready.get("ok").and_then(|v| v.as_bool()) == Some(true)
        {
            Ok(worker)
        } else {
            Err(worker.describe_failure(&ready))
        }
    }

    fn describe_failure(&self, value: &Value) -> String {
        if let Some(error) = value.get("error").and_then(|v| v.as_str()) {
            return format!("{} : {error}", self.engine.label());
        }
        let tail = log_tail(&self.log_path);
        if tail.is_empty() {
            format!("{} n'a pas pu démarrer.", self.engine.label())
        } else {
            format!("{} n'a pas pu démarrer : {tail}", self.engine.label())
        }
    }

    /// Lit la prochaine ligne JSON utile ; les lignes non JSON sont ignorées.
    fn wait_json(&mut self, timeout: Duration, fail_on_error: bool) -> Result<Value, String> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err(format!(
                    "{} n'a pas répondu à temps ({}).",
                    self.engine.label(),
                    self.engine.key()
                ));
            }
            match self.lines.recv_timeout(remaining) {
                Ok(line) => {
                    let trimmed = line.trim();
                    if !trimmed.starts_with('{') {
                        continue;
                    }
                    match serde_json::from_str::<Value>(trimmed) {
                        Ok(value) => {
                            if fail_on_error
                                && value.get("ok").and_then(|v| v.as_bool()) == Some(false)
                            {
                                return Err(self.describe_failure(&value));
                            }
                            return Ok(value);
                        }
                        Err(_) => continue,
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(format!(
                        "{} n'a pas répondu à temps.",
                        self.engine.label()
                    ));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let tail = log_tail(&self.log_path);
                    return Err(if tail.is_empty() {
                        format!("{} s'est arrêté de façon inattendue.", self.engine.label())
                    } else {
                        format!("{} s'est arrêté : {tail}", self.engine.label())
                    });
                }
            }
        }
    }

    fn say(&mut self, request: &TtsRequest) -> Result<TtsResult, String> {
        if let Some(parent) = request.out.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let payload = json!({
            "cmd": "say",
            "text": request.text,
            "out": request.out.to_string_lossy(),
            "voice": request.voice,
            "control": request.control,
            "reference": request.reference,
            "speed": request.speed,
        });
        let mut line = payload.to_string();
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("Envoi à {} : {e}", self.engine.label()))?;
        let value = self.wait_json(self.engine.say_timeout(), true)?;
        if value.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return Err(self.describe_failure(&value));
        }
        let out = value
            .get("out")
            .and_then(|v| v.as_str())
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .unwrap_or_else(|| request.out.clone());
        if !out.is_file() {
            return Err(format!("{} n'a produit aucun fichier audio.", self.engine.label()));
        }
        Ok(TtsResult {
            engine: self.engine,
            out,
            sample_rate: value
                .get("sample_rate")
                .and_then(|v| v.as_u64())
                .unwrap_or(22_050) as u32,
            seconds: value
                .get("seconds")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as f32,
            synth_ms: value
                .get("synth_ms")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
            voice: value
                .get("voice")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        })
    }

    fn quit(&mut self) {
        let _ = self.stdin.write_all(b"{\"cmd\":\"quit\"}\n");
        let _ = self.stdin.flush();
        // Laisse au worker le temps de fermer proprement, puis force.
        for _ in 0..20 {
            match self.child.try_wait() {
                Ok(Some(_)) => {
                    self.pid.store(0, Ordering::Relaxed);
                    return;
                }
                _ => thread::sleep(Duration::from_millis(25)),
            }
        }
        self.kill();
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.pid.store(0, Ordering::Relaxed);
    }
}

impl Drop for ChildWorker {
    fn drop(&mut self) {
        self.kill();
    }
}

fn log_tail(path: &Path) -> String {
    let Ok(bytes) = fs::read(path) else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("Warning"))
        .collect();
    let tail = lines
        .iter()
        .rev()
        .take(4)
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join(" · ");
    if tail.chars().count() > 320 {
        let cut: String = tail.chars().rev().take(320).collect();
        cut.chars().rev().collect()
    } else {
        tail
    }
}

/// Synthèse ponctuelle (outils en ligne de commande) : démarre le moteur, parle, referme.
pub fn synthesize_once(request: TtsRequest) -> Result<TtsResult, String> {
    let mut service = TtsService::new();
    let rx = service.submit(request);
    let result = rx
        .recv_timeout(Duration::from_secs(3700))
        .map_err(|_| "Le moteur de voix n'a pas répondu.".to_string())?;
    service.shutdown_all();
    result
}

/// Chemin d'un rendu dans le dossier de données local.
pub fn render_path(prefix: &str) -> PathBuf {
    let stamp = model::now_secs();
    let dir = model::data_dir().join("voix");
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_millis())
        .unwrap_or(0);
    dir.join(format!("{prefix}-{stamp}-{millis:03}.wav"))
}

/// Lit un WAV PCM (8/16/24/32 bits) ou flottant (32/64 bits) et le mixe en mono.
pub fn read_wav(path: &Path) -> Result<(Vec<f32>, u32), String> {
    let bytes = fs::read(path)
        .map_err(|e| format!("Lecture de {} impossible : {e}", path.display()))?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(format!("{} n'est pas un fichier WAV valide.", path.display()));
    }
    let mut info: Option<(u16, usize, u32, usize)> = None;
    let mut data: Option<&[u8]> = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let start = pos + 8;
        let end = start.saturating_add(size).min(bytes.len());
        let body = &bytes[start..end];
        if id == b"fmt " && body.len() >= 16 {
            let format = u16::from_le_bytes([body[0], body[1]]);
            let channels = u16::from_le_bytes([body[2], body[3]]) as usize;
            let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            let bits = u16::from_le_bytes([body[14], body[15]]) as usize;
            info = Some((format, channels, rate, bits));
        } else if id == b"data" && data.is_none() {
            data = Some(body);
        }
        pos = start.saturating_add(size).saturating_add(size & 1);
    }
    let (format, channels, rate, bits) =
        info.ok_or_else(|| format!("{} : en-tête WAV incomplet.", path.display()))?;
    let data = data.ok_or_else(|| format!("{} : aucune donnée audio.", path.display()))?;
    if channels == 0 || rate == 0 {
        return Err(format!("{} : format WAV invalide.", path.display()));
    }
    let width = bits / 8;
    if width == 0 {
        return Err(format!(
            "{} : résolution WAV invalide ({bits} bits).",
            path.display()
        ));
    }
    let is_float = format == 3;
    let is_pcm = format == 1 || format == 0xFFFE;
    let decode: fn(&[u8]) -> Option<f32> = match (is_float, is_pcm, bits) {
        (false, true, 8) => |b| Some((b[0] as f32 - 128.0) / 128.0),
        (false, true, 16) => |b| Some(i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0),
        (false, true, 24) => |b| {
            let value = i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8;
            Some(value as f32 / 8_388_608.0)
        },
        (false, true, 32) => |b| {
            Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0)
        },
        (true, _, 32) => |b| Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        (true, _, 64) => |b| {
            Some(
                f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32,
            )
        },
        _ => {
            return Err(format!(
                "{} : format WAV non pris en charge ({bits} bits).",
                path.display()
            ))
        }
    };
    let frame_bytes = width * channels;
    let frames = data.len() / frame_bytes;
    let mut samples = Vec::with_capacity(frames);
    for frame in 0..frames {
        let base = frame * frame_bytes;
        let mut sum = 0.0f32;
        for channel in 0..channels {
            let offset = base + channel * width;
            if let Some(sample) = decode(&data[offset..offset + width]) {
                sum += sample;
            }
        }
        samples.push(sum / channels as f32);
    }
    Ok((samples, rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_wav_decodes_pcm16_mono() {
        let path = std::env::temp_dir().join(format!("cv-tts-test-{}.wav", std::process::id()));
        let samples: [i16; 4] = [0, 16384, -16384, 0];
        let data_len = (samples.len() * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&16000u32.to_le_bytes());
        bytes.extend_from_slice(&32000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        fs::write(&path, &bytes).unwrap();
        let decoded = read_wav(&path);
        let _ = fs::remove_file(&path);
        let (decoded, rate) = decoded.unwrap();
        assert_eq!(rate, 16000);
        assert_eq!(decoded.len(), 4);
        assert!((decoded[1] - 0.5).abs() < 1e-4);
        assert!((decoded[2] + 0.5).abs() < 1e-4);
    }

    #[test]
    fn engine_keys_round_trip() {
        for engine in TtsEngine::ALL {
            assert_eq!(TtsEngine::from_key(engine.key()), engine);
        }
        assert_eq!(TtsEngine::from_key("inconnu"), TtsEngine::Hortense);
    }

    #[test]
    fn voxcpm_is_studio_only() {
        assert!(!TtsEngine::VoxCpm2.live_capable());
        for engine in TtsEngine::LIVE {
            assert!(engine.live_capable());
            assert!(!engine.default_voice().is_empty());
            assert!(engine.voices().contains(&engine.default_voice()));
        }
    }

    #[test]
    fn render_paths_are_inside_the_voix_folder() {
        let path = render_path("studio");
        assert!(path.to_string_lossy().contains("voix"));
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("wav"));
    }
}
