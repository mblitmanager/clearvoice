//! Real-time microphone noise reduction.
//!
//! A cpal duplex pipeline: the selected microphone is captured, converted to mono,
//! resampled to 48 kHz, processed frame by frame with RNNoise (`nnnoiseless`, pure
//! Rust), mixed with the dry signal according to the shield intensity and played back
//! through the selected speaker. Everything runs in memory on this machine; the
//! engine only starts when the user explicitly starts it.
//!
//! The pure-DSP core (`DenoiseCore`, `LinearResampler`) is independent of cpal so it
//! can be unit-tested without audio hardware.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use nnnoiseless::DenoiseState;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Sample rate RNNoise expects.
const RN_RATE: u32 = 48_000;
/// RNNoise frame size (10 ms at 48 kHz).
const FRAME: usize = DenoiseState::FRAME_SIZE;
/// Bound the output queue so a stalled speaker never grows memory without limit.
const MAX_FIFO: usize = RN_RATE as usize * 2;

/// Snapshot of the live engine metrics, cheap to read from the UI each frame.
#[derive(Clone, Debug, Default)]
pub struct NoiseStats {
    pub running: bool,
    /// Smoothed input level in 0..=1 (linear RMS).
    pub mic_rms: f32,
    /// Smoothed processed output level in 0..=1 (linear RMS).
    pub out_rms: f32,
    /// Measured share of energy removed by the denoiser, 0..=100.
    pub noise_removed: u8,
    /// Smoothed voice-activity probability from RNNoise, 0..=1.
    pub vad: f32,
}

/// Atomics shared between the audio callbacks and the UI thread.
struct Shared {
    wet_bits: AtomicU32,
    boost_bits: AtomicU32,
    bypass: AtomicBool,
    in_rms_bits: AtomicU32,
    out_rms_bits: AtomicU32,
    removed_bits: AtomicU32,
    vad_bits: AtomicU32,
    alive: AtomicBool,
}

impl Shared {
    fn new(noise_level: u8) -> Self {
        let wet = wet_from_level(noise_level);
        Self {
            wet_bits: AtomicU32::new(wet.to_bits()),
            boost_bits: AtomicU32::new(1.0f32.to_bits()),
            bypass: AtomicBool::new(false),
            in_rms_bits: AtomicU32::new(0),
            out_rms_bits: AtomicU32::new(0),
            removed_bits: AtomicU32::new(0),
            vad_bits: AtomicU32::new(0),
            alive: AtomicBool::new(false),
        }
    }

    fn wet(&self) -> f32 {
        f32::from_bits(self.wet_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    fn set_wet(&self, wet: f32) {
        self.wet_bits.store(wet.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn boost(&self) -> f32 {
        f32::from_bits(self.boost_bits.load(Ordering::Relaxed))
            .clamp(1.0, db_to_linear(BOOST_MAX_DB))
    }

    fn set_boost(&self, boost: f32) {
        let clamped = boost.clamp(1.0, db_to_linear(BOOST_MAX_DB));
        self.boost_bits.store(clamped.to_bits(), Ordering::Relaxed);
    }

    fn snapshot(&self) -> NoiseStats {
        let removed = f32::from_bits(self.removed_bits.load(Ordering::Relaxed)).clamp(0.0, 100.0);
        NoiseStats {
            running: self.alive.load(Ordering::Relaxed),
            mic_rms: f32::from_bits(self.in_rms_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
            out_rms: f32::from_bits(self.out_rms_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
            noise_removed: removed.round() as u8,
            vad: f32::from_bits(self.vad_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
        }
    }
}

/// Map the 40..=100 shield intensity slider to the wet/dry mix (0.4..=1.0).
pub fn wet_from_level(noise_level: u8) -> f32 {
    (noise_level as f32 / 100.0).clamp(0.2, 1.0)
}

/// Maximum boost offered for the voice (dB).
pub const BOOST_MAX_DB: f32 = 40.0;
/// Target RMS (linear, about -20 dBFS) for automatic playback normalization.
pub const PLAYBACK_TARGET_RMS: f32 = 0.10;

/// Convert a gain in decibels to a linear factor.
pub fn db_to_linear(db: f32) -> f32 {
    10f32.powf(db.clamp(0.0, BOOST_MAX_DB) / 20.0)
}

/// Soft limiter: transparent below 0.8, smoothly saturates above so a boosted
/// voice never clips harshly.
pub fn soft_limit(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let ax = x.abs();
    if ax <= KNEE {
        x
    } else {
        let over = (ax - KNEE) / (1.0 - KNEE);
        x.signum() * (KNEE + (1.0 - KNEE) * over.tanh())
    }
}

/// Root-mean-square level of a buffer (0.0 for empty input).
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|s| (*s as f64) * (*s as f64)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

/// Peak absolute sample of a buffer.
pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

/// Automatic playback boost: quiet takes are raised to [`PLAYBACK_TARGET_RMS`]
/// (up to +40 dB) while keeping peaks within twice the full scale so the soft
/// limiter only rounds off transients. Loud takes are left untouched.
pub fn auto_playback_gain(samples: &[f32]) -> f32 {
    let r = rms(samples);
    if r < 1e-6 {
        return 1.0;
    }
    let max_gain = db_to_linear(BOOST_MAX_DB);
    let mut g = if r < PLAYBACK_TARGET_RMS {
        (PLAYBACK_TARGET_RMS / r).min(max_gain)
    } else {
        1.0
    };
    let p = peak(samples);
    if p > 1e-6 {
        g = g.min((2.0 / p).max(1.0));
    }
    g.max(1.0)
}

// ---------------------------------------------------------------------------
// Linear resampler (streaming, stateful across callbacks)
// ---------------------------------------------------------------------------

/// Minimal streaming linear-interpolation resampler. Keeps the last input sample
/// and the fractional read position across calls so arbitrary callback sizes work.
#[derive(Clone, Debug)]
struct LinearResampler {
    /// Input samples consumed per output sample (`in_rate / out_rate`).
    step: f64,
    /// Next output position in the current virtual buffer `[prev] + input`.
    pos: f64,
    prev: f32,
    primed: bool,
}

impl LinearResampler {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        let step = if out_rate == 0 { 1.0 } else { in_rate as f64 / out_rate as f64 };
        Self {
            step: step.max(1e-6),
            pos: 0.0,
            prev: 0.0,
            primed: false,
        }
    }

    fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if input.is_empty() {
            return Vec::new();
        }
        if (self.step - 1.0).abs() < 1e-9 {
            return input.to_vec();
        }
        if !self.primed {
            self.prev = input[0];
            self.primed = true;
        }
        let l = input.len();
        let capacity = ((l as f64) / self.step).ceil() as usize + 2;
        let mut out = Vec::with_capacity(capacity);
        // Virtual buffer: buf[0] = prev, buf[k] = input[k - 1] for k in 1..=l.
        while self.pos < l as f64 - 1e-9 {
            let idx = self.pos.floor() as isize;
            let frac = (self.pos - idx as f64).clamp(0.0, 1.0) as f32;
            let (a, b) = if idx <= 0 {
                (self.prev, input[0])
            } else if (idx as usize) < l {
                let k = idx as usize;
                (input[k - 1], input[k])
            } else {
                // idx == l: exact last sample, no interpolation needed.
                (input[l - 1], input[l - 1])
            };
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        self.pos = (self.pos - l as f64).max(0.0);
        self.prev = input[l - 1];
        out
    }
}

// ---------------------------------------------------------------------------
// Pure DSP core
// ---------------------------------------------------------------------------

struct DenoiseCore {
    state: Box<DenoiseState<'static>>,
    in_resamp: LinearResampler,
    out_resamp: LinearResampler,
    /// 48 kHz mono samples waiting to fill a complete RNNoise frame.
    pending: Vec<f32>,
    /// Mono samples at the output device rate ready to be played.
    fifo: VecDeque<f32>,
    frames_done: u64,
    // Smoothed metrics.
    in_env: f32,
    out_env: f32,
    vad_env: f32,
    removed_env: f32,
}

impl DenoiseCore {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        Self {
            state: DenoiseState::new(),
            in_resamp: LinearResampler::new(in_rate, RN_RATE),
            out_resamp: LinearResampler::new(RN_RATE, out_rate),
            pending: Vec::with_capacity(FRAME * 2),
            fifo: VecDeque::with_capacity(RN_RATE as usize / 4),
            frames_done: 0,
            in_env: 0.0,
            out_env: 0.0,
            vad_env: 0.0,
            removed_env: 0.0,
        }
    }

    /// Feed mono input samples at the input device rate; processed audio is appended
    /// to the internal output queue.
    fn process_input(&mut self, input: &[f32], shared: &Shared) {
        if input.is_empty() {
            return;
        }
        let up = self.in_resamp.process(input);
        self.pending.extend_from_slice(&up);

        let wet = shared.wet();
        let bypass = shared.bypass.load(Ordering::Relaxed);
        // Output voice boost (linear). Applied after the wet/dry mix and before the
        // resampler; energy metrics below stay measured on the unboosted signal.
        let boost = shared.boost();
        let mut idx = 0usize;
        let mut out48: Vec<f32> = Vec::with_capacity(self.pending.len());

        while self.pending.len() - idx >= FRAME {
            let chunk = &self.pending[idx..idx + FRAME];
            let mut xin = [0.0f32; FRAME];
            for i in 0..FRAME {
                xin[i] = (chunk[i] * 32768.0).clamp(-32768.0, 32767.0);
            }
            let mut xout = [0.0f32; FRAME];
            let vad = self.state.process_frame(&mut xout, &xin);
            let first = self.frames_done == 0;

            let mut e_in = 0f64;
            let mut e_out = 0f64;
            for i in 0..FRAME {
                let dry = chunk[i];
                let denoised = (xout[i] / 32768.0).clamp(-1.0, 1.0);
                // The very first RNNoise frame carries fade-in artifacts; pass dry audio.
                let y = if bypass || first {
                    dry
                } else {
                    dry * (1.0 - wet) + denoised * wet
                };
                out48.push(soft_limit(y * boost));
                e_in += (dry as f64) * (dry as f64);
                e_out += (y as f64) * (y as f64);
            }
            self.frames_done += 1;

            let in_ms = (e_in / FRAME as f64).sqrt() as f32;
            let out_ms = (e_out / FRAME as f64).sqrt() as f32;
            self.in_env = self.in_env * 0.82 + in_ms * 0.18;
            self.out_env = self.out_env * 0.82 + out_ms * 0.18;
            self.vad_env = self.vad_env * 0.80 + vad.clamp(0.0, 1.0) * 0.20;
            let inst_removed = if bypass || first {
                0.0
            } else if e_in > 1e-9 {
                ((1.0 - e_out / e_in) as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            self.removed_env = self.removed_env * 0.88 + inst_removed * 0.12;

            shared
                .in_rms_bits
                .store(self.in_env.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
            shared
                .out_rms_bits
                .store(self.out_env.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
            shared
                .vad_bits
                .store(self.vad_env.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
            shared
                .removed_bits
                .store((self.removed_env * 100.0).clamp(0.0, 100.0).to_bits(), Ordering::Relaxed);

            idx += FRAME;
        }
        if idx > 0 {
            self.pending.drain(..idx);
        }
        if !out48.is_empty() {
            let down = self.out_resamp.process(&out48);
            for s in down {
                if self.fifo.len() >= MAX_FIFO {
                    self.fifo.pop_front();
                }
                self.fifo.push_back(s);
            }
        }
    }

    /// Fill an interleaved output buffer (any channel count) with the processed mono
    /// signal; underruns are filled with silence.
    fn pull_output(&mut self, out: &mut [f32], channels: usize) {
        let ch = channels.max(1);
        for frame in out.chunks_mut(ch) {
            let s = self.fifo.pop_front().unwrap_or(0.0);
            for dst in frame.iter_mut() {
                *dst = s;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Sample conversions
// ---------------------------------------------------------------------------

trait ToMono: Copy {
    fn to_mono(self) -> f32;
}

impl ToMono for f32 {
    fn to_mono(self) -> f32 {
        self
    }
}
impl ToMono for i16 {
    fn to_mono(self) -> f32 {
        self as f32 / 32768.0
    }
}
impl ToMono for u16 {
    fn to_mono(self) -> f32 {
        (self as f32 - 32768.0) / 32768.0
    }
}
impl ToMono for i32 {
    fn to_mono(self) -> f32 {
        self as f32 / 2147483648.0
    }
}

trait FromMono: Copy {
    fn from_mono(v: f32) -> Self;
}

impl FromMono for f32 {
    fn from_mono(v: f32) -> Self {
        v.clamp(-1.0, 1.0)
    }
}
impl FromMono for i16 {
    fn from_mono(v: f32) -> Self {
        (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
    }
}
impl FromMono for u16 {
    fn from_mono(v: f32) -> Self {
        ((v.clamp(-1.0, 1.0) * 32767.0) + 32768.0).round().clamp(0.0, 65535.0) as u16
    }
}
impl FromMono for i32 {
    fn from_mono(v: f32) -> Self {
        (v.clamp(-1.0, 1.0) * 2147483647.0).round() as i32
    }
}

// ---------------------------------------------------------------------------
// Engine (cpal duplex thread)
// ---------------------------------------------------------------------------

/// Handle to a running real-time denoising pipeline.
pub struct NoiseEngine {
    shared: Arc<Shared>,
    stop: Option<Sender<()>>,
    join: Option<JoinHandle<()>>,
    mic_name: String,
    spk_name: String,
}

impl NoiseEngine {
    /// Start capturing from `mic_name` (falls back to the default input device) and
    /// playing the denoised signal to `spk_name` (falls back to default output).
    pub fn start(mic_name: &str, spk_name: &str, noise_level: u8) -> Result<Self, String> {
        let shared = Arc::new(Shared::new(noise_level));
        let mic = mic_name.to_string();
        let spk = spk_name.to_string();
        let (tx, rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let shared_thread = shared.clone();
        let mic_thread = mic.clone();
        let spk_thread = spk.clone();
        let join = std::thread::Builder::new()
            .name("cv-noise-engine".into())
            .spawn(move || engine_thread(shared_thread, mic_thread, spk_thread, ready_tx, rx))
            .map_err(|e| format!("Could not start audio thread: {e}"))?;

        match ready_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(())) => Ok(Self {
                shared,
                stop: Some(tx),
                join: Some(join),
                mic_name: mic,
                spk_name: spk,
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = tx.send(());
                let _ = join.join();
                Err("Audio engine did not start in time".into())
            }
        }
    }

    /// Live metrics for the dashboard.
    pub fn stats(&self) -> NoiseStats {
        self.shared.snapshot()
    }

    pub fn is_running(&self) -> bool {
        self.shared.alive.load(Ordering::Relaxed)
    }

    pub fn mic_name(&self) -> &str {
        &self.mic_name
    }

    pub fn spk_name(&self) -> &str {
        &self.spk_name
    }

    /// Update the wet/dry mix from the shield intensity slider (40..=100).
    pub fn set_intensity(&self, noise_level: u8) {
        self.shared.set_wet(wet_from_level(noise_level));
    }

    /// Bypass keeps the pipeline alive but passes the dry microphone through.
    pub fn set_bypass(&self, bypass: bool) {
        self.shared.bypass.store(bypass, Ordering::Relaxed);
    }

    /// Boost the voice at the engine output, in dB (0..=40). A soft limiter
    /// prevents harsh clipping on loud peaks.
    pub fn set_boost_db(&self, db: f32) {
        self.shared.set_boost(db_to_linear(db));
    }

    /// Stop and release the audio streams.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        if let Some(h) = self.join.take() {
            let _ = h.join();
        }
        self.shared.alive.store(false, Ordering::Relaxed);
    }
}

impl Drop for NoiseEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn find_named(
    devices: Option<impl Iterator<Item = cpal::Device>>,
    name: &str,
) -> Option<cpal::Device> {
    let want = name.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    if let Some(iter) = devices {
        for d in iter {
            let dev_name = d.name().unwrap_or_default().trim().to_lowercase();
            if dev_name.is_empty() {
                continue;
            }
            if dev_name == want || dev_name.contains(&want) || want.contains(&dev_name) {
                return Some(d);
            }
        }
    }
    None
}

fn engine_thread(
    shared: Arc<Shared>,
    mic_name: String,
    spk_name: String,
    ready: mpsc::SyncSender<Result<(), String>>,
    stop_rx: Receiver<()>,
) {
    let result = run_engine(&shared, &mic_name, &spk_name, &ready, &stop_rx);
    if let Err(e) = result {
        let _ = ready.send(Err(e));
    }
    shared.alive.store(false, Ordering::Relaxed);
}

fn run_engine(
    shared: &Arc<Shared>,
    mic_name: &str,
    spk_name: &str,
    ready: &mpsc::SyncSender<Result<(), String>>,
    stop_rx: &Receiver<()>,
) -> Result<(), String> {
    let host = cpal::default_host();

    let in_dev = {
        let named = find_named(host.input_devices().ok(), mic_name);
        named
            .or_else(|| host.default_input_device())
            .ok_or_else(|| "No microphone detected".to_string())?
    };
    let out_dev = {
        let named = find_named(host.output_devices().ok(), spk_name);
        named
            .or_else(|| host.default_output_device())
            .ok_or_else(|| "No speaker detected".to_string())?
    };

    let in_cfg = in_dev
        .default_input_config()
        .map_err(|e| format!("Microphone configuration unavailable: {e}"))?;
    let out_cfg = out_dev
        .default_output_config()
        .map_err(|e| format!("Speaker configuration unavailable: {e}"))?;
    let in_rate = in_cfg.sample_rate().0;
    let out_rate = out_cfg.sample_rate().0;
    let core = Arc::new(Mutex::new(DenoiseCore::new(in_rate, out_rate)));

    let in_stream = build_input_stream(&in_dev, &in_cfg, core.clone(), shared.clone())?;
    let out_stream = build_output_stream(&out_dev, &out_cfg, core, shared.clone())?;

    in_stream
        .play()
        .map_err(|e| format!("Microphone stream failed: {e}"))?;
    out_stream
        .play()
        .map_err(|e| format!("Speaker stream failed: {e}"))?;

    shared.alive.store(true, Ordering::Relaxed);
    let _ = ready.send(Ok(()));

    // Hold both streams alive until the UI asks to stop.
    let _ = stop_rx.recv();
    drop(out_stream);
    drop(in_stream);
    Ok(())
}

fn build_input_stream(
    device: &cpal::Device,
    cfg: &cpal::SupportedStreamConfig,
    core: Arc<Mutex<DenoiseCore>>,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, String> {
    let stream_cfg: StreamConfig = cfg.config();
    let channels = (cfg.channels() as usize).max(1);
    let err_shared = shared.clone();
    let err_fn = move |_e: cpal::StreamError| {
        err_shared.alive.store(false, Ordering::Relaxed);
    };
    let res = match cfg.sample_format() {
        SampleFormat::F32 => input_stream_for::<f32>(device, &stream_cfg, channels, core, shared, err_fn),
        SampleFormat::I16 => input_stream_for::<i16>(device, &stream_cfg, channels, core, shared, err_fn),
        SampleFormat::U16 => input_stream_for::<u16>(device, &stream_cfg, channels, core, shared, err_fn),
        SampleFormat::I32 => input_stream_for::<i32>(device, &stream_cfg, channels, core, shared, err_fn),
        other => return Err(format!("Unsupported microphone sample format: {other:?}")),
    };
    res.map_err(|e| format!("Could not open microphone: {e}"))
}

fn input_stream_for<T>(
    device: &cpal::Device,
    cfg: &StreamConfig,
    channels: usize,
    core: Arc<Mutex<DenoiseCore>>,
    shared: Arc<Shared>,
    mut err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + ToMono + Send + 'static,
{
    device.build_input_stream(
        cfg,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            if data.is_empty() {
                return;
            }
            let mut mono: Vec<f32> = Vec::with_capacity(data.len() / channels + 1);
            for frame in data.chunks(channels) {
                let mut sum = 0.0f32;
                for s in frame {
                    sum += s.to_mono();
                }
                mono.push((sum / frame.len() as f32).clamp(-1.0, 1.0));
            }
            if let Ok(mut c) = core.lock() {
                c.process_input(&mono, &shared);
            }
        },
        err_fn,
        None,
    )
}

fn build_output_stream(
    device: &cpal::Device,
    cfg: &cpal::SupportedStreamConfig,
    core: Arc<Mutex<DenoiseCore>>,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, String> {
    let stream_cfg: StreamConfig = cfg.config();
    let channels = (cfg.channels() as usize).max(1);
    let err_shared = shared.clone();
    let err_fn = move |_e: cpal::StreamError| {
        err_shared.alive.store(false, Ordering::Relaxed);
    };
    let res = match cfg.sample_format() {
        SampleFormat::F32 => output_stream_for::<f32>(device, &stream_cfg, channels, core, err_fn),
        SampleFormat::I16 => output_stream_for::<i16>(device, &stream_cfg, channels, core, err_fn),
        SampleFormat::U16 => output_stream_for::<u16>(device, &stream_cfg, channels, core, err_fn),
        SampleFormat::I32 => output_stream_for::<i32>(device, &stream_cfg, channels, core, err_fn),
        other => return Err(format!("Unsupported speaker sample format: {other:?}")),
    };
    res.map_err(|e| format!("Could not open speaker: {e}"))
}

fn output_stream_for<T>(
    device: &cpal::Device,
    cfg: &StreamConfig,
    channels: usize,
    core: Arc<Mutex<DenoiseCore>>,
    mut err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + FromMono + Send + 'static,
{
    device.build_output_stream(
        cfg,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let frames = data.len() / channels;
            if frames == 0 {
                return;
            }
            let mut mono = vec![0.0f32; frames];
            if let Ok(mut c) = core.lock() {
                c.pull_output(&mut mono, 1);
            }
            for (frame_idx, frame) in data.chunks_mut(channels).enumerate() {
                let s = mono.get(frame_idx).copied().unwrap_or(0.0);
                let out = T::from_mono(s);
                for dst in frame.iter_mut() {
                    *dst = out;
                }
            }
        },
        err_fn,
        None,
    )
}

// ---------------------------------------------------------------------------
// Test bench: record the microphone, denoise offline, play back A/B
// ---------------------------------------------------------------------------

/// Raw microphone take captured by the test bench.
#[derive(Clone, Debug)]
pub struct RecordedAudio {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

/// Result of running RNNoise offline over a recorded take.
#[derive(Clone, Debug, Default)]
pub struct TakeAnalysis {
    pub denoised: Vec<f32>,
    pub sample_rate: u32,
    pub duration_secs: f32,
    pub removed_pct: f32,
    pub vad: f32,
    pub in_rms: f32,
    pub out_rms: f32,
}

struct RecShared {
    samples: Mutex<Vec<f32>>,
    level_bits: AtomicU32,
    active: AtomicBool,
}

/// Recording session for the test bench. The microphone stream runs on its own
/// thread and stops automatically after `max_secs` (or earlier on `finish`).
pub struct Recorder {
    shared: Arc<RecShared>,
    stop: Option<Sender<()>>,
    join: Option<JoinHandle<Result<RecordedAudio, String>>>,
    started: Instant,
    max_secs: f32,
}

impl Recorder {
    pub fn start(mic_name: &str, max_secs: f32) -> Result<Self, String> {
        let max_secs = max_secs.clamp(1.0, 60.0);
        let shared = Arc::new(RecShared {
            samples: Mutex::new(Vec::new()),
            level_bits: AtomicU32::new(0),
            active: AtomicBool::new(false),
        });
        let (tx, rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, String>>(1);
        let sh = shared.clone();
        let mic = mic_name.to_string();
        let join = std::thread::Builder::new()
            .name("cv-bench-recorder".into())
            .spawn(move || record_thread(sh, mic, max_secs, ready_tx, rx))
            .map_err(|e| format!("Impossible de démarrer le thread d'enregistrement : {e}"))?;

        match ready_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(_rate)) => Ok(Self {
                shared,
                stop: Some(tx),
                join: Some(join),
                started: Instant::now(),
                max_secs,
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = tx.send(());
                let _ = join.join();
                Err("Le microphone n'a pas démarré à temps".into())
            }
        }
    }

    /// Seconds elapsed since the capture started, capped at the selected duration.
    pub fn elapsed(&self) -> f32 {
        self.started.elapsed().as_secs_f32().min(self.max_secs)
    }

    pub fn max_secs(&self) -> f32 {
        self.max_secs
    }

    /// Smoothed microphone input level in 0..=1 for the live meter.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    pub fn is_active(&self) -> bool {
        self.shared.active.load(Ordering::Relaxed)
    }

    /// Stop capturing and return the recorded samples (blocks a few milliseconds).
    pub fn finish(mut self) -> Result<RecordedAudio, String> {
        self.finish_inner()
    }

    fn finish_inner(&mut self) -> Result<RecordedAudio, String> {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        match self.join.take() {
            Some(j) => j
                .join()
                .map_err(|_| "Thread d'enregistrement interrompu".to_string())?,
            None => Err("Enregistrement déjà terminé".into()),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.join.is_some() {
            let _ = self.finish_inner();
        }
    }
}

fn record_thread(
    shared: Arc<RecShared>,
    mic_name: String,
    max_secs: f32,
    ready: mpsc::SyncSender<Result<u32, String>>,
    stop_rx: Receiver<()>,
) -> Result<RecordedAudio, String> {
    let result = run_recorder(&shared, &mic_name, max_secs, &ready, &stop_rx);
    if let Err(e) = &result {
        let _ = ready.send(Err(e.clone()));
    }
    shared.active.store(false, Ordering::Relaxed);
    result
}

fn run_recorder(
    shared: &Arc<RecShared>,
    mic_name: &str,
    max_secs: f32,
    ready: &mpsc::SyncSender<Result<u32, String>>,
    stop_rx: &Receiver<()>,
) -> Result<RecordedAudio, String> {
    let host = cpal::default_host();
    let dev = {
        let named = find_named(host.input_devices().ok(), mic_name);
        named
            .or_else(|| host.default_input_device())
            .ok_or_else(|| "Aucun microphone détecté".to_string())?
    };
    let cfg = dev
        .default_input_config()
        .map_err(|e| format!("Configuration du microphone indisponible : {e}"))?;
    let rate = cfg.sample_rate().0;
    let channels = (cfg.channels() as usize).max(1);
    let stream_cfg: StreamConfig = cfg.config();
    let err_shared = shared.clone();
    let err_fn = move |_e: cpal::StreamError| {
        err_shared.active.store(false, Ordering::Relaxed);
    };
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => build_rec_stream::<f32>(&dev, &stream_cfg, channels, shared.clone(), err_fn),
        SampleFormat::I16 => build_rec_stream::<i16>(&dev, &stream_cfg, channels, shared.clone(), err_fn),
        SampleFormat::U16 => build_rec_stream::<u16>(&dev, &stream_cfg, channels, shared.clone(), err_fn),
        SampleFormat::I32 => build_rec_stream::<i32>(&dev, &stream_cfg, channels, shared.clone(), err_fn),
        other => {
            return Err(format!(
                "Format d'échantillonnage micro non pris en charge : {other:?}"
            ))
        }
    }
    .map_err(|e| format!("Impossible d'ouvrir le microphone : {e}"))?;
    stream
        .play()
        .map_err(|e| format!("Flux microphone : {e}"))?;
    shared.active.store(true, Ordering::Relaxed);
    let _ = ready.send(Ok(rate));

    let deadline = Instant::now() + Duration::from_secs_f32(max_secs);
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let wait = (deadline - now).min(Duration::from_millis(100));
        match stop_rx.recv_timeout(wait) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    drop(stream);
    shared.active.store(false, Ordering::Relaxed);
    let samples = shared
        .samples
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default();
    Ok(RecordedAudio {
        samples,
        sample_rate: rate,
    })
}

fn build_rec_stream<T>(
    device: &cpal::Device,
    cfg: &StreamConfig,
    channels: usize,
    shared: Arc<RecShared>,
    mut err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + ToMono + Send + 'static,
{
    device.build_input_stream(
        cfg,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            if data.is_empty() {
                return;
            }
            let mut mono: Vec<f32> = Vec::with_capacity(data.len() / channels + 1);
            let mut sum_sq = 0.0f32;
            for frame in data.chunks(channels) {
                let mut sum = 0.0f32;
                for s in frame {
                    sum += s.to_mono();
                }
                let m = (sum / frame.len() as f32).clamp(-1.0, 1.0);
                sum_sq += m * m;
                mono.push(m);
            }
            if let Ok(mut g) = shared.samples.lock() {
                g.extend_from_slice(&mono);
            }
            let rms = (sum_sq / mono.len().max(1) as f32).sqrt();
            let level = (rms * 5.0).clamp(0.0, 1.0);
            let prev = f32::from_bits(shared.level_bits.load(Ordering::Relaxed));
            shared
                .level_bits
                .store((prev * 0.68 + level * 0.32).to_bits(), Ordering::Relaxed);
        },
        err_fn,
        None,
    )
}

/// Run RNNoise offline over a recorded take with the given shield intensity.
/// Returns the denoised samples at the same sample rate plus measured stats.
pub fn analyze_take(raw: &[f32], sample_rate: u32, noise_level: u8) -> TakeAnalysis {
    let rate = sample_rate.max(8_000);
    let shared = Shared::new(noise_level);
    let mut core = DenoiseCore::new(rate, rate);
    // Quiet microphones hurt RNNoise's voice detection: lift very low-level takes
    // into the denoiser's working range first (up to +24 dB), and keep that gain
    // in the denoised output so the result is audible on playback.
    let raw_rms = rms(raw);
    let pre_gain = if raw_rms > 1e-5 && raw_rms < 0.02 {
        (0.05 / raw_rms).clamp(1.0, 16.0)
    } else {
        1.0
    };
    let boosted: Vec<f32> = if pre_gain > 1.0 {
        raw.iter().map(|s| (s * pre_gain).clamp(-1.0, 1.0)).collect()
    } else {
        raw.to_vec()
    };
    let mut denoised: Vec<f32> = Vec::with_capacity(raw.len());
    for chunk in boosted.chunks(4_800) {
        core.process_input(chunk, &shared);
        while let Some(s) = core.fifo.pop_front() {
            denoised.push(s);
        }
    }
    let stats = shared.snapshot();
    let n = raw.len().min(denoised.len());
    // Skip the warm-up frame (dry fade-in) for the energy comparison, which is
    // done at the original input scale so `removed_pct` stays honest.
    let skip = FRAME.min(n);
    let mut e_in = 0f64;
    let mut e_out = 0f64;
    for i in skip..n {
        let a = raw[i] as f64;
        let b = denoised[i] as f64 / pre_gain as f64;
        e_in += a * a;
        e_out += b * b;
    }
    let count = n.saturating_sub(skip).max(1) as f64;
    let in_rms = (e_in / count).sqrt() as f32;
    let out_rms = (e_out / count).sqrt() as f32;
    let removed_pct = if e_in > 1e-12 {
        (((1.0 - e_out / e_in).clamp(0.0, 1.0)) * 100.0) as f32
    } else {
        0.0
    };
    TakeAnalysis {
        denoised,
        sample_rate: rate,
        duration_secs: raw.len() as f32 / rate as f32,
        removed_pct,
        vad: stats.vad,
        in_rms,
        out_rms,
    }
}

/// Playback of a recorded take through the selected speaker, with a live
/// linear gain (voice boost) applied through a soft limiter.
pub struct Playback {
    cursor: Arc<AtomicUsize>,
    alive: Arc<AtomicBool>,
    gain: Arc<AtomicU32>,
    stop: Option<Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl Playback {
    /// Start playback with a fixed linear `gain` (use [`auto_playback_gain`] for
    /// automatic normalization). The gain can be changed while playing with
    /// [`Playback::set_gain`].
    pub fn start(
        samples: &[f32],
        sample_rate: u32,
        spk_name: &str,
        gain: f32,
    ) -> Result<Self, String> {
        let data: Vec<f32> = samples.to_vec();
        let cursor = Arc::new(AtomicUsize::new(0));
        let alive = Arc::new(AtomicBool::new(false));
        let gain = Arc::new(AtomicU32::new(gain.clamp(1.0, db_to_linear(BOOST_MAX_DB)).to_bits()));
        let (tx, rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let spk = spk_name.to_string();
        let cursor_thread = cursor.clone();
        let alive_thread = alive.clone();
        let gain_thread = gain.clone();
        let join = std::thread::Builder::new()
            .name("cv-bench-player".into())
            .spawn(move || {
                if let Err(e) = run_player(
                    data,
                    sample_rate,
                    &spk,
                    &ready_tx,
                    &rx,
                    &cursor_thread,
                    &gain_thread,
                    &alive_thread,
                ) {
                    let _ = ready_tx.send(Err(e));
                }
                alive_thread.store(false, Ordering::Relaxed);
            })
            .map_err(|e| format!("Impossible de démarrer le thread de lecture : {e}"))?;

        match ready_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(())) => Ok(Self {
                cursor,
                alive,
                gain,
                stop: Some(tx),
                join: Some(join),
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = tx.send(());
                let _ = join.join();
                Err("La lecture n'a pas démarré à temps".into())
            }
        }
    }

    pub fn is_playing(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// Change the linear playback gain live (1.0 = no boost, max +40 dB).
    pub fn set_gain(&self, gain: f32) {
        let clamped = gain.clamp(1.0, db_to_linear(BOOST_MAX_DB));
        self.gain.store(clamped.to_bits(), Ordering::Relaxed);
    }

    /// Current linear playback gain.
    pub fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }

    /// Stop playback and release the speaker stream.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        self.alive.store(false, Ordering::Relaxed);
        let _ = &self.cursor;
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        if self.join.is_some() {
            self.shutdown();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_player(
    data: Vec<f32>,
    sample_rate: u32,
    spk_name: &str,
    ready: &mpsc::SyncSender<Result<(), String>>,
    stop_rx: &Receiver<()>,
    cursor: &Arc<AtomicUsize>,
    gain: &Arc<AtomicU32>,
    alive: &Arc<AtomicBool>,
) -> Result<(), String> {
    let host = cpal::default_host();
    let dev = {
        let named = find_named(host.output_devices().ok(), spk_name);
        named
            .or_else(|| host.default_output_device())
            .ok_or_else(|| "Aucun haut-parleur détecté".to_string())?
    };
    let cfg = dev
        .default_output_config()
        .map_err(|e| format!("Configuration du haut-parleur indisponible : {e}"))?;
    let out_rate = cfg.sample_rate().0;
    let channels = (cfg.channels() as usize).max(1);
    let mut rs = LinearResampler::new(sample_rate.max(8_000), out_rate);
    let play = Arc::new(rs.process(&data));
    let total = play.len();
    let stream_cfg: StreamConfig = cfg.config();
    let err_alive = alive.clone();
    let err_fn = move |_e: cpal::StreamError| {
        err_alive.store(false, Ordering::Relaxed);
    };
    let gain_cb = gain.clone();
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => build_play_stream::<f32>(&dev, &stream_cfg, channels, play, cursor.clone(), gain_cb, err_fn),
        SampleFormat::I16 => build_play_stream::<i16>(&dev, &stream_cfg, channels, play, cursor.clone(), gain_cb, err_fn),
        SampleFormat::U16 => build_play_stream::<u16>(&dev, &stream_cfg, channels, play, cursor.clone(), gain_cb, err_fn),
        SampleFormat::I32 => build_play_stream::<i32>(&dev, &stream_cfg, channels, play, cursor.clone(), gain_cb, err_fn),
        other => {
            return Err(format!(
                "Format d'échantillonnage haut-parleur non pris en charge : {other:?}"
            ))
        }
    }
    .map_err(|e| format!("Impossible d'ouvrir le haut-parleur : {e}"))?;
    stream
        .play()
        .map_err(|e| format!("Flux haut-parleur : {e}"))?;
    alive.store(true, Ordering::Relaxed);
    let _ = ready.send(Ok(()));

    loop {
        if cursor.load(Ordering::Relaxed) >= total {
            break;
        }
        match stop_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    drop(stream);
    alive.store(false, Ordering::Relaxed);
    Ok(())
}

fn build_play_stream<T>(
    device: &cpal::Device,
    cfg: &StreamConfig,
    channels: usize,
    play: Arc<Vec<f32>>,
    cursor: Arc<AtomicUsize>,
    gain: Arc<AtomicU32>,
    mut err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + FromMono + Send + 'static,
{
    device.build_output_stream(
        cfg,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
            let g = f32::from_bits(gain.load(Ordering::Relaxed));
            for frame in out.chunks_mut(channels) {
                let idx = cursor.fetch_add(1, Ordering::Relaxed);
                let s = play.get(idx).copied().unwrap_or(0.0);
                let v = T::from_mono(soft_limit(s * g));
                for dst in frame.iter_mut() {
                    *dst = v;
                }
            }
        },
        err_fn,
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_identity_and_upsample() {
        let mut id = LinearResampler::new(48_000, 48_000);
        let input: Vec<f32> = (0..480).map(|i| (i as f32 * 0.01).sin()).collect();
        assert_eq!(id.process(&input), input);

        // Upsample a ramp: 16k -> 48k yields roughly 3x samples and follows the values.
        let mut up = LinearResampler::new(16_000, 48_000);
        let ramp: Vec<f32> = (0..160).map(|i| i as f32 / 160.0).collect();
        let mut out = Vec::new();
        for block in ramp.chunks(37) {
            out.extend(up.process(block));
        }
        assert!((out.len() as i32 - 480).abs() <= 3, "len {}", out.len());
        assert!((out[0] - ramp[0]).abs() < 1e-6);
        // Monotonic non-decreasing linear interpolation.
        for w in out.windows(2) {
            assert!(w[1] >= w[0] - 1e-6);
        }
        // Continuity: value at the start of the second block continues the first block.
        let mut down = LinearResampler::new(48_000, 16_000);
        let ones = vec![1.0f32; 480];
        let out = down.process(&ones);
        assert_eq!(out.len(), 160);
        assert!(out.iter().all(|v| (*v - 1.0).abs() < 1e-4));
    }

    fn lcg_noise(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (((*seed >> 8) as f32) / 16_777_216.0) * 2.0 - 1.0
    }

    fn run_core_noise(level: u8, bypass: bool, seconds: f32) -> (NoiseStats, Vec<f32>) {
        let shared = Shared::new(level);
        shared.bypass.store(bypass, Ordering::Relaxed);
        let mut core = DenoiseCore::new(48_000, 48_000);
        let mut seed = 0x1234_5678u32;
        let total = (48_000.0 * seconds) as usize;
        let mut fed = 0usize;
        let mut out = Vec::new();
        while fed < total {
            let n = 441.min(total - fed); // unaligned blocks exercise frame accumulation
            let block: Vec<f32> = (0..n).map(|_| lcg_noise(&mut seed) * 0.05).collect();
            core.process_input(&block, &shared);
            let mut sink = vec![0.0f32; n];
            core.pull_output(&mut sink, 1);
            out.extend_from_slice(&sink);
            fed += n;
        }
        (shared.snapshot(), out)
    }

    #[test]
    fn rnnoise_reduces_white_noise() {
        let (stats, out) = run_core_noise(100, false, 4.0);
        assert!(stats.noise_removed >= 30, "removed {}%", stats.noise_removed);
        let tail = &out[out.len() - 24_000..];
        let out_e: f32 = tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32;
        let in_e = 0.05 * 0.05 / 3.0;
        assert!(out_e < in_e * 0.7, "output energy {out_e} vs input {in_e}");
    }

    #[test]
    fn bypass_passes_dry_signal() {
        let (stats, _out) = run_core_noise(100, true, 1.0);
        assert_eq!(stats.noise_removed, 0);
        assert!(stats.mic_rms > 0.005, "mic rms {}", stats.mic_rms);
    }

    #[test]
    fn noise_only_stays_low_vad_and_silence_is_safe() {
        let shared = Shared::new(90);
        let mut core = DenoiseCore::new(48_000, 48_000);
        // Pure silence first.
        let zeros = vec![0.0f32; 4800];
        core.process_input(&zeros, &shared);
        // Then noise for a couple of seconds.
        let mut seed = 7u32;
        for _ in 0..200 {
            let block: Vec<f32> = (0..480).map(|_| lcg_noise(&mut seed) * 0.03).collect();
            core.process_input(&block, &shared);
        }
        let stats = shared.snapshot();
        assert!(stats.vad < 0.5, "vad {} on noise-only input", stats.vad);
        assert!(stats.noise_removed > 20, "removed {}%", stats.noise_removed);
    }

    /// Hardware probe: `cargo test probe_noise_engine -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn probe_noise_engine() {
        match NoiseEngine::start("", "", 90) {
            Ok(engine) => {
                std::thread::sleep(Duration::from_millis(2500));
                let stats = engine.stats();
                println!("engine stats: {stats:?}");
                assert!(stats.running, "engine should still be running");
                engine.stop();
                println!("engine stopped cleanly");
            }
            Err(e) => panic!("could not start real audio engine: {e}"),
        }
    }

    #[test]
    fn wet_mix_scales_with_intensity() {
        assert!((wet_from_level(40) - 0.4).abs() < 1e-6);
        assert!((wet_from_level(90) - 0.9).abs() < 1e-6);
        assert!((wet_from_level(100) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn offline_analysis_reduces_noise_and_keeps_length() {
        let mut seed = 0x2468_ACE1u32;
        let raw: Vec<f32> = (0..48_000 * 2).map(|_| lcg_noise(&mut seed) * 0.06).collect();
        let take = analyze_take(&raw, 48_000, 100);
        assert!(
            (take.denoised.len() as i32 - raw.len() as i32).abs() <= 480,
            "len {} vs {}",
            take.denoised.len(),
            raw.len()
        );
        assert!(take.removed_pct >= 30.0, "removed {}%", take.removed_pct);
        assert!(take.vad < 0.5, "vad {}", take.vad);
        assert!((take.duration_secs - 2.0).abs() < 0.01);
        assert!(
            take.in_rms > 0.01 && take.out_rms < take.in_rms,
            "rms in {} out {}",
            take.in_rms,
            take.out_rms
        );
    }

    /// Bench hardware probe: `cargo test probe_bench_capture -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn probe_bench_capture() {
        let rec = Recorder::start("", 1.5).expect("recorder should start");
        std::thread::sleep(Duration::from_millis(700));
        let elapsed = rec.elapsed();
        let level = rec.level();
        let audio = rec.finish().expect("recorder should finish");
        println!(
            "recorded {} samples at {} Hz ({} s mono), elapsed {:.2}s, level {:.3}",
            audio.samples.len(),
            audio.sample_rate,
            audio.samples.len() as f32 / audio.sample_rate as f32,
            elapsed,
            level
        );
        assert!(audio.samples.len() > (audio.sample_rate as usize) / 2);
        let take = analyze_take(&audio.samples, audio.sample_rate, 90);
        println!(
            "offline rnnoise: removed {:.1}% vad {:.2} in_rms {:.4} out_rms {:.4}",
            take.removed_pct, take.vad, take.in_rms, take.out_rms
        );
        let gain = auto_playback_gain(&take.denoised);
        println!("auto playback boost: +{:.1} dB", 20.0 * gain.log10());
        let pb = Playback::start(&take.denoised, take.sample_rate, "", gain)
            .expect("playback should start");
        assert!(pb.is_playing());
        std::thread::sleep(Duration::from_millis(300));
        pb.stop();
        println!("playback stopped cleanly");
    }

    #[test]
    fn soft_limit_is_transparent_below_knee_and_bounded() {
        assert!((soft_limit(0.5) - 0.5).abs() < 1e-6);
        assert!((soft_limit(-0.8) + 0.8).abs() < 1e-6);
        assert!(soft_limit(5.0) <= 1.0 && soft_limit(5.0) > 0.8);
        assert!(soft_limit(-5.0) >= -1.0 && soft_limit(-5.0) < -0.8);
    }

    #[test]
    fn auto_playback_gain_boosts_quiet_takes_and_keeps_headroom() {
        let quiet: Vec<f32> = (0..4_800)
            .map(|i| (i as f32 * 0.05).sin() * 0.002)
            .collect();
        let g = auto_playback_gain(&quiet);
        assert!(g > 10.0, "quiet take should be boosted, got {g}");
        assert!(rms(&quiet) * g <= PLAYBACK_TARGET_RMS * 1.01);
        assert!(peak(&quiet) * g <= 2.0 + 1e-4);
        // A loud take is not made louder.
        let loud: Vec<f32> = (0..4_800)
            .map(|i| (i as f32 * 0.05).sin() * 0.6)
            .collect();
        assert_eq!(auto_playback_gain(&loud), 1.0);
        // Silence stays at unity (nothing to amplify).
        assert_eq!(auto_playback_gain(&vec![0.0f32; 100]), 1.0);
    }

    #[test]
    fn boost_scales_engine_output_up_to_the_limiter() {
        let dry = vec![0.1f32; 4_800];
        let shared = Shared::new(100);
        shared.bypass.store(true, Ordering::Relaxed);
        let mut core = DenoiseCore::new(48_000, 48_000);
        core.process_input(&dry, &shared);
        let mut flat = vec![0.0f32; 4_800];
        core.pull_output(&mut flat, 1);
        let last = *flat.last().unwrap();
        assert!((last - 0.1).abs() < 0.01, "bypass unity, got {last}");

        // +12 dB on the same bypassed signal -> ~0.4 sample.
        let shared2 = Shared::new(100);
        shared2.bypass.store(true, Ordering::Relaxed);
        shared2.set_boost(db_to_linear(12.0));
        let mut core2 = DenoiseCore::new(48_000, 48_000);
        core2.process_input(&dry, &shared2);
        let mut boosted = vec![0.0f32; 4_800];
        core2.pull_output(&mut boosted, 1);
        let last2 = *boosted.last().unwrap();
        assert!((last2 - 0.4).abs() < 0.04, "+12 dB should be ~0.4, got {last2}");

        // Huge input with max boost is soft-limited, never above 1.0.
        let hot = vec![0.8f32; 4_800];
        let shared3 = Shared::new(100);
        shared3.bypass.store(true, Ordering::Relaxed);
        shared3.set_boost(db_to_linear(BOOST_MAX_DB));
        let mut core3 = DenoiseCore::new(48_000, 48_000);
        core3.process_input(&hot, &shared3);
        let mut out = vec![0.0f32; 4_800];
        core3.pull_output(&mut out, 1);
        assert!(out.iter().all(|s| s.abs() <= 1.0));
    }

    #[test]
    fn quiet_take_is_lifted_before_rnnoise_and_kept_audible() {
        let mut seed = 0x0BAD_F00Du32;
        let raw: Vec<f32> = (0..48_000).map(|_| lcg_noise(&mut seed) * 0.0012).collect();
        let take = analyze_take(&raw, 48_000, 90);
        assert!(take.in_rms > 0.0003 && take.in_rms < 0.002);
        assert!(
            take.out_rms > 0.0,
            "denoised output should not be silent"
        );
        assert!(take.removed_pct >= 20.0, "removed {}%", take.removed_pct);
        // The denoised buffer is boosted compared to the raw capture.
        assert!(peak(&take.denoised) > peak(&raw) * 4.0);
    }

    #[test]
    fn offline_analysis_handles_resampled_input() {
        let mut seed = 0x1357_9BDFu32;
        let raw: Vec<f32> = (0..44_100).map(|_| lcg_noise(&mut seed) * 0.05).collect();
        let take = analyze_take(&raw, 44_100, 90);
        assert_eq!(take.sample_rate, 44_100);
        assert!(
            (take.denoised.len() as i32 - raw.len() as i32).abs() <= 128,
            "len {}",
            take.denoised.len()
        );
        assert!(take.removed_pct >= 25.0, "removed {}%", take.removed_pct);
    }
}
