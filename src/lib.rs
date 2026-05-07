//! Shared library code for the Wisp binary and the `transcribe` example.
//! Exposes the audio pipeline, inference engines, configuration, state
//! management, and OS injection helpers.

pub mod config;
pub mod engine;
pub mod icons;
pub mod inject;
pub mod metrics;
pub mod overlay;
pub mod pipeline;
pub mod recorder;
pub mod state;
