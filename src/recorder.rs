use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc,
};

use anyhow::{anyhow, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, Stream, StreamConfig,
};
use parking_lot::Mutex;
use tracing::{info, warn};

/// Captures audio from the default input device into a shared `Vec<f32>` buffer
/// at the device's native sample rate. Resampling to 16 kHz is the pipeline's job.
pub struct Recorder {
    stream: Option<Stream>,
    samples: Arc<Mutex<Vec<f32>>>,
    pub sample_rate: u32,
    pub channels: u16,
    is_recording: Arc<AtomicBool>,
    /// Latest RMS level scaled to 0..=1000. Read by the UI overlay to render
    /// the live audio meter. Written by the cpal callback on every batch.
    audio_level: Arc<AtomicU32>,
}

// SAFETY: cpal's `Stream` is marked !Send because of platform-specific raw
// handles (e.g. Windows COM pointers). The Recorder is now owned by a single
// worker thread for its entire lifetime; the `Send` impl just lets us move it
// into that thread once. We never share the Recorder across threads concurrently.
unsafe impl Send for Recorder {}

/// Compute RMS over the batch and write a smoothed level (0..=1000) into the
/// shared atomic. Called from the realtime audio thread, so it must be cheap.
fn update_level(level: &AtomicU32, sum_sq: f64, count: usize) {
    if count == 0 {
        return;
    }
    let rms = (sum_sq / count as f64).sqrt() as f32;
    // Boost so quiet speech reads as a meaningful level. Cap at 1.0.
    let amplified = (rms * 4.0).min(1.0);
    let new = (amplified * 1000.0) as u32;
    // Smooth toward the new value: 30% new + 70% prev. Reads/writes use
    // Relaxed because we don't synchronize anything else with this number.
    let prev = level.load(Ordering::Relaxed);
    let smoothed = (new * 3 + prev * 7) / 10;
    level.store(smoothed, Ordering::Relaxed);
}

impl Recorder {
    pub fn new(audio_level: Arc<AtomicU32>) -> Result<Self> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| anyhow!("no default input device found"))?;

        let config = device
            .default_input_config()
            .context("failed to query default input config")?;

        info!(
            device = ?device.name().unwrap_or_else(|_| "<unknown>".to_string()),
            sample_rate = config.sample_rate().0,
            channels = config.channels(),
            sample_format = ?config.sample_format(),
            "audio input device ready"
        );

        Ok(Self {
            stream: None,
            samples: Arc::new(Mutex::new(Vec::new())),
            sample_rate: config.sample_rate().0,
            channels: config.channels(),
            is_recording: Arc::new(AtomicBool::new(false)),
            audio_level,
        })
    }

    /// Begin capturing. Discards any previously buffered samples.
    pub fn start(&mut self) -> Result<()> {
        if self.is_recording.load(Ordering::SeqCst) {
            return Ok(());
        }

        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| anyhow!("no default input device found"))?;
        let supported = device
            .default_input_config()
            .context("failed to query default input config")?;

        // Refresh in case the user switched mic since construction.
        self.sample_rate = supported.sample_rate().0;
        self.channels = supported.channels();
        self.samples.lock().clear();

        let config: StreamConfig = supported.config();
        let samples = Arc::clone(&self.samples);
        let channels = self.channels as usize;
        let level_f32 = Arc::clone(&self.audio_level);
        let level_i16 = Arc::clone(&self.audio_level);
        let level_u16 = Arc::clone(&self.audio_level);
        let err_fn = |e| warn!(error = %e, "audio stream error");

        let stream = match supported.sample_format() {
            SampleFormat::F32 => device.build_input_stream(
                &config,
                move |data: &[f32], _| {
                    let mut buf = samples.lock();
                    let mut sum_sq = 0.0f64;
                    let mut count = 0usize;
                    if channels == 1 {
                        for &s in data {
                            sum_sq += (s as f64) * (s as f64);
                        }
                        count = data.len();
                        buf.extend_from_slice(data);
                    } else {
                        // Downmix to mono by averaging.
                        for frame in data.chunks_exact(channels) {
                            let sum: f32 = frame.iter().sum();
                            let mono = sum / channels as f32;
                            sum_sq += (mono as f64) * (mono as f64);
                            count += 1;
                            buf.push(mono);
                        }
                    }
                    update_level(&level_f32, sum_sq, count);
                },
                err_fn,
                None,
            ),
            SampleFormat::I16 => device.build_input_stream(
                &config,
                move |data: &[i16], _| {
                    let mut buf = samples.lock();
                    let mut sum_sq = 0.0f64;
                    let mut count = 0usize;
                    if channels == 1 {
                        for &s in data {
                            let f = s as f32 / i16::MAX as f32;
                            sum_sq += (f as f64) * (f as f64);
                            buf.push(f);
                        }
                        count = data.len();
                    } else {
                        for frame in data.chunks_exact(channels) {
                            let sum: f32 = frame.iter().map(|s| *s as f32).sum();
                            let mono = sum / (channels as f32 * i16::MAX as f32);
                            sum_sq += (mono as f64) * (mono as f64);
                            count += 1;
                            buf.push(mono);
                        }
                    }
                    update_level(&level_i16, sum_sq, count);
                },
                err_fn,
                None,
            ),
            SampleFormat::U16 => device.build_input_stream(
                &config,
                move |data: &[u16], _| {
                    let mut buf = samples.lock();
                    let mut sum_sq = 0.0f64;
                    let mut count = 0usize;
                    if channels == 1 {
                        for &s in data {
                            let f = (s as f32 - 32768.0) / 32768.0;
                            sum_sq += (f as f64) * (f as f64);
                            buf.push(f);
                        }
                        count = data.len();
                    } else {
                        for frame in data.chunks_exact(channels) {
                            let sum: f32 = frame.iter().map(|s| *s as f32 - 32768.0).sum();
                            let mono = sum / (channels as f32 * 32768.0);
                            sum_sq += (mono as f64) * (mono as f64);
                            count += 1;
                            buf.push(mono);
                        }
                    }
                    update_level(&level_u16, sum_sq, count);
                },
                err_fn,
                None,
            ),
            other => return Err(anyhow!("unsupported sample format: {:?}", other)),
        }
        .context("failed to build input stream")?;

        stream.play().context("failed to start input stream")?;
        self.stream = Some(stream);
        self.is_recording.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Stop capturing and return the buffered mono samples at the device sample rate.
    pub fn stop(&mut self) -> Vec<f32> {
        self.is_recording.store(false, Ordering::SeqCst);
        // Dropping the stream stops capture.
        self.stream.take();
        // Reset the live level so the meter doesn't freeze on its last value.
        self.audio_level.store(0, Ordering::Relaxed);
        std::mem::take(&mut *self.samples.lock())
    }

    /// Snapshot of current buffer length in samples (mono). Useful for UI feedback.
    pub fn samples_buffered(&self) -> usize {
        self.samples.lock().len()
    }

    /// Copy the most recent `len` samples without consuming them. Used by the
    /// VAD watcher to peek at the trailing window during recording.
    pub fn peek_tail(&self, len: usize) -> Vec<f32> {
        let buf = self.samples.lock();
        let start = buf.len().saturating_sub(len);
        buf[start..].to_vec()
    }

    pub fn is_recording(&self) -> bool {
        self.is_recording.load(Ordering::SeqCst)
    }
}
