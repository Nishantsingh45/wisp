// Hide the console window on Windows release builds (we have a tray icon for UX).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Context, Result};
use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender};
use global_hotkey::{
    hotkey::HotKey,
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
};
use tracing::{error, info, warn};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    TrayIconBuilder,
};

use wisp_rs::{
    config::Config,
    icons::{self, TrayStatus},
    inject,
    metrics,
    overlay::{Overlay, OverlayState},
    pipeline::{resample_to_16k, trim_silence, WHISPER_SAMPLE_RATE},
    recorder::Recorder,
    state::AppState,
};

#[derive(Debug)]
enum WorkerCmd {
    StartRecording,
    StopAndTranscribe,
    Quit,
}

fn main() -> Result<()> {
    init_logging()?;

    let config = Config::load_or_default()?;
    info!(?config, "loaded config");

    // Dev-only metrics. No-op unless OPENWHISPR_METRICS=1 is set in the env.
    metrics::log_disk(&config.resolved_model_path());
    metrics::log_ram("startup");

    // --- Worker thread owns the recorder + engine. -----------------------------
    let (cmd_tx, cmd_rx) = bounded::<WorkerCmd>(8);
    let (status_tx, status_rx) = bounded::<TrayStatus>(16);
    let (overlay_tx, overlay_rx) = bounded::<OverlayState>(16);
    let recording_flag = Arc::new(AtomicBool::new(false));
    // Shared atomic for the live audio meter: written by the cpal callback in
    // the worker, read by the overlay on the main thread.
    let audio_level = Arc::new(AtomicU32::new(0));
    let worker_recording = Arc::clone(&recording_flag);
    let worker_cmd_tx = cmd_tx.clone();
    let worker_status_tx = status_tx.clone();
    let worker_overlay_tx = overlay_tx.clone();
    let worker_audio_level = Arc::clone(&audio_level);
    let worker_config = config.clone();

    let _worker_handle = thread::Builder::new()
        .name("worker".into())
        .spawn(move || {
            if let Err(e) = run_worker(
                worker_config,
                cmd_rx,
                worker_cmd_tx,
                worker_recording,
                worker_status_tx,
                worker_overlay_tx,
                worker_audio_level,
            ) {
                error!(error = ?e, "worker thread crashed");
            }
        })
        .context("failed to spawn worker thread")?;

    // --- Hotkey + tray run on the main thread. ---------------------------------
    let hotkey_manager = GlobalHotKeyManager::new().context("failed to init hotkey manager")?;
    let parsed_hotkey: HotKey = config
        .hotkey
        .parse()
        .with_context(|| format!("invalid hotkey string: {}", config.hotkey))?;
    hotkey_manager
        .register(parsed_hotkey)
        .context("failed to register global hotkey")?;
    let hotkey_id = parsed_hotkey.id();
    info!(hotkey = %config.hotkey, id = hotkey_id, "global hotkey registered");

    let event_loop = EventLoopBuilder::new().build();

    // Pre-render the four tray-icon states so we can flip between them cheaply.
    let icon_idle = make_icon(TrayStatus::Idle)?;
    let icon_recording = make_icon(TrayStatus::Recording)?;
    let icon_transcribing = make_icon(TrayStatus::Transcribing)?;
    let icon_error = make_icon(TrayStatus::Error)?;

    let tray_menu = Menu::new();
    let item_status = MenuItem::new("Wisp (idle)", false, None);
    let item_quit = MenuItem::new("Quit", true, None);
    tray_menu
        .append_items(&[&item_status, &item_quit])
        .context("failed to build tray menu")?;
    let status_id = item_status.id().clone();
    let quit_id = item_quit.id().clone();

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_tooltip("Wisp — local dictation")
        .with_icon(icon_idle.clone())
        .build()
        .context("failed to create tray icon")?;

    // Floating overlay pill (hidden until the user starts dictating).
    let mut overlay = Overlay::new(&event_loop)?;
    overlay.set_audio_level(Arc::clone(&audio_level));
    let overlay_window_id = overlay.id();

    let hotkey_events = GlobalHotKeyEvent::receiver();
    let menu_events = MenuEvent::receiver();

    event_loop.run(move |event, _, control_flow| {
        // Strip animates during both Listening (red) and Transcribing (blue);
        // everything else is hidden, so a slow tick is fine.
        let next_tick = {
            let s = overlay.state.lock();
            if matches!(
                &*s,
                OverlayState::Listening { .. } | OverlayState::Transcribing { .. }
            ) {
                Duration::from_millis(33) // ~30 fps for the sliding highlight
            } else {
                Duration::from_millis(200)
            }
        };
        *control_flow = ControlFlow::WaitUntil(Instant::now() + next_tick);

        // Repaint overlay on RedrawRequested events.
        if let Event::RedrawRequested(window_id) = &event {
            if *window_id == overlay_window_id {
                if let Err(e) = overlay.paint() {
                    warn!(error = ?e, "overlay paint failed");
                }
            }
        }

        // Drain pending hotkey events.
        // Push-to-talk: hold the hotkey to record, release to transcribe.
        while let Ok(ev) = hotkey_events.try_recv() {
            if ev.id != hotkey_id {
                continue;
            }
            let cmd = match ev.state {
                HotKeyState::Pressed => WorkerCmd::StartRecording,
                HotKeyState::Released => WorkerCmd::StopAndTranscribe,
            };
            if let Err(e) = cmd_tx.send(cmd) {
                error!(error = %e, "failed to send hotkey command");
            }
        }

        // Drain pending menu events.
        while let Ok(ev) = menu_events.try_recv() {
            if ev.id == quit_id {
                let _ = cmd_tx.send(WorkerCmd::Quit);
                *control_flow = ControlFlow::Exit;
            } else if ev.id == status_id {
                // Disabled label, but consume the event anyway.
            }
        }

        // Drain tray status updates from worker and switch the icon.
        while let Ok(status) = status_rx.try_recv() {
            let icon = match status {
                TrayStatus::Idle => icon_idle.clone(),
                TrayStatus::Recording => icon_recording.clone(),
                TrayStatus::Transcribing => icon_transcribing.clone(),
                TrayStatus::Error => icon_error.clone(),
            };
            let _ = tray.set_icon(Some(icon));
        }

        // Drain overlay state updates from worker.
        while let Ok(s) = overlay_rx.try_recv() {
            overlay.set_state(s);
        }

        // Drive overlay animations + auto-hide.
        let needs_redraw = overlay.tick();
        if needs_redraw {
            if let Err(e) = overlay.paint() {
                warn!(error = ?e, "overlay paint failed");
            }
        }

        if matches!(event, Event::LoopDestroyed) {
            let _ = cmd_tx.send(WorkerCmd::Quit);
        }
    });

    // Unreachable: `event_loop.run` never returns on supported platforms.
    #[allow(unreachable_code)]
    Ok(())
}

fn make_icon(status: TrayStatus) -> Result<tray_icon::Icon> {
    let rgba = icons::render(status);
    tray_icon::Icon::from_rgba(rgba, icons::ICON_SIZE, icons::ICON_SIZE)
        .map_err(|e| anyhow!("failed to build tray icon: {}", e))
}

fn run_worker(
    config: Config,
    cmd_rx: Receiver<WorkerCmd>,
    _cmd_tx: Sender<WorkerCmd>,
    recording_flag: Arc<AtomicBool>,
    status_tx: Sender<TrayStatus>,
    overlay_tx: Sender<OverlayState>,
    audio_level: Arc<AtomicU32>,
) -> Result<()> {
    // Engine + recorder are owned by THIS thread and only used from THIS thread.
    // This matters: Vulkan device contexts have thread affinity on Windows, and
    // touching them from a different thread serializes through kernel mode and
    // tanks performance (we observed ~5x slowdown when transcription ran on a
    // spawned thread vs. the thread that created the engine).
    let mut recorder = Recorder::new(audio_level).context("failed to init audio recorder")?;
    let mut state = AppState::new(config.clone());

    // Preload the model + run a warmup inference synchronously, on this thread.
    // Blocks the command queue until ready; that's fine because the user can't
    // dictate before this completes anyway.
    let t0 = Instant::now();
    if let Err(e) = state.ensure_engine() {
        error!(error = ?e, "model load failed");
        return Err(e);
    }
    let load_ms = t0.elapsed().as_millis() as u64;
    let t1 = Instant::now();
    if let Err(e) = state.warmup() {
        warn!(error = ?e, "warmup inference failed (non-fatal)");
    }
    info!(
        load_ms,
        warmup_ms = t1.elapsed().as_millis() as u64,
        "engine ready"
    );
    metrics::log_ram("engine_warm");

    // Poll every 30 s so the worker can periodically check whether the model
    // has been idle long enough to evict (see config.idle_evict_secs, default
    // 600 s = 10 min). The 30 s tick adds at most 30 s of staleness to the
    // eviction timing, which is fine for a 10-minute timeout. When the model
    // is dropped, the next hotkey press will lazy-load it again (~1 s) and
    // the first inference will be slower than steady-state because the
    // Vulkan shaders haven't been re-warmed.
    const IDLE_TICK: Duration = Duration::from_secs(30);
    loop {
        let cmd = match cmd_rx.recv_timeout(IDLE_TICK) {
            Ok(cmd) => cmd,
            Err(RecvTimeoutError::Timeout) => {
                if state.evict_if_idle() {
                    metrics::log_ram("after_idle_evict");
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match cmd {
            WorkerCmd::StartRecording => {
                if recording_flag.load(Ordering::SeqCst) {
                    continue;
                }
                if let Err(e) = recorder.start() {
                    error!(error = ?e, "failed to start recording");
                    notify_error("Failed to start recording", &format!("{e}"));
                    let _ = status_tx.send(TrayStatus::Error);
                    let _ = overlay_tx.send(OverlayState::Error {
                        message: format!("{e}"),
                        shown_at: Instant::now(),
                    });
                    continue;
                }
                recording_flag.store(true, Ordering::SeqCst);
                let _ = status_tx.send(TrayStatus::Recording);
                let _ = overlay_tx.send(OverlayState::Listening {
                    started: Instant::now(),
                });
                info!("recording started");
                metrics::log_ram("recording_start");
            }
            WorkerCmd::StopAndTranscribe => {
                if !recording_flag.load(Ordering::SeqCst) {
                    continue;
                }
                let samples = recorder.stop();
                let sr = recorder.sample_rate;
                recording_flag.store(false, Ordering::SeqCst);
                let _ = status_tx.send(TrayStatus::Transcribing);
                let _ = overlay_tx.send(OverlayState::Transcribing {
                    started: Instant::now(),
                });
                info!(
                    n_samples = samples.len(),
                    sr,
                    duration_ms = samples.len() as u64 * 1000 / sr.max(1) as u64,
                    "recording stopped, transcribing"
                );
                metrics::log_ram("transcribe_start");

                // Run transcription INLINE on this thread so the engine never
                // crosses thread boundaries. Worst case the next hotkey press
                // queues behind this — acceptable, since you can't usefully
                // overlap dictations anyway.
                let t0 = Instant::now();
                match transcribe_and_paste(&mut state, samples, sr) {
                    Ok(text) => {
                        let _ = status_tx.send(TrayStatus::Idle);
                        let _ = overlay_tx.send(OverlayState::Done {
                            text: text.clone(),
                            shown_at: Instant::now(),
                        });
                        metrics::log_ram("transcribe_done");
                        if !text.is_empty() && config.show_success_notification {
                            notify_success(&text, t0.elapsed());
                        }
                    }
                    Err(e) => {
                        error!(error = ?e, "transcription failed");
                        notify_error("Transcription failed", &format!("{e}"));
                        let _ = status_tx.send(TrayStatus::Error);
                        let _ = overlay_tx.send(OverlayState::Error {
                            message: format!("{e}"),
                            shown_at: Instant::now(),
                        });
                    }
                }
            }
            WorkerCmd::Quit => {
                info!("worker received quit");
                break;
            }
        }
    }

    Ok(())
}

fn transcribe_and_paste(
    state: &mut AppState,
    samples: Vec<f32>,
    input_sr: u32,
) -> Result<String> {
    if samples.is_empty() {
        warn!("empty sample buffer, skipping transcription");
        return Ok(String::new());
    }

    let t_total_start = Instant::now();
    let resampled = resample_to_16k(&samples, input_sr).context("resample failed")?;
    let trimmed = trim_silence(&resampled);
    let t_resample = t_total_start.elapsed();

    if trimmed.len() < (WHISPER_SAMPLE_RATE / 4) as usize {
        // Less than 250 ms of audio after trimming — likely a misfire.
        warn!(
            samples = trimmed.len(),
            "audio too short after silence trim, skipping"
        );
        return Ok(String::new());
    }

    let t1 = Instant::now();
    let engine = state.ensure_engine().context("engine load failed")?;
    let text = engine.transcribe(&trimmed)?;
    let t_infer = t1.elapsed();

    if text.is_empty() {
        info!(
            resample_ms = t_resample.as_millis() as u64,
            infer_ms = t_infer.as_millis() as u64,
            total_ms = t_total_start.elapsed().as_millis() as u64,
            chars = 0,
            "transcribed (empty)"
        );
        return Ok(String::new());
    }

    let t_paste_start = Instant::now();
    inject::paste(&text)?;
    let t_paste = t_paste_start.elapsed();

    info!(
        resample_ms = t_resample.as_millis() as u64,
        infer_ms = t_infer.as_millis() as u64,
        paste_ms = t_paste.as_millis() as u64,
        total_ms = t_total_start.elapsed().as_millis() as u64,
        chars = text.len(),
        "transcribed"
    );

    Ok(text)
}

fn init_logging() -> Result<()> {
    use tracing_subscriber::{fmt, prelude::*, EnvFilter};

    let dirs = directories::ProjectDirs::from("", "", "wisp")
        .ok_or_else(|| anyhow!("could not resolve log directory"))?;
    let log_dir = dirs.data_local_dir();
    std::fs::create_dir_all(log_dir).ok();

    let file_appender = tracing_appender::rolling::never(log_dir, "wisp.log");
    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let registry = tracing_subscriber::registry()
        .with(env_filter)
        .with(fmt::layer().with_writer(file_appender).with_ansi(false));

    // Also log to stderr in debug builds.
    #[cfg(debug_assertions)]
    let registry = registry.with(fmt::layer().with_writer(std::io::stderr));

    registry.try_init().ok();
    Ok(())
}

fn notify_error(title: &str, body: &str) {
    let _ = notify_rust::Notification::new()
        .summary(title)
        .body(body)
        .show();
}

fn notify_success(text: &str, elapsed: Duration) {
    // Truncate long transcripts so the toast doesn't dominate the screen.
    let preview = if text.chars().count() > 80 {
        let head: String = text.chars().take(77).collect();
        format!("{head}...")
    } else {
        text.to_string()
    };
    let _ = notify_rust::Notification::new()
        .summary(&format!("Wisp ({} ms)", elapsed.as_millis()))
        .body(&preview)
        .timeout(notify_rust::Timeout::Milliseconds(2500))
        .show();
}
