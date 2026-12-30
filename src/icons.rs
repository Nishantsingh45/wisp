//! Tray-icon bitmaps generated programmatically. Four states encoded as colored
//! microphone glyphs so the user can see what the app is doing at a glance.

const SIZE: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrayStatus {
    Idle,
    Recording,
    Transcribing,
    Error,
}

impl TrayStatus {
    pub fn color(self) -> [u8; 4] {
        match self {
            TrayStatus::Idle => [160, 160, 160, 255],         // gray
            TrayStatus::Recording => [220, 40, 40, 255],      // red
            TrayStatus::Transcribing => [50, 130, 220, 255],  // blue
            TrayStatus::Error => [230, 145, 30, 255],         // orange
        }
    }
}

/// Render a 32×32 RGBA bitmap of a stylized microphone in the given color.
/// The microphone is a vertical capsule (head) over a small stand line, so
/// every state still reads as "voice tool" — only the color differs.
pub fn render(status: TrayStatus) -> Vec<u8> {
    let color = status.color();
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];

    let cx = SIZE as f32 / 2.0;
    let head_top = 5.0;
    let head_bot = 19.0;
    let head_half_w = 5.0;
    let stand_top = head_bot;
    let stand_bot = 25.0;
    let foot_y = 27.0;
    let foot_half_w = 6.0;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            // Microphone head: rounded rect from (cx ± head_half_w, head_top..head_bot)
            let in_head_rect = fy >= head_top
                && fy <= head_bot
                && (fx - cx).abs() <= head_half_w;
            let in_top_cap =
                ((fx - cx).powi(2) + (fy - head_top).powi(2)).sqrt() <= head_half_w
                    && fy < head_top;
            let in_bot_cap =
                ((fx - cx).powi(2) + (fy - head_bot).powi(2)).sqrt() <= head_half_w
                    && fy > head_bot;

            // Microphone stand: thin vertical line below the head
            let in_stand =
                fy >= stand_top && fy <= stand_bot && (fx - cx).abs() <= 1.0;

            // Foot: small horizontal bar at the bottom
            let in_foot =
                (fy - foot_y).abs() <= 1.0 && (fx - cx).abs() <= foot_half_w;

            let on = in_head_rect || in_top_cap || in_bot_cap || in_stand || in_foot;

            let idx = ((y * SIZE + x) * 4) as usize;
            if on {
                rgba[idx] = color[0];
                rgba[idx + 1] = color[1];
                rgba[idx + 2] = color[2];
                rgba[idx + 3] = color[3];
            }
        }
    }

    rgba
}

pub const ICON_SIZE: u32 = SIZE;
