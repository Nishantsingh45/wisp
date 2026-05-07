use std::path::Path;

use anyhow::{Context, Result};
use tracing::info;
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
};

use super::Engine;

/// Compile-time tag for which acceleration backend was selected. Logged at
/// startup so we can confirm in the field which path is actually running.
/// Multiple features at once is a build-time misconfiguration — we report
/// whichever the current cfg resolves to.
const BACKEND_TAG: &str = if cfg!(feature = "intel-sycl") {
    "intel-sycl (oneAPI)"
} else if cfg!(feature = "cuda") {
    "cuda (NVIDIA)"
} else if cfg!(feature = "vulkan") {
    "vulkan (generic GPU)"
} else {
    "cpu"
};

pub struct WhisperEngine {
    _ctx: WhisperContext,
    state: WhisperState,
    language: Option<String>,
    n_threads: i32,
}

impl WhisperEngine {
    pub fn load(model_path: &Path, language: Option<String>) -> Result<Self> {
        info!(
            model = %model_path.display(),
            backend = BACKEND_TAG,
            "loading whisper model"
        );

        let mut params = WhisperContextParameters::default();
        // Use GPU if compiled with `vulkan`/`cuda`/`intel-sycl` features and a
        // device is available. whisper.cpp falls back to CPU silently if no
        // device is found, which makes the BACKEND_TAG above a build-time hint,
        // not a runtime guarantee — check the inference timing in the logs to
        // confirm the offload is actually happening.
        params.use_gpu(true);
        // Flash attention is OFF: it requires matrix-core hardware (NVIDIA tensor
        // cores, modern AMD CDNA) to be a speedup. On Intel integrated GPUs and
        // older discrete cards without matrix cores, the flash-attn kernel is
        // slower than the default attention path — observed ~5× regression on
        // Intel Arc (Xe-LPG) iGPU. Re-enable per-device after benchmarking.

        let ctx = WhisperContext::new_with_params(
            model_path
                .to_str()
                .context("model path contains invalid UTF-8")?,
            params,
        )
        .context("failed to load whisper model")?;

        let state = ctx
            .create_state()
            .context("failed to create whisper state")?;

        let n_threads = std::thread::available_parallelism()
            .map(|n| n.get().min(8) as i32)
            .unwrap_or(4);

        info!(n_threads, "whisper model loaded");

        Ok(Self {
            _ctx: ctx,
            state,
            language,
            n_threads,
        })
    }
}

impl Engine for WhisperEngine {
    fn transcribe(&mut self, samples_16k_mono: &[f32]) -> Result<String> {
        if samples_16k_mono.is_empty() {
            return Ok(String::new());
        }

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(self.n_threads);
        params.set_translate(false);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_suppress_blank(true);
        params.set_suppress_nst(true);
        // Each utterance is independent — don't carry decoder context from the
        // previous transcription, so cold/warm timing is identical.
        params.set_no_context(true);

        // Default to "auto" so whisper auto-detects the spoken language.
        // If we don't set this, whisper.cpp defaults to English-only.
        let lang = self.language.as_deref().unwrap_or("auto");
        params.set_language(Some(lang));

        self.state
            .full(params, samples_16k_mono)
            .context("whisper full() failed")?;

        let n_segments = self.state.full_n_segments();

        let mut text = String::new();
        for i in 0..n_segments {
            let seg = self
                .state
                .get_segment(i)
                .context("segment index out of range")?;
            let seg_text = seg.to_str().context("failed to decode segment text")?;
            text.push_str(seg_text);
        }

        Ok(text.trim().to_string())
    }
}
