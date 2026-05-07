use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Hotkey string parsed by `global-hotkey` (e.g. "Ctrl+Alt+Space").
    #[serde(default = "default_hotkey")]
    pub hotkey: String,

    /// Path to the ggml whisper model. Resolved relative to the project root if not absolute.
    #[serde(default = "default_model_path")]
    pub model_path: String,

    /// Whisper language code (e.g. "en"), or "auto" to let whisper detect.
    #[serde(default = "default_language")]
    pub language: String,

    /// Auto-stop recording after this much trailing silence (milliseconds).
    /// Set to 0 to disable VAD auto-stop (only hotkey release stops recording).
    #[serde(default = "default_silence_ms")]
    pub silence_ms: u32,

    /// Drop the loaded model from RAM after this many seconds of inactivity.
    /// Reloads on the next hotkey press.
    #[serde(default = "default_idle_evict_secs")]
    pub idle_evict_secs: u64,

    /// Show a Windows toast notification with a transcript preview after each
    /// successful dictation. On Windows this briefly launches a hidden PowerShell
    /// (limitation of `notify-rust`), which can look like a flicker. Set to false
    /// if you'd rather rely only on the tray-icon color for feedback.
    #[serde(default = "default_show_success_notification")]
    pub show_success_notification: bool,
}

fn default_hotkey() -> String {
    // Two keys, rarely conflicts. User can change in config.toml.
    "Ctrl+Backquote".to_string()
}
fn default_model_path() -> String {
    "models/ggml-small-q5_1.bin".to_string()
}
fn default_language() -> String {
    "auto".to_string()
}
fn default_silence_ms() -> u32 {
    800
}
fn default_idle_evict_secs() -> u64 {
    // Keep model warm for 10 min of inactivity. Re-loads on next press if evicted.
    600
}
fn default_show_success_notification() -> bool {
    // Off by default — the floating pill already shows recording/transcribing/done
    // states visually. Toasts are redundant and noisy. Users can flip this on
    // in config.toml if they want a Windows toast confirmation.
    false
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: default_hotkey(),
            model_path: default_model_path(),
            language: default_language(),
            silence_ms: default_silence_ms(),
            idle_evict_secs: default_idle_evict_secs(),
            show_success_notification: default_show_success_notification(),
        }
    }
}

impl Config {
    /// Load config from `%APPDATA%\wisp\config.toml`. Creates the file with
    /// defaults if it does not exist.
    pub fn load_or_default() -> Result<Self> {
        let path = Self::path()?;

        if !path.exists() {
            info!(?path, "no config file found, writing defaults");
            let default = Self::default();
            default.save(&path)?;
            return Ok(default);
        }

        let raw = fs::read_to_string(&path)
            .with_context(|| format!("failed to read config at {}", path.display()))?;
        match toml::from_str(&raw) {
            Ok(cfg) => Ok(cfg),
            Err(e) => {
                warn!(error = %e, "config parse failed, falling back to defaults");
                Ok(Self::default())
            }
        }
    }

    pub fn path() -> Result<PathBuf> {
        let dirs = ProjectDirs::from("", "", "wisp")
            .context("could not resolve project directories")?;
        let dir = dirs.config_dir();
        fs::create_dir_all(dir)
            .with_context(|| format!("failed to create config dir {}", dir.display()))?;
        Ok(dir.join("config.toml"))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let raw = toml::to_string_pretty(self).context("failed to serialize config")?;
        fs::write(path, raw)
            .with_context(|| format!("failed to write config at {}", path.display()))?;
        Ok(())
    }

    /// Resolve `model_path` against the running executable's directory if it isn't absolute.
    pub fn resolved_model_path(&self) -> PathBuf {
        let p = PathBuf::from(&self.model_path);
        if p.is_absolute() {
            return p;
        }
        // Prefer relative to the current working directory (dev runs).
        if p.exists() {
            return p;
        }
        // Else relative to the executable directory (installed runs).
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                let candidate = parent.join(&p);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        p
    }
}
