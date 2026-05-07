//! CLI smoke test: transcribe a single WAV file using the configured model.
//!
//! Usage: `cargo run --release --example transcribe -- path\to\audio.wav`
//!
//! Confirms that the model loads, the (optional) GPU backend initializes, and
//! end-to-end inference works before wiring the tray app.

use std::{env, path::PathBuf, time::Instant};

use anyhow::{anyhow, Context, Result};
use wisp_rs::{
    config::Config,
    engine::{Engine, WhisperEngine},
    pipeline::{resample_to_16k, trim_silence, WHISPER_SAMPLE_RATE},
};

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let wav_path = env::args()
        .nth(1)
        .ok_or_else(|| anyhow!("usage: transcribe <path-to-wav>"))?;
    let wav_path = PathBuf::from(wav_path);
    if !wav_path.exists() {
        return Err(anyhow!("file not found: {}", wav_path.display()));
    }

    let config = Config::load_or_default()?;
    let model_path = config.resolved_model_path();
    if !model_path.exists() {
        return Err(anyhow!(
            "model not found at {}. Run scripts/download-model.ps1 first.",
            model_path.display()
        ));
    }

    println!("Loading model: {}", model_path.display());
    let language = match config.language.as_str() {
        "auto" | "" => None,
        other => Some(other.to_string()),
    };
    let mut engine = WhisperEngine::load(&model_path, language)?;

    println!("Reading WAV: {}", wav_path.display());
    let (samples, sr) = read_wav_mono_f32(&wav_path)?;
    println!(
        "  {} samples at {} Hz ({:.2} s)",
        samples.len(),
        sr,
        samples.len() as f32 / sr as f32
    );

    let resampled = if sr == WHISPER_SAMPLE_RATE {
        samples
    } else {
        println!("Resampling to {} Hz...", WHISPER_SAMPLE_RATE);
        resample_to_16k(&samples, sr)?
    };
    let trimmed = trim_silence(&resampled);
    println!(
        "  {} samples after silence trim ({:.2} s)",
        trimmed.len(),
        trimmed.len() as f32 / WHISPER_SAMPLE_RATE as f32
    );

    println!("Transcribing...");
    let t0 = Instant::now();
    let text = engine.transcribe(&trimmed)?;
    let elapsed = t0.elapsed();

    println!("\n--- Transcript ({} ms) ---", elapsed.as_millis());
    println!("{text}");
    println!("--- end ---");

    Ok(())
}

fn read_wav_mono_f32(path: &std::path::Path) -> Result<(Vec<f32>, u32)> {
    let mut reader = hound::WavReader::open(path)
        .with_context(|| format!("failed to open {}", path.display()))?;
    let spec = reader.spec();
    let sr = spec.sample_rate;
    let channels = spec.channels as usize;

    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<f32>, _>>()
            .context("failed to read float samples")?,
        hound::SampleFormat::Int => match spec.bits_per_sample {
            16 => reader
                .samples::<i16>()
                .map(|s| s.map(|v| v as f32 / i16::MAX as f32))
                .collect::<Result<Vec<f32>, _>>()
                .context("failed to read i16 samples")?,
            32 => reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / i32::MAX as f32))
                .collect::<Result<Vec<f32>, _>>()
                .context("failed to read i32 samples")?,
            other => return Err(anyhow!("unsupported bit depth: {}", other)),
        },
    };

    let mono = if channels == 1 {
        raw
    } else {
        raw.chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect()
    };

    Ok((mono, sr))
}
