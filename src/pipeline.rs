use anyhow::{Context, Result};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use tracing::debug;
use webrtc_vad::{SampleRate, Vad, VadMode};

pub const WHISPER_SAMPLE_RATE: u32 = 16_000;

/// Resample mono f32 PCM from `input_rate` to 16 kHz, which is what whisper expects.
pub fn resample_to_16k(samples: &[f32], input_rate: u32) -> Result<Vec<f32>> {
    if input_rate == WHISPER_SAMPLE_RATE {
        return Ok(samples.to_vec());
    }
    if samples.is_empty() {
        return Ok(Vec::new());
    }

    let params = SincInterpolationParameters {
        sinc_len: 256,
        f_cutoff: 0.95,
        interpolation: SincInterpolationType::Linear,
        oversampling_factor: 256,
        window: WindowFunction::BlackmanHarris2,
    };

    let chunk_size = 1024;
    let ratio = WHISPER_SAMPLE_RATE as f64 / input_rate as f64;
    let mut resampler =
        SincFixedIn::<f32>::new(ratio, 2.0, params, chunk_size, 1)
            .context("failed to construct resampler")?;

    let mut out = Vec::with_capacity((samples.len() as f64 * ratio).ceil() as usize);
    let mut pos = 0;

    // Feed full chunks.
    while pos + chunk_size <= samples.len() {
        let chunk = &samples[pos..pos + chunk_size];
        let waves_in = vec![chunk.to_vec()];
        let waves_out = resampler
            .process(&waves_in, None)
            .context("resampler::process failed")?;
        out.extend_from_slice(&waves_out[0]);
        pos += chunk_size;
    }

    // Pad and process the tail so we don't lose trailing audio.
    if pos < samples.len() {
        let mut tail = samples[pos..].to_vec();
        tail.resize(chunk_size, 0.0);
        let waves_in = vec![tail];
        let waves_out = resampler
            .process(&waves_in, None)
            .context("resampler::process failed (tail)")?;
        out.extend_from_slice(&waves_out[0]);
    }

    Ok(out)
}

/// Detect whether a 16 kHz mono buffer ends with at least `silence_ms` of silence.
/// Used to auto-stop recording when the user pauses talking.
pub fn trailing_silence_ms(samples_16k_mono: &[f32]) -> Result<u32> {
    if samples_16k_mono.is_empty() {
        return Ok(0);
    }

    // webrtc-vad needs i16 PCM in 10/20/30 ms frames at 16 kHz.
    // 30 ms @ 16 kHz = 480 samples per frame.
    const FRAME_LEN: usize = 480;

    let mut vad = Vad::new_with_rate_and_mode(SampleRate::Rate16kHz, VadMode::Aggressive);

    // Walk frames from end -> start, count contiguous silent frames.
    let total_frames = samples_16k_mono.len() / FRAME_LEN;
    let mut silent_frames = 0u32;

    for frame_idx in (0..total_frames).rev() {
        let start = frame_idx * FRAME_LEN;
        let end = start + FRAME_LEN;
        let frame_f32 = &samples_16k_mono[start..end];
        let mut frame_i16 = [0i16; FRAME_LEN];
        for (i, s) in frame_f32.iter().enumerate() {
            let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i32;
            frame_i16[i] = v.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        }
        match vad.is_voice_segment(&frame_i16) {
            Ok(true) => break,
            Ok(false) => silent_frames += 1,
            Err(_) => break, // Treat VAD errors as "not silent" to be safe.
        }
    }

    // Each frame is 30 ms.
    Ok(silent_frames * 30)
}

/// Trim leading and trailing silence from a 16 kHz mono buffer. Reduces wasted
/// inference time on quiet padding without removing real speech.
pub fn trim_silence(samples_16k_mono: &[f32]) -> Vec<f32> {
    const FRAME_LEN: usize = 480;
    const PADDING_FRAMES: usize = 5; // keep 150 ms on each side so we don't clip first/last word

    let mut vad = Vad::new_with_rate_and_mode(SampleRate::Rate16kHz, VadMode::Quality);
    let total_frames = samples_16k_mono.len() / FRAME_LEN;
    if total_frames == 0 {
        return samples_16k_mono.to_vec();
    }

    let mut first_voice = None;
    let mut last_voice = None;
    let mut frame_i16 = [0i16; FRAME_LEN];

    for frame_idx in 0..total_frames {
        let start = frame_idx * FRAME_LEN;
        for (i, s) in samples_16k_mono[start..start + FRAME_LEN].iter().enumerate() {
            let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i32;
            frame_i16[i] = v.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        }
        if let Ok(true) = vad.is_voice_segment(&frame_i16) {
            if first_voice.is_none() {
                first_voice = Some(frame_idx);
            }
            last_voice = Some(frame_idx);
        }
    }

    match (first_voice, last_voice) {
        (Some(start_f), Some(end_f)) => {
            let start = start_f.saturating_sub(PADDING_FRAMES) * FRAME_LEN;
            let end = ((end_f + 1 + PADDING_FRAMES).min(total_frames)) * FRAME_LEN;
            debug!(
                input_len = samples_16k_mono.len(),
                output_len = end - start,
                "trimmed silence"
            );
            samples_16k_mono[start..end].to_vec()
        }
        _ => samples_16k_mono.to_vec(),
    }
}
