//! Minimal dictation indicator. A thin horizontal strip with a single sliding
//! highlight that's visible while the user is recording or whisper is
//! processing the buffer:
//!   - Listening (recording)  → red highlight
//!   - Transcribing (processing) → blue highlight
//!   - Idle / Done / Error → hidden
//! The transition red → blue → hidden lets the user know "still working" vs
//! "done" without a separate icon or text label. No borders, no shadows, no
//! glyphs — just the strip.

use std::{
    num::NonZeroU32,
    sync::{atomic::AtomicU32, Arc},
    time::Instant,
};

use anyhow::{Context, Result};
use parking_lot::Mutex;
use tao::{
    dpi::{PhysicalPosition, PhysicalSize},
    event_loop::EventLoopWindowTarget,
    platform::windows::WindowBuilderExtWindows,
    window::{Window, WindowBuilder},
};
use tiny_skia::{Color, Paint, Pixmap, PremultipliedColorU8, Rect, Transform};

const WIDTH: u32 = 180;
const HEIGHT: u32 = 3;
const BOTTOM_MARGIN: i32 = 80;
const HIGHLIGHT_W: f32 = 70.0;
const LISTENING_HZ: f32 = 1.0;
const TRANSCRIBING_HZ: f32 = 0.65;

#[derive(Debug, Clone)]
pub enum OverlayState {
    Idle,
    Listening { started: Instant },
    /// Kept for API compatibility with the worker; renders as hidden.
    Transcribing { started: Instant },
    /// Kept for API compatibility with the worker; renders as hidden.
    Done { text: String, shown_at: Instant },
    /// Kept for API compatibility with the worker; renders as hidden.
    Error { message: String, shown_at: Instant },
}

pub struct Overlay {
    window: Arc<Window>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    pixmap: Pixmap,
    /// Kept on the API surface so callers (recorder hookup) compile, but the
    /// minimal strip ignores live mic level — its motion is purely time-based.
    audio_level: Option<Arc<AtomicU32>>,
    pub state: Arc<Mutex<OverlayState>>,
    visible: bool,
}

impl Overlay {
    pub fn new<T>(event_loop: &EventLoopWindowTarget<T>) -> Result<Self> {
        let window = WindowBuilder::new()
            .with_title("Wisp")
            .with_inner_size(PhysicalSize::new(WIDTH, HEIGHT))
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top(true)
            .with_transparent(true)
            .with_skip_taskbar(true)
            .with_visible(false)
            .build(event_loop)
            .context("failed to build overlay window")?;

        let window = Arc::new(window);

        let context = softbuffer::Context::new(Arc::clone(&window))
            .map_err(|e| anyhow::anyhow!("softbuffer context init: {}", e))?;
        let mut surface = softbuffer::Surface::new(&context, Arc::clone(&window))
            .map_err(|e| anyhow::anyhow!("softbuffer surface init: {}", e))?;
        surface
            .resize(
                NonZeroU32::new(WIDTH).unwrap(),
                NonZeroU32::new(HEIGHT).unwrap(),
            )
            .map_err(|e| anyhow::anyhow!("softbuffer resize: {}", e))?;

        let pixmap = Pixmap::new(WIDTH, HEIGHT).context("alloc pixmap")?;

        let overlay = Self {
            window,
            surface,
            pixmap,
            audio_level: None,
            state: Arc::new(Mutex::new(OverlayState::Idle)),
            visible: false,
        };
        overlay.position_bottom_center();
        Ok(overlay)
    }

    pub fn set_audio_level(&mut self, handle: Arc<AtomicU32>) {
        self.audio_level = Some(handle);
    }

    pub fn set_state(&mut self, state: OverlayState) {
        // Strip is visible during the two "working" states (recording and
        // processing). Idle / Done / Error all hide it — the user sees the
        // pasted transcript appear, which is the "done" signal.
        let want_visible = matches!(
            state,
            OverlayState::Listening { .. } | OverlayState::Transcribing { .. }
        );
        *self.state.lock() = state;
        if want_visible != self.visible {
            self.window.set_visible(want_visible);
            self.visible = want_visible;
            if want_visible {
                // Re-anchor on each show so monitor changes don't strand it.
                self.position_bottom_center();
            }
        }
        if want_visible {
            self.window.request_redraw();
        }
    }

    fn position_bottom_center(&self) {
        let Some(monitor) = self.window.primary_monitor() else {
            return;
        };
        let mon_size = monitor.size();
        let mon_pos = monitor.position();
        let x = mon_pos.x + (mon_size.width as i32 - WIDTH as i32) / 2;
        let y = mon_pos.y + mon_size.height as i32 - HEIGHT as i32 - BOTTOM_MARGIN;
        self.window
            .set_outer_position(PhysicalPosition::new(x, y));
    }

    /// Returns true if a redraw is needed (i.e., we're animating).
    pub fn tick(&mut self) -> bool {
        // Done / Error are transient signals from the worker — fold them back
        // to Idle so the next hotkey press starts cleanly. Transcribing is
        // NOT folded; it stays visible (with the blue highlight) until the
        // worker explicitly transitions us to Done.
        let next = {
            let s = self.state.lock();
            match &*s {
                OverlayState::Done { .. } | OverlayState::Error { .. } => {
                    Some(OverlayState::Idle)
                }
                _ => None,
            }
        };
        if let Some(s) = next {
            self.set_state(s);
        }
        self.visible
    }

    pub fn paint(&mut self) -> Result<()> {
        if !self.visible {
            return Ok(());
        }
        // Pull start time + per-state colour together so the lock is dropped
        // before any drawing.
        let (started, hz, highlight_color) = match &*self.state.lock() {
            OverlayState::Listening { started } => (
                *started,
                LISTENING_HZ,
                Color::from_rgba8(232, 76, 76, 245), // red
            ),
            OverlayState::Transcribing { started } => (
                *started,
                TRANSCRIBING_HZ,
                Color::from_rgba8(96, 156, 232, 245), // blue
            ),
            _ => return Ok(()),
        };

        self.pixmap.fill(Color::TRANSPARENT);

        // Subtle dark track so the highlight has visual context on any
        // desktop colour. No border, no rounded corners — flat line.
        let mut track = Paint::default();
        track.set_color(Color::from_rgba8(45, 48, 56, 110));
        track.anti_alias = false;
        if let Some(rect) = Rect::from_xywh(0.0, 0.0, WIDTH as f32, HEIGHT as f32) {
            self.pixmap
                .fill_rect(rect, &track, Transform::identity(), None);
        }

        // Single highlight sliding back and forth. Sinusoidal eases at the
        // edges so the motion doesn't look mechanical.
        let t = started.elapsed().as_secs_f32();
        let phase = (t * hz * std::f32::consts::TAU).sin() * 0.5 + 0.5;
        let max_x = WIDTH as f32 - HIGHLIGHT_W;
        let x = phase * max_x;

        let mut hl = Paint::default();
        hl.set_color(highlight_color);
        hl.anti_alias = false;
        if let Some(rect) = Rect::from_xywh(x, 0.0, HIGHLIGHT_W, HEIGHT as f32) {
            self.pixmap
                .fill_rect(rect, &hl, Transform::identity(), None);
        }

        self.present()
    }

    fn present(&mut self) -> Result<()> {
        let mut buf = self
            .surface
            .buffer_mut()
            .map_err(|e| anyhow::anyhow!("buffer_mut: {}", e))?;
        let pixmap_data = self.pixmap.pixels();
        for (i, p) in pixmap_data.iter().enumerate() {
            let demult = demultiply(*p);
            buf[i] = ((demult[3] as u32) << 24)
                | ((demult[0] as u32) << 16)
                | ((demult[1] as u32) << 8)
                | (demult[2] as u32);
        }
        buf.present()
            .map_err(|e| anyhow::anyhow!("buffer present: {}", e))?;
        Ok(())
    }

    pub fn id(&self) -> tao::window::WindowId {
        self.window.id()
    }
}

fn demultiply(p: PremultipliedColorU8) -> [u8; 4] {
    let a = p.alpha();
    if a == 0 {
        return [0, 0, 0, 0];
    }
    let r = ((p.red() as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
    let g = ((p.green() as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
    let b = ((p.blue() as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
    [r, g, b, a]
}
