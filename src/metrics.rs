//! Developer-only resource metrics: RAM (working set + peak + private bytes),
//! install footprint, and named timing markers.
//!
//! ALL functions in this module no-op unless the `OPENWHISPR_METRICS=1`
//! environment variable is set at process start. End-user builds run with
//! the variable unset and produce no metrics-related log lines, so the
//! module is purely a benchmarking aid for this developer's own tests.
//!
//! Toggle a session by exporting the variable before launching the binary:
//!
//! ```powershell
//! $env:OPENWHISPR_METRICS = "1"
//! C:\b\release\wisp.exe
//! ```

use std::path::Path;
use std::sync::OnceLock;

use tracing::info;

#[cfg(windows)]
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Env var that opts the process into emitting metrics log lines.
const ENV_VAR: &str = "OPENWHISPR_METRICS";

/// Cached env-var check so we don't re-read it on every state transition.
fn enabled() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| std::env::var(ENV_VAR).is_ok())
}

#[derive(Debug, Clone, Copy)]
pub struct MemSnapshot {
    pub working_set_mb: f64,
    pub private_mb: f64,
    pub peak_working_set_mb: f64,
    pub peak_private_mb: f64,
}

#[cfg(windows)]
fn snapshot() -> Option<MemSnapshot> {
    // SAFETY: PROCESS_MEMORY_COUNTERS is a plain C struct safe to zero-init,
    // and GetCurrentProcess returns a pseudo-handle that doesn't need to be
    // closed. K32GetProcessMemoryInfo only writes to `pmc` and never reads
    // uninitialised memory.
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, size) != 0 {
            const MB: f64 = 1024.0 * 1024.0;
            Some(MemSnapshot {
                working_set_mb: pmc.WorkingSetSize as f64 / MB,
                private_mb: pmc.PagefileUsage as f64 / MB,
                peak_working_set_mb: pmc.PeakWorkingSetSize as f64 / MB,
                peak_private_mb: pmc.PeakPagefileUsage as f64 / MB,
            })
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
fn snapshot() -> Option<MemSnapshot> {
    // Non-Windows builds skip the platform call; metrics are Windows-only for
    // now since this is a Windows-first project.
    None
}

/// Log current RAM usage with a label identifying which lifecycle phase the
/// snapshot was taken in. No-op unless the metrics env var is set.
pub fn log_ram(phase: &str) {
    if !enabled() {
        return;
    }
    if let Some(s) = snapshot() {
        info!(
            phase = phase,
            rss_mb = s.working_set_mb,
            private_mb = s.private_mb,
            peak_rss_mb = s.peak_working_set_mb,
            peak_private_mb = s.peak_private_mb,
            "ram"
        );
    }
}

/// Log on-disk install footprint at startup: binary + model. No-op unless
/// the metrics env var is set.
pub fn log_disk(model_path: &Path) {
    if !enabled() {
        return;
    }
    let exe_size = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .unwrap_or(0);
    let model_size = std::fs::metadata(model_path).map(|m| m.len()).unwrap_or(0);
    let total = exe_size + model_size;
    const MB: f64 = 1024.0 * 1024.0;
    info!(
        exe_mb = exe_size as f64 / MB,
        model_mb = model_size as f64 / MB,
        total_mb = total as f64 / MB,
        model_path = %model_path.display(),
        "disk"
    );
}

/// Returns true when the metrics env var was set at startup. Useful for
/// callers who want to skip work that's only valuable when metrics is on.
pub fn is_enabled() -> bool {
    enabled()
}
