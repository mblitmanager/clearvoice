//! Separate French voice mode: phrase in, Whisper words, Hortense reading.
//! The RNNoise chain is left untouched. Whisper and SAPI run in a local Python worker.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const WORK_RATE: u32 = 16_000;
const FRAME: usize = 320; // 20 ms at 16 kHz
const SPEECH_RMS: f32 = 0.012;
const SILENCE_FRAMES: usize = 18; // 360 ms
const MIN_SPEECH_FRAMES: usize = 12; // 240 ms
const MAX_SPEECH_FRAMES: usize = 400; // 8 s

const WORKER_PY: &str = r#"
import json, sys, time, wave
import numpy as np
import torch
import whisper
import win32com.client
from whisper.audio import HOP_LENGTH, SAMPLE_RATE, log_mel_spectrogram
from whisper.decoding import DecodingOptions, decode

torch.set_num_threads(1)
model = whisper.load_model("base")
full_pos = model.encoder.positional_embedding
full_ctx = model.dims.n_audio_ctx
voice = win32com.client.Dispatch("SAPI.SpVoice")
chosen = None
for item in voice.GetVoices():
    if "Hortense" in item.GetDescription():
        chosen = item
        break
if chosen is None:
    print(json.dumps({"ok": False, "error": "Voix Hortense introuvable"}), flush=True)
    sys.exit(2)
voice.Voice = chosen

def load_wav(path):
    with wave.open(path, "rb") as handle:
        rate = handle.getframerate()
        channels = handle.getnchannels()
        width = handle.getsampwidth()
        raw = handle.readframes(handle.getnframes())
    if width != 2:
        raise RuntimeError("WAV 16 bits attendu")
    audio = np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32768.0
    if channels > 1:
        audio = audio.reshape(-1, channels).mean(axis=1)
    if rate != 16000:
        duration = len(audio) / float(rate)
        count = max(1, int(round(duration * 16000)))
        source = np.linspace(0.0, 1.0, num=len(audio), endpoint=False)
        target = np.linspace(0.0, 1.0, num=count, endpoint=False)
        audio = np.interp(target, source, audio).astype(np.float32)
    return audio

def transcribe_short(audio):
    # Whisper base normally encodes a padded 30 s window. An 8 s window covers
    # one phrase and keeps the accepted French wording on this clip.
    frames = int(8.0 * SAMPLE_RATE / HOP_LENGTH)
    if frames % 2:
        frames += 1
    ctx = frames // 2
    mel = log_mel_spectrogram(audio, model.dims.n_mels)
    if mel.shape[-1] < frames:
        mel = torch.nn.functional.pad(mel, (0, frames - mel.shape[-1]))
    else:
        mel = mel[:, :frames]
    model.encoder.positional_embedding = full_pos[:ctx]
    model.dims.n_audio_ctx = ctx
    try:
        result = decode(
            model,
            mel,
            DecodingOptions(language="fr", fp16=False, temperature=0.0, without_timestamps=True),
        )
        return (result.text or "").strip()
    finally:
        model.encoder.positional_embedding = full_pos
        model.dims.n_audio_ctx = full_ctx

transcribe_short(np.zeros(16000, dtype=np.float32))
print(json.dumps({"ok": True, "ready": True, "voice": chosen.GetDescription()}), flush=True)
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    request = json.loads(line)
    if request.get("cmd") == "quit":
        break
    try:
        started = time.perf_counter()
        audio = load_wav(request["wav"])
        text = transcribe_short(audio)
        whisper_ms = int((time.perf_counter() - started) * 1000)
        tts_ms = 0
        if text:
            stream = win32com.client.Dispatch("SAPI.SpFileStream")
            tts_started = time.perf_counter()
            stream.Open(request["out"], 3)
            voice.AudioOutputStream = stream
            voice.Speak(text)
            stream.Close()
            voice.AudioOutputStream = None
            tts_ms = int((time.perf_counter() - tts_started) * 1000)
        print(json.dumps({
            "ok": True,
            "text": text,
            "whisper_ms": whisper_ms,
            "tts_ms": tts_ms,
            "first_audio_ms": whisper_ms + tts_ms,
        }), flush=True)
    except Exception as error:
        print(json.dumps({"ok": False, "error": str(error)}), flush=True)
"#;

#[derive(Clone, Debug)]
pub struct SpokenPhrase {
    pub text: String,
    pub wav: PathBuf,
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub whisper_ms: u32,
    pub tts_ms: u32,
    pub first_audio_ms: u32,
}

#[derive(Clone, Debug)]
pub struct VerifyReport {
    pub text: String,
    pub hangover_ms: u32,
    pub process_ms: u32,
    pub delay_ms: u32,
    pub whisper_ms: u32,
    pub tts_ms: u32,
    pub first_audio_ms: u32,
    pub leading_ms: u32,
    pub output_secs: f32,
}

pub struct VoiceSession {
    mic: Arc<Mutex<Vec<f32>>>,
    mic_rate: u32,
    stop: Sender<()>,
    join: Option<thread::JoinHandle<()>>,
    jobs: Sender<WorkerJob>,
    worker_join: Option<thread::JoinHandle<()>>,
    segmenter: PhraseSegmenter,
    pending_16k: Vec<f32>,
    resample_pos: f64,
    resample_prev: f32,
    resample_primed: bool,
    busy: bool,
    result_rx: Option<Receiver<Result<SpokenPhrase, String>>>,
    work_dir: PathBuf,
    phrase_index: u32,
}

enum WorkerJob {
    Speak {
        wav: PathBuf,
        out: PathBuf,
        reply: Sender<Result<SpokenPhrase, String>>,
    },
    Quit,
}

struct Worker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
}

#[derive(Default)]
struct PhraseSegmenter {
    frames: Vec<Vec<f32>>,
    speech_frames: usize,
    silence_run: usize,
    in_speech: bool,
}

impl PhraseSegmenter {
    fn push(&mut self, frame: &[f32]) -> Option<(Vec<f32>, u32)> {
        let rms = rms(frame);
        if !self.in_speech {
            if rms >= SPEECH_RMS {
                self.speech_frames += 1;
                self.frames.push(frame.to_vec());
                if self.speech_frames >= 3 {
                    self.in_speech = true;
                    self.silence_run = 0;
                }
            } else {
                self.frames.clear();
                self.speech_frames = 0;
            }
            return None;
        }

        self.frames.push(frame.to_vec());
        if rms >= SPEECH_RMS {
            self.speech_frames += 1;
            self.silence_run = 0;
        } else {
            self.silence_run += 1;
        }

        let long_enough = self.speech_frames >= MIN_SPEECH_FRAMES;
        let ended = self.silence_run >= SILENCE_FRAMES;
        let too_long = self.frames.len() >= MAX_SPEECH_FRAMES;
        if long_enough && (ended || too_long) {
            let hangover_ms = if ended {
                (SILENCE_FRAMES as u32) * 20
            } else {
                0
            };
            let mut samples = Vec::with_capacity(self.frames.len() * FRAME);
            for frame in self.frames.drain(..) {
                samples.extend(frame);
            }
            self.speech_frames = 0;
            self.silence_run = 0;
            self.in_speech = false;
            return Some((samples, hangover_ms));
        }
        if !long_enough && self.silence_run >= SILENCE_FRAMES {
            self.frames.clear();
            self.speech_frames = 0;
            self.silence_run = 0;
            self.in_speech = false;
        }
        None
    }
}

impl VoiceSession {
    pub fn start(mic_name: &str) -> Result<Self, String> {
        if mic_name.trim().is_empty() {
            return Err("Choisissez un microphone avant de démarrer la voix française.".into());
        }
        let work_dir = work_dir()?;
        let (jobs, job_rx) = mpsc::channel();
        let (ready_worker_tx, ready_worker_rx) = mpsc::sync_channel(1);
        let worker_dir = work_dir.clone();
        let worker_join = thread::Builder::new()
            .name("cv-voice-fr-worker".into())
            .spawn(move || worker_thread(worker_dir, job_rx, ready_worker_tx))
            .map_err(|e| format!("Worker voix française : {e}"))?;
        ready_worker_rx
            .recv_timeout(Duration::from_secs(60))
            .map_err(|_| "Whisper n'a pas démarré à temps".to_string())??;
        let mic = Arc::new(Mutex::new(Vec::new()));
        let (stop, stop_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let shared = mic.clone();
        let name = mic_name.to_string();
        let join = thread::Builder::new()
            .name("cv-voice-fr-mic".into())
            .spawn(move || capture_thread(name, shared, ready_tx, stop_rx))
            .map_err(|e| format!("Micro indisponible : {e}"))?;
        let mic_rate = ready_rx
            .recv_timeout(Duration::from_secs(4))
            .map_err(|_| "Le microphone n'a pas démarré à temps".to_string())??;
        Ok(Self {
            mic,
            mic_rate,
            stop,
            join: Some(join),
            jobs,
            worker_join: Some(worker_join),
            segmenter: PhraseSegmenter::default(),
            pending_16k: Vec::new(),
            resample_pos: 0.0,
            resample_prev: 0.0,
            resample_primed: false,
            busy: false,
            result_rx: None,
            work_dir,
            phrase_index: 0,
        })
    }

    pub fn poll(&mut self) -> Option<Result<SpokenPhrase, String>> {
        if let Some(rx) = self.result_rx.as_ref() {
            match rx.try_recv() {
                Ok(result) => {
                    self.result_rx = None;
                    self.busy = false;
                    return Some(result);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.result_rx = None;
                    self.busy = false;
                    return Some(Err("Le traitement de la voix française s'est arrêté".into()));
                }
            }
        }

        let chunk = self
            .mic
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default();
        if !chunk.is_empty() {
            resample_into(
                &chunk,
                self.mic_rate,
                WORK_RATE,
                &mut self.resample_pos,
                &mut self.resample_prev,
                &mut self.resample_primed,
                &mut self.pending_16k,
            );
        }

        if self.busy {
            return None;
        }
        while self.pending_16k.len() >= FRAME {
            let frame: Vec<f32> = self.pending_16k.drain(..FRAME).collect();
            if let Some((samples, _)) = self.segmenter.push(&frame) {
                self.phrase_index += 1;
                let wav = self.work_dir.join(format!("phrase-{}.wav", self.phrase_index));
                let out = self.work_dir.join(format!("lecture-{}.wav", self.phrase_index));
                if let Err(error) = write_wav_i16(&wav, &samples, WORK_RATE) {
                    return Some(Err(error));
                }
                let (tx, rx) = mpsc::channel();
                if self
                    .jobs
                    .send(WorkerJob::Speak {
                        wav,
                        out,
                        reply: tx,
                    })
                    .is_err()
                {
                    return Some(Err("Le worker de voix française est arrêté".into()));
                }
                self.result_rx = Some(rx);
                self.busy = true;
                return None;
            }
        }
        None
    }

    pub fn stop(mut self) {
        let _ = self.stop.send(());
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        let _ = self.jobs.send(WorkerJob::Quit);
        if let Some(join) = self.worker_join.take() {
            let _ = join.join();
        }
    }
}

fn worker_thread(
    work_dir: PathBuf,
    jobs: Receiver<WorkerJob>,
    ready: mpsc::SyncSender<Result<(), String>>,
) {
    let mut worker = match Worker::start(&work_dir) {
        Ok(worker) => {
            let _ = ready.send(Ok(()));
            worker
        }
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    while let Ok(job) = jobs.recv() {
        match job {
            WorkerJob::Speak { wav, out, reply } => {
                let _ = reply.send(worker.speak(&wav, &out));
            }
            WorkerJob::Quit => break,
        }
    }
    worker.quit();
}

impl Worker {
    fn start(work_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(work_dir).map_err(|e| format!("Dossier de travail : {e}"))?;
        let script = work_dir.join("voix_fr_worker.py");
        fs::write(&script, WORKER_PY).map_err(|e| format!("Worker voix française : {e}"))?;
        let python = python_exe()?;
        let log = fs::File::create(work_dir.join("voix_fr_worker.log"))
            .map_err(|e| format!("Journal worker : {e}"))?;
        let mut child = Command::new(&python)
            .arg("-u")
            .arg(&script)
            .env("OPENBLAS_NUM_THREADS", "1")
            .env("OMP_NUM_THREADS", "1")
            .env("MKL_NUM_THREADS", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log))
            .spawn()
            .map_err(|e| format!("Python introuvable ({python:?}) : {e}"))?;
        let stdin = child.stdin.take().ok_or("Worker sans entrée")?;
        let stdout = child.stdout.take().ok_or("Worker sans sortie")?;
        let mut stdout = BufReader::new(stdout);
        let mut line = String::new();
        stdout
            .read_line(&mut line)
            .map_err(|e| format!("Worker muet : {e}"))?;
        if !line.contains("\"ready\": true") {
            return Err(format!("Worker voix française : {}", line.trim()));
        }
        Ok(Self { child, stdin, stdout })
    }

    fn speak(&mut self, wav: &Path, out: &Path) -> Result<SpokenPhrase, String> {
        let request = format!(
            "{{\"cmd\":\"speak\",\"wav\":{},\"out\":{}}}\n",
            json_string(&wav.to_string_lossy()),
            json_string(&out.to_string_lossy())
        );
        self.stdin
            .write_all(request.as_bytes())
            .map_err(|e| format!("Envoi au worker : {e}"))?;
        self.stdin.flush().ok();
        let mut line = String::new();
        self.stdout
            .read_line(&mut line)
            .map_err(|e| format!("Réponse du worker : {e}"))?;
        let value: serde_json::Value =
            serde_json::from_str(line.trim()).map_err(|e| format!("Réponse illisible : {e}"))?;
        if value.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            let error = value
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("échec du worker");
            return Err(error.to_string());
        }
        let text = value
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if text.is_empty() {
            return Err("Aucune parole française reconnue dans cette phrase.".into());
        }
        let (mut samples, sample_rate) = read_wav_mono(out)?;
        let lead = leading_silence_ms(&samples, sample_rate);
        let skip = ((lead as u64 * sample_rate as u64) / 1000) as usize;
        if skip > 0 && skip < samples.len() {
            samples.drain(..skip);
            write_wav_i16(out, &samples, sample_rate)?;
        }
        Ok(SpokenPhrase {
            text,
            wav: out.to_path_buf(),
            samples,
            sample_rate,
            whisper_ms: value.get("whisper_ms").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
            tts_ms: value.get("tts_ms").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
            first_audio_ms: value
                .get("first_audio_ms")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32,
        })
    }

    fn quit(&mut self) {
        let _ = self.stdin.write_all(b"{\"cmd\":\"quit\"}\n");
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.quit();
    }
}

pub fn verify_wav(input: &Path, output: &Path) -> Result<VerifyReport, String> {
    isolated_dir()?;
    let (samples, rate) = read_wav_mono(input)?;
    let mut samples_16k = Vec::new();
    let mut pos = 0.0;
    let mut prev = 0.0;
    let mut primed = false;
    resample_into(
        &samples,
        rate,
        WORK_RATE,
        &mut pos,
        &mut prev,
        &mut primed,
        &mut samples_16k,
    );
    let mut segmenter = PhraseSegmenter::default();
    let mut phrase = None;
    let mut hangover_ms = 0;
    for frame in samples_16k.chunks(FRAME) {
        if frame.len() < FRAME {
            break;
        }
        if let Some((found, hangover)) = segmenter.push(frame) {
            phrase = Some(found);
            hangover_ms = hangover;
            break;
        }
    }
    let phrase = phrase.ok_or("Aucune phrase terminée n'a été trouvée dans le clip.")?;
    let work = work_dir()?;
    let phrase_wav = work.join("verify-phrase.wav");
    write_wav_i16(&phrase_wav, &phrase, WORK_RATE)?;
    let mut worker = Worker::start(&work)?;
    let started = Instant::now();
    let spoken = worker.speak(&phrase_wav, output)?;
    let process_ms = started.elapsed().as_millis() as u32;
    let leading_ms = leading_silence_ms(&spoken.samples, spoken.sample_rate);
    let output_secs = spoken.samples.len() as f32 / spoken.sample_rate.max(1) as f32;
    Ok(VerifyReport {
        text: spoken.text,
        hangover_ms,
        process_ms,
        delay_ms: hangover_ms + process_ms + leading_ms,
        whisper_ms: spoken.whisper_ms,
        tts_ms: spoken.tts_ms,
        first_audio_ms: spoken.first_audio_ms,
        leading_ms,
        output_secs,
    })
}

fn work_dir() -> Result<PathBuf, String> {
    let dir = isolated_dir()?.join("voix-fr");
    fs::create_dir_all(&dir).map_err(|e| format!("Dossier voix française : {e}"))?;
    Ok(dir)
}

fn isolated_dir() -> Result<PathBuf, String> {
    let dir = crate::model::data_dir();
    let expected = std::env::var("CLEARVOICE_DATA_DIR").unwrap_or_default();
    if expected.trim().is_empty() {
        return Err("CLEARVOICE_DATA_DIR doit désigner le dossier isolé.".into());
    }
    Ok(dir)
}

fn python_exe() -> Result<PathBuf, String> {
    Ok(crate::tts::system_python())
}

fn capture_thread(
    mic_name: String,
    shared: Arc<Mutex<Vec<f32>>>,
    ready: mpsc::SyncSender<Result<u32, String>>,
    stop_rx: Receiver<()>,
) {
    let result = run_capture(&mic_name, shared, &ready, &stop_rx);
    if let Err(error) = result {
        let _ = ready.send(Err(error));
    }
}

fn run_capture(
    mic_name: &str,
    shared: Arc<Mutex<Vec<f32>>>,
    ready: &mpsc::SyncSender<Result<u32, String>>,
    stop_rx: &Receiver<()>,
) -> Result<(), String> {
    let host = cpal::default_host();
    let device = find_input(&host, mic_name)
        .ok_or_else(|| format!("Microphone introuvable : {mic_name}"))?;
    let config = device
        .default_input_config()
        .map_err(|e| format!("Configuration du microphone indisponible : {e}"))?;
    let rate = config.sample_rate().0;
    let channels = (config.channels() as usize).max(1);
    let stream_config: StreamConfig = config.config();
    let stream = match config.sample_format() {
        SampleFormat::F32 => build_input::<f32>(&device, &stream_config, channels, shared.clone()),
        SampleFormat::I16 => build_input::<i16>(&device, &stream_config, channels, shared.clone()),
        SampleFormat::U16 => build_input::<u16>(&device, &stream_config, channels, shared.clone()),
        SampleFormat::I32 => build_input::<i32>(&device, &stream_config, channels, shared),
        other => return Err(format!("Format micro non pris en charge : {other:?}")),
    }
    .map_err(|e| format!("Impossible d'ouvrir le microphone : {e}"))?;
    stream
        .play()
        .map_err(|e| format!("Flux microphone : {e}"))?;
    let _ = ready.send(Ok(rate));
    loop {
        match stop_rx.recv_timeout(Duration::from_millis(80)) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    drop(stream);
    Ok(())
}

fn find_input(host: &cpal::Host, name: &str) -> Option<cpal::Device> {
    let want = name.trim().to_lowercase();
    for device in host.devices().ok()? {
        let Ok(device_name) = device.name() else { continue };
        if device_name.trim().to_lowercase() == want && device.default_input_config().is_ok() {
            return Some(device);
        }
    }
    None
}

fn build_input<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: usize,
    shared: Arc<Mutex<Vec<f32>>>,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::Sample + cpal::SizedSample + Send + 'static,
    f32: cpal::FromSample<T>,
{
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            let mut mono = Vec::with_capacity(data.len() / channels + 1);
            for frame in data.chunks(channels) {
                let mut sum = 0.0f32;
                for sample in frame {
                    sum += sample.to_sample::<f32>();
                }
                mono.push((sum / frame.len() as f32).clamp(-1.0, 1.0));
            }
            if let Ok(mut guard) = shared.lock() {
                guard.extend_from_slice(&mono);
                if guard.len() > 48_000 * 4 {
                    let extra = guard.len() - 48_000 * 2;
                    guard.drain(..extra);
                }
            }
        },
        |_error| {},
        None,
    )
}

fn resample_into(
    input: &[f32],
    in_rate: u32,
    out_rate: u32,
    pos: &mut f64,
    prev: &mut f32,
    primed: &mut bool,
    out: &mut Vec<f32>,
) {
    if input.is_empty() {
        return;
    }
    if in_rate == out_rate {
        out.extend_from_slice(input);
        return;
    }
    let step = in_rate as f64 / out_rate as f64;
    if !*primed {
        *prev = input[0];
        *primed = true;
    }
    let len = input.len();
    while *pos < len as f64 - 1e-9 {
        let idx = pos.floor() as isize;
        let frac = (*pos - idx as f64).clamp(0.0, 1.0) as f32;
        let (a, b) = if idx <= 0 {
            (*prev, input[0])
        } else if (idx as usize) < len {
            (input[idx as usize - 1], input[idx as usize])
        } else {
            (input[len - 1], input[len - 1])
        };
        out.push(a + (b - a) * frac);
        *pos += step;
    }
    *pos = (*pos - len as f64).max(0.0);
    *prev = input[len - 1];
}

fn write_wav_i16(path: &Path, samples: &[f32], rate: u32) -> Result<(), String> {
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    let data_len = (samples.len() * 2) as u32;
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    fs::write(path, bytes).map_err(|e| format!("Écriture WAV : {e}"))
}

fn read_wav_mono(path: &Path) -> Result<(Vec<f32>, u32), String> {
    let bytes = fs::read(path).map_err(|e| format!("Lecture WAV : {e}"))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Fichier WAV invalide".into());
    }
    let mut offset = 12usize;
    let mut rate = 0u32;
    let mut channels = 1u16;
    let mut bits = 0u16;
    let mut data = None;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let start = offset + 8;
        let end = (start + size).min(bytes.len());
        if id == b"fmt " && size >= 16 {
            channels = u16::from_le_bytes(bytes[start + 2..start + 4].try_into().unwrap());
            rate = u32::from_le_bytes(bytes[start + 4..start + 8].try_into().unwrap());
            bits = u16::from_le_bytes(bytes[start + 14..start + 16].try_into().unwrap());
        } else if id == b"data" {
            data = Some(&bytes[start..end]);
        }
        offset = start + size + (size % 2);
    }
    let data = data.ok_or("WAV sans données")?;
    if bits != 16 || rate == 0 {
        return Err(format!("WAV non pris en charge : {bits} bits, {rate} Hz"));
    }
    let channels = channels.max(1) as usize;
    let mut samples = Vec::new();
    for frame in data.chunks_exact(2 * channels) {
        let mut sum = 0.0f32;
        for channel in 0..channels {
            let i = channel * 2;
            let value = i16::from_le_bytes([frame[i], frame[i + 1]]);
            sum += value as f32 / 32768.0;
        }
        samples.push(sum / channels as f32);
    }
    Ok((samples, rate))
}

fn leading_silence_ms(samples: &[f32], rate: u32) -> u32 {
    let threshold = 0.02;
    let index = samples
        .iter()
        .position(|sample| sample.abs() >= threshold)
        .unwrap_or(0);
    ((index as u64 * 1000) / rate.max(1) as u64) as u32
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|sample| sample * sample).sum();
    (sum / samples.len() as f32).sqrt()
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segmenter_closes_a_phrase_after_silence() {
        let mut segmenter = PhraseSegmenter::default();
        let speech = vec![0.08f32; FRAME];
        let silence = vec![0.0f32; FRAME];
        let mut closed = None;
        for _ in 0..20 {
            closed = segmenter.push(&speech).or(closed);
        }
        for _ in 0..SILENCE_FRAMES {
            if let Some(done) = segmenter.push(&silence) {
                closed = Some(done);
            }
        }
        let (samples, hangover) = closed.expect("phrase");
        assert!(samples.len() >= MIN_SPEECH_FRAMES * FRAME);
        assert_eq!(hangover, 360);
    }
}
