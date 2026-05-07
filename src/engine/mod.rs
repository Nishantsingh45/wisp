use anyhow::Result;

pub mod whisper;

pub use whisper::WhisperEngine;

/// Speech-to-text backend abstraction. Lets us plug in alternative engines
/// (e.g. NVIDIA Parakeet via sherpa-onnx) without rewriting the pipeline.
pub trait Engine: Send {
    /// Transcribe a buffer of 16 kHz mono f32 PCM samples in [-1.0, 1.0].
    fn transcribe(&mut self, samples_16k_mono: &[f32]) -> Result<String>;
}
