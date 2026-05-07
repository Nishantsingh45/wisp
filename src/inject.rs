use anyhow::{Context, Result};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use tracing::{debug, info};

/// Place text on the system clipboard, then synthesize Ctrl+V (Cmd+V on macOS)
/// to paste into whichever window currently has focus.
pub fn paste(text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }

    debug!(len = text.len(), "injecting text via clipboard + paste");

    let mut clipboard = arboard::Clipboard::new().context("failed to open clipboard")?;
    clipboard
        .set_text(text.to_string())
        .context("failed to set clipboard text")?;

    let mut enigo = Enigo::new(&Settings::default()).context("failed to init enigo")?;

    #[cfg(target_os = "macos")]
    let modifier = Key::Meta;
    #[cfg(not(target_os = "macos"))]
    let modifier = Key::Control;

    enigo
        .key(modifier, Direction::Press)
        .context("press modifier")?;
    enigo
        .key(Key::Unicode('v'), Direction::Click)
        .context("press v")?;
    enigo
        .key(modifier, Direction::Release)
        .context("release modifier")?;

    info!(len = text.len(), "text injected");
    Ok(())
}
