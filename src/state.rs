use std::time::Instant;

use anyhow::Result;
use tracing::info;

use crate::config::Config;
use crate::engine::{Engine, WhisperEngine};

/// Holds the (lazily loaded) inference engine plus housekeeping state.
pub struct AppState {
    pub config: Config,
    engine: Option<Box<dyn Engine>>,
    last_used: Option<Instant>,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            engine: None,
            last_used: None,
        }
    }

    /// Load the model on demand. Cheap if already loaded.
    pub fn ensure_engine(&mut self) -> Result<&mut dyn Engine> {
        if self.engine.is_none() {
            let model_path = self.config.resolved_model_path();
            let language = match self.config.language.as_str() {
                "auto" | "" => None,
                other => Some(other.to_string()),
            };
            let engine = WhisperEngine::load(&model_path, language)?;
            self.engine = Some(Box::new(engine));
        }
        self.last_used = Some(Instant::now());
        Ok(self.engine.as_deref_mut().unwrap())
    }

    /// Warm up the GPU shader cache by running a tiny inference on silence.
    /// This pays the per-process Vulkan shader-compile cost up front so the
    /// user's first real dictation runs at steady-state speed instead of cold.
    pub fn warmup(&mut self) -> Result<()> {
        let engine = self.ensure_engine()?;
        // 1 second of silence at 16 kHz mono = 16 000 zero samples.
        let zeros = vec![0.0f32; 16_000];
        let _ = engine.transcribe(&zeros)?;
        Ok(())
    }

    /// Drop the model if it has been idle longer than `idle_evict_secs`.
    /// Returns `true` if the model was unloaded. Activity is tracked via
    /// `ensure_engine` (which updates `last_used` on every transcription).
    pub fn evict_if_idle(&mut self) -> bool {
        let secs = self.config.idle_evict_secs;
        if secs == 0 {
            return false;
        }
        if let Some(last) = self.last_used {
            if last.elapsed().as_secs() >= secs && self.engine.is_some() {
                info!(idle_secs = last.elapsed().as_secs(), "evicting idle model");
                self.engine = None;
                self.last_used = None;
                return true;
            }
        }
        false
    }
}
