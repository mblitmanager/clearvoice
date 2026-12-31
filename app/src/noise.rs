//! Real-time microphone noise reduction.
//!
//! A cpal pipeline: the selected microphone is captured, converted to mono,
//! resampled to 48 kHz, processed frame by frame with RNNoise (`nnnoiseless`, pure
//! Rust), mixed with the time-aligned dry signal according to the intensity, levelled
//! by a VAD-driven automatic gain and a lookahead limiter, then sent to a virtual
//! audio cable (for call apps) and/or to a local monitoring output. Everything runs
//! in memory on this machine; the engine only starts when the user explicitly starts it.
//!
//! The pure-DSP core (`DenoiseCore`, `AutoGain`, `Limiter`, `OutputQueue`,
//! `LinearResampler`) is independent of cpal so it can be unit-tested without audio
//! hardware.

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
/// RNNoise frame size (10 ms at 48 kHz). RNNoise output lags its input by one frame.
const FRAME: usize = DenoiseState::FRAME_SIZE;
/// Audio buffered before an output starts playing.
const PREFILL_MS: u32 = 30;
/// Upper bound of the output queue.
const MAX_QUEUE_MS: u32 = 100;
/// Time taken by a full-range change of intensity or bypass.
const MIX_RAMP_MS: f32 = 20.0;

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
    /// Gain currently applied by the automatic gain control, in dB.
    pub gain_db: f32,
    /// Number of times an output queue ran dry since the engine started.
    pub underruns: u32,
}

/// Atomics shared between the audio callbacks and the UI thread.
struct Shared {
    wet_bits: AtomicU32,
    auto_gain: AtomicBool,
    bypass: AtomicBool,
    in_rms_bits: AtomicU32,
    out_rms_bits: AtomicU32,
    removed_bits: AtomicU32,
    vad_bits: AtomicU32,
    gain_bits: AtomicU32,
    underruns: AtomicU32,
    alive: AtomicBool,
}

impl Shared {
    fn new(noise_level: u8) -> Self {
        let wet = wet_from_level(noise_level);
        Self {
            wet_bits: AtomicU32::new(wet.to_bits()),
            auto_gain: AtomicBool::new(false),
            bypass: AtomicBool::new(false),
            in_rms_bits: AtomicU32::new(0),
            out_rms_bits: AtomicU32::new(0),
            removed_bits: AtomicU32::new(0),
            vad_bits: AtomicU32::new(0),
            gain_bits: AtomicU32::new(0),
            underruns: AtomicU32::new(0),
            alive: AtomicBool::new(false),
        }
    }

    fn wet(&self) -> f32 {
        f32::from_bits(self.wet_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    fn set_wet(&self, wet: f32) {
        self.wet_bits.store(wet.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn snapshot(&self) -> NoiseStats {
        let removed = f32::from_bits(self.removed_bits.load(Ordering::Relaxed)).clamp(0.0, 100.0);
        NoiseStats {
            running: self.alive.load(Ordering::Relaxed),
            mic_rms: f32::from_bits(self.in_rms_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
            out_rms: f32::from_bits(self.out_rms_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
            noise_removed: removed.round() as u8,
            vad: f32::from_bits(self.vad_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
            gain_db: f32::from_bits(self.gain_bits.load(Ordering::Relaxed)),
            underruns: self.underruns.load(Ordering::Relaxed),
        }
    }
}

/// Map the 40..=100 intensity slider to the wet/dry mix (0.4..=1.0).
pub fn wet_from_level(noise_level: u8) -> f32 {
    (noise_level as f32 / 100.0).clamp(0.2, 1.0)
}

fn db_to_linear(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn linear_to_db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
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
#[allow(dead_code)]
pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

// ---------------------------------------------------------------------------
// Automatic gain
// ---------------------------------------------------------------------------

/// Speech level the automatic gain aims for (dBFS RMS).
const AGC_TARGET_DB: f32 = -20.0;
const AGC_MIN_DB: f32 = -6.0;
const AGC_MAX_DB: f32 = 24.0;
/// RNNoise voice probability above which a frame counts as speech.
const AGC_VAD_ON: f32 = 0.6;
/// Frames quieter than this are ignored by the speech level estimate.
const AGC_FLOOR_DB: f32 = -60.0;
/// Gain change per 10 ms frame.
const AGC_RISE_DB: f32 = 0.06; // 6 dB/s
const AGC_FALL_DB: f32 = 0.30; // 30 dB/s

/// VAD-driven automatic gain. The speech level is only measured on voiced frames;
/// outside speech the gain holds its value so background noise is not pumped up.
struct AutoGain {
    speech_db: Option<f32>,
    gain_db: f32,
    applied: f32,
}

impl AutoGain {
    fn new() -> Self {
        Self { speech_db: None, gain_db: 0.0, applied: 1.0 }
    }

    /// Update the gain from one 10 ms frame and apply it in place with a ramp.
    fn process(&mut self, frame: &mut [f32], vad: f32, enabled: bool) {
        let target = if enabled {
            let level = linear_to_db(rms(frame));
            if vad >= AGC_VAD_ON && level > AGC_FLOOR_DB {
                let s = match self.speech_db {
                    Some(prev) => prev + (level - prev) * 0.04,
                    None => level,
                };
                self.speech_db = Some(s);
                (AGC_TARGET_DB - s).clamp(AGC_MIN_DB, AGC_MAX_DB)
            } else {
                self.gain_db
            }
        } else {
            self.speech_db = None;
            0.0
        };
        let diff = target - self.gain_db;
        self.gain_db += if !enabled {
            diff.clamp(-AGC_FALL_DB, AGC_FALL_DB)
        } else {
            diff.clamp(-AGC_FALL_DB, AGC_RISE_DB)
        };
        let next = db_to_linear(self.gain_db);
        let start = self.applied;
        let n = frame.len().max(1) as f32;
        for (i, s) in frame.iter_mut().enumerate() {
            *s *= start + (next - start) * ((i + 1) as f32 / n);
        }
        self.applied = next;
    }
}

// ---------------------------------------------------------------------------
// Lookahead limiter
// ---------------------------------------------------------------------------

/// Output ceiling of the limiter (-1 dBFS).
const LIMIT_CEILING: f32 = 0.891_250_9;
const LOOKAHEAD_MS: f32 = 3.0;
const RELEASE_MS: f32 = 100.0;

/// Brickwall limiter with lookahead. The signal is delayed while the gain is ramped
/// down ahead of each peak, so peaks are reduced without waveshaping.
struct Limiter {
    len: usize,
    delay: Vec<f32>,
    pos: usize,
    env: f32,
    release: f32,
    /// Monotonic queue of (index, envelope) for the sliding minimum.
    mins: VecDeque<(u64, f32)>,
    avg: Vec<f32>,
    avg_sum: f64,
    n: u64,
}

impl Limiter {
    fn new(rate: u32) -> Self {
        let rate = rate.max(8_000) as f32;
        let len = ((rate * LOOKAHEAD_MS / 1000.0).round() as usize).max(1);
        Self {
            len,
            delay: vec![0.0; len],
            pos: 0,
            env: 1.0,
            release: 1.0 - (-1.0 / (rate * RELEASE_MS / 1000.0)).exp(),
            mins: VecDeque::with_capacity(len + 2),
            avg: vec![1.0; len],
            avg_sum: len as f64,
            n: 0,
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let x = if x.is_finite() { x } else { 0.0 };
        let a = x.abs();
        let req = if a > LIMIT_CEILING { LIMIT_CEILING / a } else { 1.0 };
        let released = self.env + (1.0 - self.env) * self.release;
        self.env = req.min(released);

        while self.mins.back().is_some_and(|&(_, v)| v >= self.env) {
            self.mins.pop_back();
        }
        self.mins.push_back((self.n, self.env));
        while self.mins.front().is_some_and(|&(i, _)| i + (self.len as u64) < self.n) {
            self.mins.pop_front();
        }
        let held = self.mins.front().map_or(1.0, |&(_, v)| v);

        self.avg_sum += held as f64 - self.avg[self.pos] as f64;
        self.avg[self.pos] = held;
        let gain = (self.avg_sum / self.len as f64) as f32;

        let delayed = self.delay[self.pos];
        self.delay[self.pos] = x;
        self.pos = (self.pos + 1) % self.len;
        self.n += 1;
        (delayed * gain.min(1.0)).clamp(-LIMIT_CEILING, LIMIT_CEILING)
    }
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
        let mut out = Vec::new();
        self.process_into(input, &mut out);
        out
    }

    /// Append the resampled `input` to `out`.
    fn process_into(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        if (self.step - 1.0).abs() < 1e-9 {
            out.extend_from_slice(input);
            return;
        }
        if !self.primed {
            self.prev = input[0];
            self.primed = true;
        }
        let l = input.len();
        out.reserve(((l as f64) / self.step).ceil() as usize + 2);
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
    }
}

// ---------------------------------------------------------------------------
// Output queue
// ---------------------------------------------------------------------------

/// One output device fed from the 48 kHz processed signal.
struct OutputQueue {
    rate: u32,
    resamp: LinearResampler,
    scratch: Vec<f32>,
    fifo: VecDeque<f32>,
    prefill: usize,
    cap: usize,
    playing: bool,
    underruns: u32,
    /// Offline analysis drains everything and never drops samples.
    offline: bool,
}

impl OutputQueue {
    fn new(rate: u32) -> Self {
        let rate = rate.max(8_000);
        let prefill = (rate * PREFILL_MS / 1000) as usize;
        let cap = (rate * MAX_QUEUE_MS / 1000) as usize;
        Self {
            rate,
            resamp: LinearResampler::new(RN_RATE, rate),
            scratch: Vec::with_capacity(cap),
            fifo: VecDeque::with_capacity(cap),
            prefill,
            cap,
            playing: false,
            underruns: 0,
            offline: false,
        }
    }

    fn push_48k(&mut self, samples: &[f32]) {
        self.scratch.clear();
        self.resamp.process_into(samples, &mut self.scratch);
        self.fifo.extend(self.scratch.iter().copied());
        if !self.offline && self.fifo.len() > self.cap {
            // Drop the oldest audio and come back to the prefill level.
            let excess = self.fifo.len() - self.prefill;
            self.fifo.drain(..excess);
        }
    }

    /// Fill a mono buffer. Waits for the prefill level before playing; an underrun
    /// is counted once, padded with silence, and the queue refills.
    fn pull(&mut self, out: &mut [f32]) {
        // Devices with large callbacks need a proportionally larger cushion.
        let needed = out.len() + (self.rate / 100) as usize;
        if needed > self.prefill {
            self.prefill = needed;
            self.cap = self.cap.max(needed * 2);
        }
        if !self.playing {
            if self.fifo.len() < self.prefill {
                out.fill(0.0);
                return;
            }
            self.playing = true;
        }
        let take = out.len().min(self.fifo.len());
        for (dst, s) in out.iter_mut().zip(self.fifo.drain(..take)) {
            *dst = s;
        }
        if take < out.len() {
            out[take..].fill(0.0);
            self.underruns += 1;
            self.playing = false;
        }
    }
}

// ---------------------------------------------------------------------------
// Pure DSP core
// ---------------------------------------------------------------------------

struct DenoiseCore {
    state: Box<DenoiseState<'static>>,
    in_resamp: LinearResampler,
    /// 48 kHz mono samples waiting to fill a complete RNNoise frame.
    pending: Vec<f32>,
    /// Previous input frame, aligned with the delayed RNNoise output.
    dry_delay: [f32; FRAME],
    out48: Vec<f32>,
    output: OutputQueue,
    monitor: Option<OutputQueue>,
    frames_done: u64,
    mix: f32,
    agc: AutoGain,
    limiter: Limiter,
    // Smoothed metrics.
    in_env: f32,
    out_env: f32,
    vad_env: f32,
    removed_env: f32,
    // Totals used by offline analysis.
    total_in: f64,
    total_mix: f64,
    vad_sum: f64,
}

impl DenoiseCore {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        Self {
            state: DenoiseState::new(),
            in_resamp: LinearResampler::new(in_rate, RN_RATE),
            pending: Vec::with_capacity(RN_RATE as usize / 10),
            dry_delay: [0.0; FRAME],
            out48: Vec::with_capacity(RN_RATE as usize / 10),
            output: OutputQueue::new(out_rate),
            monitor: None,
            frames_done: 0,
            mix: 0.0,
            agc: AutoGain::new(),
            limiter: Limiter::new(RN_RATE),
            in_env: 0.0,
            out_env: 0.0,
            vad_env: 0.0,
            removed_env: 0.0,
            total_in: 0.0,
            total_mix: 0.0,
            vad_sum: 0.0,
        }
    }

    /// Feed mono input samples at the input device rate; processed audio is appended
    /// to the output queues.
    fn process_input(&mut self, input: &[f32], shared: &Shared) {
        if input.is_empty() {
            return;
        }
        self.in_resamp.process_into(input, &mut self.pending);

        let bypass = shared.bypass.load(Ordering::Relaxed);
        let target_mix = if bypass { 0.0 } else { shared.wet() };
        let auto_gain = shared.auto_gain.load(Ordering::Relaxed);
        if self.frames_done == 0 {
            self.mix = target_mix;
        }
        let mix_step = 1000.0 / (MIX_RAMP_MS * RN_RATE as f32);
        let mut idx = 0usize;
        self.out48.clear();

        while self.pending.len() - idx >= FRAME {
            let chunk = &self.pending[idx..idx + FRAME];
            let mut xin = [0.0f32; FRAME];
            for i in 0..FRAME {
                xin[i] = (chunk[i] * 32768.0).clamp(-32768.0, 32767.0);
            }
            let mut xout = [0.0f32; FRAME];
            let vad = self.state.process_frame(&mut xout, &xin).clamp(0.0, 1.0);

            let mut frame = [0.0f32; FRAME];
            let mut e_in = 0f64;
            let mut e_mix = 0f64;
            for i in 0..FRAME {
                self.mix += (target_mix - self.mix).clamp(-mix_step, mix_step);
                let dry = self.dry_delay[i];
                let denoised = (xout[i] / 32768.0).clamp(-1.0, 1.0);
                let y = dry + (denoised - dry) * self.mix;
                frame[i] = y;
                e_in += (dry as f64) * (dry as f64);
                e_mix += (y as f64) * (y as f64);
            }
            self.dry_delay.copy_from_slice(chunk);

            self.agc.process(&mut frame, vad, auto_gain);
            let mut e_out = 0f64;
            for s in frame {
                let v = self.limiter.process(s);
                e_out += (v as f64) * (v as f64);
                self.out48.push(v);
            }

            if self.frames_done > 0 {
                self.total_in += e_in;
                self.total_mix += e_mix;
                self.vad_sum += vad as f64;
            }
            self.frames_done += 1;

            let in_ms = (e_in / FRAME as f64).sqrt() as f32;
            let out_ms = (e_out / FRAME as f64).sqrt() as f32;
            self.in_env = self.in_env * 0.82 + in_ms * 0.18;
            self.out_env = self.out_env * 0.82 + out_ms * 0.18;
            self.vad_env = self.vad_env * 0.80 + vad * 0.20;
            let inst_removed = if bypass || e_in <= 1e-9 {
                0.0
            } else {
                ((1.0 - e_mix / e_in) as f32).clamp(0.0, 1.0)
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
            shared
                .gain_bits
                .store(self.agc.gain_db.to_bits(), Ordering::Relaxed);

            idx += FRAME;
        }
        if idx > 0 {
            self.pending.drain(..idx);
        }
        if !self.out48.is_empty() {
            self.output.push_48k(&self.out48);
            if let Some(m) = self.monitor.as_mut() {
                m.push_48k(&self.out48);
            }
        }
    }

    fn pull_output(&mut self, out: &mut [f32], monitor: bool, shared: &Shared) {
        if monitor {
            match self.monitor.as_mut() {
                Some(m) => m.pull(out),
                None => out.fill(0.0),
            }
        } else {
            self.output.pull(out);
        }
        let total = self.output.underruns + self.monitor.as_ref().map_or(0, |m| m.underruns);
        shared.underruns.store(total, Ordering::Relaxed);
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
// Engine (cpal thread)
// ---------------------------------------------------------------------------

/// Devices used by a running engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub mic: String,
    /// Main destination of the processed audio.
    pub output: String,
    /// True when `output` is a virtual cable: never fall back to another device.
    pub to_calls: bool,
    /// Optional separate local monitoring output.
    pub monitor: Option<String>,
}

/// Handle to a running real-time denoising pipeline.
pub struct NoiseEngine {
    shared: Arc<Shared>,
    stop: Option<Sender<()>>,
    join: Option<JoinHandle<()>>,
    route: Route,
}

impl NoiseEngine {
    /// Start capturing from `route.mic` and playing the processed signal to the
    /// route's outputs.
    pub fn start(route: Route, noise_level: u8, bypass: bool, auto_gain: bool) -> Result<Self, String> {
        let shared = Arc::new(Shared::new(noise_level));
        shared.bypass.store(bypass, Ordering::Relaxed);
        shared.auto_gain.store(auto_gain, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let shared_thread = shared.clone();
        let route_thread = route.clone();
        let join = std::thread::Builder::new()
            .name("cv-noise-engine".into())
            .spawn(move || engine_thread(shared_thread, route_thread, ready_tx, rx))
            .map_err(|e| format!("Impossible de démarrer le thread audio : {e}"))?;

        match ready_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(())) => Ok(Self {
                shared,
                stop: Some(tx),
                join: Some(join),
                route,
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = tx.send(());
                Err("Le moteur audio n'a pas démarré à temps".into())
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

    pub fn route(&self) -> &Route {
        &self.route
    }

    /// Update the wet/dry mix from the intensity slider (40..=100).
    pub fn set_intensity(&self, noise_level: u8) {
        self.shared.set_wet(wet_from_level(noise_level));
    }

    /// Bypass keeps the pipeline alive but passes the dry microphone through.
    pub fn set_bypass(&self, bypass: bool) {
        self.shared.bypass.store(bypass, Ordering::Relaxed);
    }

    /// Enable or disable the VAD-driven automatic gain.
    pub fn set_auto_gain(&self, on: bool) {
        self.shared.auto_gain.store(on, Ordering::Relaxed);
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

fn find_named(host: &cpal::Host, input: bool, name: &str) -> Option<cpal::Device> {
    let want = name.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    let mut partial = None;
    for (dev_name, d) in crate::audio::list_devices(host, input) {
        let dev_name = dev_name.trim().to_lowercase();
        if dev_name == want {
            return Some(d);
        }
        if partial.is_none() && (dev_name.contains(&want) || want.contains(&dev_name)) {
            partial = Some(d);
        }
    }
    partial
}

fn engine_thread(
    shared: Arc<Shared>,
    route: Route,
    ready: mpsc::SyncSender<Result<(), String>>,
    stop_rx: Receiver<()>,
) {
    let result = run_engine(&shared, &route, &ready, &stop_rx);
    if let Err(e) = result {
        let _ = ready.send(Err(e));
    }
    shared.alive.store(false, Ordering::Relaxed);
}

fn open_output(host: &cpal::Host, name: &str, strict: bool) -> Result<cpal::Device, String> {
    if strict {
        let found = crate::audio::list_devices(host, false)
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d);
        return found.ok_or_else(|| format!("Câble audio virtuel introuvable : {name}"));
    }
    find_named(host, false, name)
        .or_else(|| host.default_output_device())
        .ok_or_else(|| "Aucun haut-parleur détecté".to_string())
}

fn run_engine(
    shared: &Arc<Shared>,
    route: &Route,
    ready: &mpsc::SyncSender<Result<(), String>>,
    stop_rx: &Receiver<()>,
) -> Result<(), String> {
    let host = cpal::default_host();

    let in_dev = find_named(&host, true, &route.mic)
        .or_else(|| host.default_input_device())
        .ok_or_else(|| "Aucun microphone détecté".to_string())?;
    let out_dev = open_output(&host, &route.output, route.to_calls)?;

    let in_cfg = in_dev
        .default_input_config()
        .map_err(|e| format!("Configuration du microphone indisponible : {e}"))?;
    let out_cfg = out_dev
        .default_output_config()
        .map_err(|e| format!("Configuration de la sortie audio indisponible : {e}"))?;
    let mut core = DenoiseCore::new(in_cfg.sample_rate().0, out_cfg.sample_rate().0);

    let monitor = match route.monitor.as_deref() {
        Some(name) => {
            let dev = open_output(&host, name, false)?;
            let cfg = dev
                .default_output_config()
                .map_err(|e| format!("Configuration de l'écoute locale indisponible : {e}"))?;
            core.monitor = Some(OutputQueue::new(cfg.sample_rate().0));
            Some((dev, cfg))
        }
        None => None,
    };
    let core = Arc::new(Mutex::new(core));

    let in_stream = build_input_stream(&in_dev, &in_cfg, core.clone(), shared.clone())?;
    let out_stream = build_output_stream(&out_dev, &out_cfg, core.clone(), shared.clone(), false)?;
    let mon_stream = match &monitor {
        Some((dev, cfg)) => Some(build_output_stream(dev, cfg, core.clone(), shared.clone(), true)?),
        None => None,
    };

    in_stream
        .play()
        .map_err(|e| format!("Flux microphone : {e}"))?;
    out_stream
        .play()
        .map_err(|e| format!("Flux de sortie audio : {e}"))?;
    if let Some(s) = &mon_stream {
        s.play().map_err(|e| format!("Flux d'écoute locale : {e}"))?;
    }

    shared.alive.store(true, Ordering::Relaxed);
    let _ = ready.send(Ok(()));

    // Hold the streams alive until the UI asks to stop.
    let _ = stop_rx.recv();
    drop(mon_stream);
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
        other => return Err(format!("Format d'échantillonnage micro non pris en charge : {other:?}")),
    };
    res.map_err(|e| format!("Impossible d'ouvrir le microphone : {e}"))
}

fn input_stream_for<T>(
    device: &cpal::Device,
    cfg: &StreamConfig,
    channels: usize,
    core: Arc<Mutex<DenoiseCore>>,
    shared: Arc<Shared>,
    err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + ToMono + Send + 'static,
{
    let mut mono: Vec<f32> = Vec::with_capacity(4096);
    device.build_input_stream(
        cfg,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            if data.is_empty() {
                return;
            }
            mono.clear();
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
    monitor: bool,
) -> Result<cpal::Stream, String> {
    let stream_cfg: StreamConfig = cfg.config();
    let channels = (cfg.channels() as usize).max(1);
    let err_shared = shared.clone();
    let err_fn = move |_e: cpal::StreamError| {
        err_shared.alive.store(false, Ordering::Relaxed);
    };
    let sink = Sink { core, shared, monitor };
    let res = match cfg.sample_format() {
        SampleFormat::F32 => output_stream_for::<f32>(device, &stream_cfg, channels, sink, err_fn),
        SampleFormat::I16 => output_stream_for::<i16>(device, &stream_cfg, channels, sink, err_fn),
        SampleFormat::U16 => output_stream_for::<u16>(device, &stream_cfg, channels, sink, err_fn),
        SampleFormat::I32 => output_stream_for::<i32>(device, &stream_cfg, channels, sink, err_fn),
        other => return Err(format!("Format d'échantillonnage de sortie non pris en charge : {other:?}")),
    };
    res.map_err(|e| format!("Impossible d'ouvrir la sortie audio : {e}"))
}

struct Sink {
    core: Arc<Mutex<DenoiseCore>>,
    shared: Arc<Shared>,
    monitor: bool,
}

fn output_stream_for<T>(
    device: &cpal::Device,
    cfg: &StreamConfig,
    channels: usize,
    sink: Sink,
    err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + FromMono + Send + 'static,
{
    let mut mono: Vec<f32> = Vec::with_capacity(4096);
    device.build_output_stream(
        cfg,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let frames = data.len() / channels;
            if frames == 0 {
                return;
            }
            mono.clear();
            mono.resize(frames, 0.0);
            if let Ok(mut c) = sink.core.lock() {
                c.pull_output(&mut mono, sink.monitor, &sink.shared);
            }
            for (frame, s) in data.chunks_mut(channels).zip(mono.iter()) {
                frame.fill(T::from_mono(*s));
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
    /// Automatic gain reached at the end of the take, in dB.
    pub gain_db: f32,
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
        let named = find_named(&host, true, mic_name);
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

/// Run the real-time chain offline over a recorded take: RNNoise, aligned mix,
/// optional automatic gain and lookahead limiter. Returns the processed samples at
/// the same sample rate plus measured stats.
pub fn analyze_take(raw: &[f32], sample_rate: u32, noise_level: u8, auto_gain: bool) -> TakeAnalysis {
    let rate = sample_rate.max(8_000);
    let shared = Shared::new(noise_level);
    shared.auto_gain.store(auto_gain, Ordering::Relaxed);
    let mut core = DenoiseCore::new(rate, rate);
    core.output.offline = true;

    let mut denoised: Vec<f32> = Vec::with_capacity(raw.len() + FRAME * 2);
    for chunk in raw.chunks(4_800) {
        core.process_input(chunk, &shared);
        denoised.extend(core.output.fifo.drain(..));
    }
    // Flush the chain's latency and trim it so the result lines up with the input.
    let latency48 = FRAME + core.limiter.len;
    let latency = (latency48 as u64 * rate as u64 / RN_RATE as u64) as usize;
    let flush = vec![0.0f32; latency + (rate as usize / 50)];
    let (total_in, total_mix, vad_sum, frames) =
        (core.total_in, core.total_mix, core.vad_sum, core.frames_done.saturating_sub(1));
    let gain_db = core.agc.gain_db;
    core.process_input(&flush, &shared);
    denoised.extend(core.output.fifo.drain(..));
    denoised.drain(..latency.min(denoised.len()));
    denoised.truncate(raw.len());

    let count = (frames.max(1) as usize * FRAME) as f64;
    let removed_pct = if total_in > 1e-12 {
        (((1.0 - total_mix / total_in).clamp(0.0, 1.0)) * 100.0) as f32
    } else {
        0.0
    };
    TakeAnalysis {
        out_rms: rms(&denoised),
        denoised,
        sample_rate: rate,
        duration_secs: raw.len() as f32 / rate as f32,
        removed_pct,
        vad: (vad_sum / frames.max(1) as f64) as f32,
        in_rms: (total_in / count).sqrt() as f32,
        gain_db,
    }
}

/// Playback of a recorded take through the selected speaker.
pub struct Playback {
    alive: Arc<AtomicBool>,
    stop: Option<Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl Playback {
    pub fn start(samples: &[f32], sample_rate: u32, spk_name: &str) -> Result<Self, String> {
        let data: Vec<f32> = samples.to_vec();
        let alive = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let spk = spk_name.to_string();
        let alive_thread = alive.clone();
        let join = std::thread::Builder::new()
            .name("cv-bench-player".into())
            .spawn(move || {
                if let Err(e) = run_player(data, sample_rate, &spk, &ready_tx, &rx, &alive_thread) {
                    let _ = ready_tx.send(Err(e));
                }
                alive_thread.store(false, Ordering::Relaxed);
            })
            .map_err(|e| format!("Impossible de démarrer le thread de lecture : {e}"))?;

        match ready_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(())) => Ok(Self {
                alive,
                stop: Some(tx),
                join: Some(join),
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = tx.send(());
                Err("La lecture n'a pas démarré à temps".into())
            }
        }
    }

    pub fn is_playing(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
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
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        if self.join.is_some() {
            self.shutdown();
        }
    }
}

fn run_player(
    data: Vec<f32>,
    sample_rate: u32,
    spk_name: &str,
    ready: &mpsc::SyncSender<Result<(), String>>,
    stop_rx: &Receiver<()>,
    alive: &Arc<AtomicBool>,
) -> Result<(), String> {
    let host = cpal::default_host();
    let dev = open_output(&host, spk_name, false)?;
    let cfg = dev
        .default_output_config()
        .map_err(|e| format!("Configuration du haut-parleur indisponible : {e}"))?;
    let out_rate = cfg.sample_rate().0;
    let channels = (cfg.channels() as usize).max(1);
    let mut rs = LinearResampler::new(sample_rate.max(8_000), out_rate);
    let mut limiter = Limiter::new(out_rate);
    let resampled = rs.process(&data);
    let lag = limiter.len;
    let play: Vec<f32> = resampled
        .iter()
        .copied()
        .chain(std::iter::repeat_n(0.0, lag))
        .map(|s| limiter.process(s))
        .skip(lag)
        .collect();
    let play = Arc::new(play);
    let total = play.len();
    let cursor = Arc::new(AtomicUsize::new(0));
    let stream_cfg: StreamConfig = cfg.config();
    let err_alive = alive.clone();
    let err_fn = move |_e: cpal::StreamError| {
        err_alive.store(false, Ordering::Relaxed);
    };
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => build_play_stream::<f32>(&dev, &stream_cfg, channels, play, cursor.clone(), err_fn),
        SampleFormat::I16 => build_play_stream::<i16>(&dev, &stream_cfg, channels, play, cursor.clone(), err_fn),
        SampleFormat::U16 => build_play_stream::<u16>(&dev, &stream_cfg, channels, play, cursor.clone(), err_fn),
        SampleFormat::I32 => build_play_stream::<i32>(&dev, &stream_cfg, channels, play, cursor.clone(), err_fn),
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
    err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + FromMono + Send + 'static,
{
    device.build_output_stream(
        cfg,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
            for frame in out.chunks_mut(channels) {
                let idx = cursor.fetch_add(1, Ordering::Relaxed);
                let s = play.get(idx).copied().unwrap_or(0.0);
                frame.fill(T::from_mono(s));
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
        for w in out.windows(2) {
            assert!(w[1] >= w[0] - 1e-6);
        }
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

    /// Harmonic, syllable-modulated signal that RNNoise lets through.
    fn voice_like(n: usize, amp: f32) -> Vec<f32> {
        let mut phase = 0.0f32;
        (0..n)
            .map(|i| {
                let t = i as f32 / RN_RATE as f32;
                let f0 = 140.0 + 25.0 * (t * 1.7).sin();
                phase += std::f32::consts::TAU * f0 / RN_RATE as f32;
                let mut s = 0.0;
                for h in 1..=12 {
                    let hf = h as f32;
                    let formant = 1.0 + 2.0 * (-((hf * f0 - 700.0) / 300.0).powi(2)).exp();
                    s += (phase * hf).sin() * formant / hf;
                }
                let env = 0.55 + 0.45 * (t * std::f32::consts::TAU * 4.0).sin();
                s * env * amp * 0.5
            })
            .collect()
    }

    fn run_offline(input: &[f32], shared: &Shared) -> Vec<f32> {
        let mut core = DenoiseCore::new(RN_RATE, RN_RATE);
        core.output.offline = true;
        for block in input.chunks(441) {
            core.process_input(block, shared);
        }
        core.output.fifo.drain(..).collect()
    }

    fn run_core_noise(level: u8, bypass: bool, seconds: f32) -> (NoiseStats, Vec<f32>) {
        let shared = Shared::new(level);
        shared.bypass.store(bypass, Ordering::Relaxed);
        let mut seed = 0x1234_5678u32;
        let total = (48_000.0 * seconds) as usize;
        let input: Vec<f32> = (0..total).map(|_| lcg_noise(&mut seed) * 0.05).collect();
        let out = run_offline(&input, &shared);
        (shared.snapshot(), out)
    }

    #[test]
    fn dry_and_wet_paths_are_aligned() {
        let input = voice_like(RN_RATE as usize * 2, 0.3);
        let dry_shared = Shared::new(100);
        dry_shared.bypass.store(true, Ordering::Relaxed);
        let dry = run_offline(&input, &dry_shared);
        let wet = run_offline(&input, &Shared::new(100));

        let start = RN_RATE as usize / 2;
        let len = RN_RATE as usize / 2;
        let corr = |lag: isize| -> f64 {
            let (mut xy, mut xx, mut yy) = (0f64, 0f64, 0f64);
            for i in start..start + len {
                let x = dry[i] as f64;
                let y = wet[(i as isize + lag) as usize] as f64;
                xy += x * y;
                xx += x * x;
                yy += y * y;
            }
            xy / (xx * yy).sqrt().max(1e-12)
        };
        let best = (-(FRAME as isize)..=FRAME as isize)
            .max_by(|a, b| corr(*a).partial_cmp(&corr(*b)).unwrap())
            .unwrap();
        // RNNoise's internal high-pass filter shifts the phase by a few samples only.
        assert!(best.abs() <= 8, "wet path lags dry path by {best} samples");
        assert!(corr(best) > 0.8, "correlation {}", corr(best));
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
        let zeros = vec![0.0f32; 4800];
        core.process_input(&zeros, &shared);
        let mut seed = 7u32;
        for _ in 0..200 {
            let block: Vec<f32> = (0..480).map(|_| lcg_noise(&mut seed) * 0.03).collect();
            core.process_input(&block, &shared);
        }
        let stats = shared.snapshot();
        assert!(stats.vad < 0.5, "vad {} on noise-only input", stats.vad);
        assert!(stats.noise_removed > 20, "removed {}%", stats.noise_removed);
    }

    #[test]
    fn intensity_and_bypass_changes_are_ramped() {
        let shared = Shared::new(100);
        let mut core = DenoiseCore::new(RN_RATE, RN_RATE);
        let block = vec![0.01f32; FRAME];
        core.process_input(&block, &shared);
        assert_eq!(core.mix, 1.0);
        shared.bypass.store(true, Ordering::Relaxed);
        core.process_input(&block, &shared);
        assert!(core.mix > 0.4 && core.mix < 0.6, "mix after 10 ms {}", core.mix);
        core.process_input(&block, &shared);
        core.process_input(&block, &shared);
        assert_eq!(core.mix, 0.0);
        shared.bypass.store(false, Ordering::Relaxed);
        shared.set_wet(0.4);
        core.process_input(&block, &shared);
        assert!((core.mix - 0.4).abs() < 1e-6);
    }

    #[test]
    fn output_queue_prefills_caps_and_counts_underruns() {
        let mut q = OutputQueue::new(RN_RATE);
        let mut out = vec![1.0f32; FRAME];
        q.push_48k(&[0.5; FRAME]);
        q.pull(&mut out);
        assert!(out.iter().all(|s| *s == 0.0), "must wait for prefill");
        assert_eq!(q.underruns, 0);

        q.push_48k(&[0.5; FRAME * 2]);
        q.pull(&mut out);
        assert!(out.iter().all(|s| *s == 0.5));

        q.pull(&mut out);
        q.pull(&mut out);
        q.pull(&mut out);
        assert_eq!(q.underruns, 1);
        q.pull(&mut out);
        assert_eq!(q.underruns, 1, "refilling is not a new underrun");

        q.push_48k(&vec![0.5; RN_RATE as usize]);
        assert!(q.fifo.len() <= RN_RATE as usize / 10);
    }

    #[test]
    fn monitor_output_gets_the_same_processed_audio() {
        let shared = Shared::new(100);
        let mut core = DenoiseCore::new(RN_RATE, RN_RATE);
        core.monitor = Some(OutputQueue::new(RN_RATE));
        core.process_input(&voice_like(FRAME * 4, 0.2), &shared);
        let mut a = vec![0.0; FRAME];
        let mut b = vec![0.0; FRAME];
        core.pull_output(&mut a, false, &shared);
        core.pull_output(&mut b, true, &shared);
        assert_eq!(a, b);
        assert!(peak(&a) > 0.0);
    }

    #[test]
    fn auto_gain_follows_speech_and_holds_on_noise() {
        let mut agc = AutoGain::new();
        let quiet: Vec<f32> = (0..FRAME).map(|i| (i as f32 * 0.05).sin() * 0.014).collect();
        for _ in 0..100 {
            agc.process(&mut quiet.clone(), 0.1, true);
        }
        assert_eq!(agc.gain_db, 0.0, "noise must not raise the gain");

        for _ in 0..500 {
            agc.process(&mut quiet.clone(), 0.9, true);
        }
        let raised = agc.gain_db;
        assert!(raised > 15.0 && raised <= AGC_MAX_DB, "gain {raised}");
        let mut frame = quiet.clone();
        agc.process(&mut frame, 0.9, true);
        assert!((linear_to_db(rms(&frame)) - AGC_TARGET_DB).abs() < 1.0);

        for _ in 0..100 {
            agc.process(&mut vec![0.0; FRAME], 0.0, true);
        }
        assert!((agc.gain_db - raised).abs() < 0.1, "gain must hold outside speech");

        for _ in 0..100 {
            agc.process(&mut quiet.clone(), 0.9, false);
        }
        assert_eq!(agc.gain_db, 0.0);

        let mut loud = AutoGain::new();
        let hot: Vec<f32> = (0..FRAME).map(|i| (i as f32 * 0.05).sin() * 0.7).collect();
        for _ in 0..100 {
            loud.process(&mut hot.clone(), 0.9, true);
        }
        assert_eq!(loud.gain_db, AGC_MIN_DB);
    }

    #[test]
    fn limiter_is_transparent_below_ceiling_and_holds_peaks() {
        let mut lim = Limiter::new(RN_RATE);
        let l = lim.len;
        let input: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.03).sin() * 0.5).collect();
        let out: Vec<f32> = input.iter().map(|&s| lim.process(s)).collect();
        for i in l..input.len() {
            assert!((out[i] - input[i - l]).abs() < 1e-5);
        }

        let mut lim = Limiter::new(RN_RATE);
        let mut hot: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.03).sin() * 0.2).collect();
        for s in &mut hot[2400..2600] {
            *s *= 15.0;
        }
        let out: Vec<f32> = hot.iter().map(|&s| lim.process(s)).collect();
        assert!(peak(&out) <= LIMIT_CEILING);
        // Gain ramps down before the peak arrives.
        let before = 2400 + l - 10;
        assert!(out[before].abs() < hot[before - l].abs() * 0.5);
        // And recovers after the release time.
        let after = 2600 + l + 6000;
        assert!(out[after].abs() > hot[after - l].abs() * 0.5);
    }

    #[test]
    fn engine_output_stays_under_the_ceiling() {
        let shared = Shared::new(100);
        shared.bypass.store(true, Ordering::Relaxed);
        shared.auto_gain.store(true, Ordering::Relaxed);
        let out = run_offline(&voice_like(RN_RATE as usize, 1.0).iter().map(|s| s.clamp(-1.0, 1.0)).collect::<Vec<_>>(), &shared);
        assert!(peak(&out) <= LIMIT_CEILING);
    }

    /// Hardware probe: `cargo test probe_noise_engine -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn probe_noise_engine() {
        let outputs: Vec<String> = crate::audio::list_devices(&cpal::default_host(), false)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        let cable = crate::audio::virtual_cables(&outputs).into_iter().next();
        let route = Route {
            mic: String::new(),
            to_calls: cable.is_some(),
            output: cable.clone().unwrap_or_default(),
            monitor: None,
        };
        println!("route: {route:?}");
        match NoiseEngine::start(route, 90, false, true) {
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
        let take = analyze_take(&raw, 48_000, 100, false);
        assert_eq!(take.denoised.len(), raw.len());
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

    #[test]
    fn offline_analysis_uses_the_auto_gain_chain() {
        let raw = voice_like(RN_RATE as usize * 4, 0.03);
        let plain = analyze_take(&raw, RN_RATE, 100, false);
        let levelled = analyze_take(&raw, RN_RATE, 100, true);
        assert_eq!(plain.gain_db, 0.0);
        assert!(levelled.gain_db > 6.0, "gain {} vad {}", levelled.gain_db, levelled.vad);
        assert!(levelled.out_rms > plain.out_rms * 1.5);
        assert!((levelled.removed_pct - plain.removed_pct).abs() < 0.01);
        assert!(peak(&levelled.denoised) <= LIMIT_CEILING);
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
        let take = analyze_take(&audio.samples, audio.sample_rate, 90, true);
        println!(
            "offline rnnoise: removed {:.1}% vad {:.2} in_rms {:.4} out_rms {:.4} gain {:.1} dB",
            take.removed_pct, take.vad, take.in_rms, take.out_rms, take.gain_db
        );
        let pb = Playback::start(&take.denoised, take.sample_rate, "").expect("playback should start");
        assert!(pb.is_playing());
        std::thread::sleep(Duration::from_millis(300));
        pb.stop();
        println!("playback stopped cleanly");
    }

    #[test]
    fn offline_analysis_handles_resampled_input() {
        let mut seed = 0x1357_9BDFu32;
        let raw: Vec<f32> = (0..44_100).map(|_| lcg_noise(&mut seed) * 0.05).collect();
        let take = analyze_take(&raw, 44_100, 90, false);
        assert_eq!(take.sample_rate, 44_100);
        assert!(
            (take.denoised.len() as i32 - raw.len() as i32).abs() <= 8,
            "len {}",
            take.denoised.len()
        );
        assert!(take.removed_pct >= 25.0, "removed {}%", take.removed_pct);
    }
}
