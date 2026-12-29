//! Optional real microphone metering through the system audio host (cpal).
//! Device names are enumerated on a worker thread; the default input device is streamed
//! only to read a smoothed RMS level for the live waveform. Every failure degrades quietly
//! to the built-in simulated meter, so the app never depends on audio hardware.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

pub struct AudioMonitor {
    rms_bits: Arc<AtomicU32>,
    devices: Arc<Mutex<(Vec<String>, Vec<String>)>>,
    stop: Option<Sender<()>>,
    mic_started: bool,
}

impl AudioMonitor {
    pub fn start() -> Self {
        let rms_bits = Arc::new(AtomicU32::new(0));
        let devices = Arc::new(Mutex::new((Vec::new(), Vec::new())));
        let (tx, rx) = mpsc::channel::<()>();
        let rms_thread = rms_bits.clone();
        let dev_thread = devices.clone();
        let spawned = std::thread::Builder::new()
            .name("cv-audio-meter".into())
            .spawn(move || capture_thread(rms_thread, dev_thread, rx));
        Self {
            rms_bits,
            devices,
            stop: Some(tx),
            mic_started: spawned.is_ok(),
        }
    }

    /// Smoothed microphone RMS level in 0..=1 (0 when no real stream is available).
    pub fn mic_level(&self) -> f32 {
        f32::from_bits(self.rms_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    /// Real input/output device names discovered from the OS, if any.
    pub fn device_lists(&self) -> (Vec<String>, Vec<String>) {
        match self.devices.lock() {
            Ok(g) => (g.0.clone(), g.1.clone()),
            Err(_) => (Vec::new(), Vec::new()),
        }
    }

    #[allow(dead_code)]
    pub fn mic_thread_started(&self) -> bool {
        self.mic_started
    }
}

impl Drop for AudioMonitor {
    fn drop(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
    }
}

fn write_rms(rms: &Arc<AtomicU32>, mut sum: f32, count: usize) {
    if count == 0 {
        return;
    }
    sum /= count as f32;
    let level = sum.sqrt() * 7.0;
    if level.is_finite() {
        let prev = f32::from_bits(rms.load(Ordering::Relaxed));
        let smoothed = prev * 0.72 + level.clamp(0.0, 1.0) * 0.28;
        rms.store(smoothed.to_bits(), Ordering::Relaxed);
    }
}

fn capture_thread(rms: Arc<AtomicU32>, devices: Arc<Mutex<(Vec<String>, Vec<String>)>>, rx: Receiver<()>) {
    let host = cpal::default_host();

    let mut inputs: Vec<String> = Vec::new();
    if let Ok(list) = host.input_devices() {
        for dev in list {
            if let Ok(name) = dev.name() {
                if !name.trim().is_empty() && !inputs.iter().any(|n| n == &name) {
                    inputs.push(name);
                }
            }
        }
    }
    let mut outputs: Vec<String> = Vec::new();
    if let Ok(list) = host.output_devices() {
        for dev in list {
            if let Ok(name) = dev.name() {
                if !name.trim().is_empty() && !outputs.iter().any(|n| n == &name) {
                    outputs.push(name);
                }
            }
        }
    }
    if let Ok(mut g) = devices.lock() {
        g.0 = inputs;
        g.1 = outputs;
    }

    let Some(device) = host.default_input_device() else {
        return;
    };
    let Ok(default_cfg) = device.default_input_config() else {
        return;
    };
    let cfg: cpal::StreamConfig = default_cfg.config();
    let err_fn = |_e| {};

    let stream = match default_cfg.sample_format() {
        SampleFormat::F32 => {
            let r = rms.clone();
            device.build_input_stream(
                &cfg,
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    write_rms(&r, data.iter().map(|v| v * v).sum(), data.len());
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            let r = rms.clone();
            device.build_input_stream(
                &cfg,
                move |data: &[i16], _: &cpal::InputCallbackInfo| {
                    write_rms(
                        &r,
                        data.iter().map(|v| {
                            let f = *v as f32 / 32768.0;
                            f * f
                        }).sum(),
                        data.len(),
                    );
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let r = rms.clone();
            device.build_input_stream(
                &cfg,
                move |data: &[u16], _: &cpal::InputCallbackInfo| {
                    write_rms(
                        &r,
                        data.iter().map(|v| {
                            let f = (*v as f32 - 32768.0) / 32768.0;
                            f * f
                        }).sum(),
                        data.len(),
                    );
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I32 => {
            let r = rms.clone();
            device.build_input_stream(
                &cfg,
                move |data: &[i32], _: &cpal::InputCallbackInfo| {
                    write_rms(
                        &r,
                        data.iter().map(|v| {
                            let f = *v as f32 / 2147483648.0;
                            f * f
                        }).sum(),
                        data.len(),
                    );
                },
                err_fn,
                None,
            )
        }
        _ => return,
    };

    if let Ok(stream) = stream {
        if stream.play().is_ok() {
            // Keep the stream alive until the app asks the worker to stop.
            let _ = rx.recv();
            drop(stream);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Manual hardware probe: `cargo test probe_audio_devices -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn probe_audio_devices() {
        let monitor = AudioMonitor::start();
        std::thread::sleep(Duration::from_millis(1200));
        let (mics, spks) = monitor.device_lists();
        println!("mics: {mics:#?}");
        println!("speakers: {spks:#?}");
        println!("rms: {}", monitor.mic_level());
    }
}
