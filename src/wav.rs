//! Minimal reader for 16 kHz mono 16-bit PCM WAV files (examples and tests).

pub fn read(path: &str) -> Result<Vec<f32>, String> {
    let b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err(format!("{path}: not a WAV file"));
    }
    let (mut at, mut format_ok) = (12, false);
    while at + 8 <= b.len() {
        let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = &b[at + 8..(at + 8).saturating_add(len).min(b.len())];
        match &b[at..at + 4] {
            // PCM, 1 channel, 16000 Hz, 16 bits
            b"fmt " => format_ok = body.len() >= 16 && body[..8] == [1, 0, 1, 0, 0x80, 0x3e, 0, 0] && body[14] == 16,
            b"data" if format_ok => {
                return Ok(body.chunks_exact(2).map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0).collect());
            }
            _ => {}
        }
        at = at.saturating_add(8 + len + len % 2);
    }
    Err(format!("{path}: need 16 kHz mono 16-bit PCM"))
}
