//! A plain append-only log file. Dictated text is never written to it.

use std::{fs, io::Write, sync::OnceLock, time::SystemTime};

static FILE: OnceLock<Option<std::sync::Mutex<fs::File>>> = OnceLock::new();
const MAX_BYTES: u64 = 1 << 20;

/// Open `%LOCALAPPDATA%\wisp\wisp.log`, starting over once it passes 1 MB.
pub fn init() {
    FILE.get_or_init(|| {
        let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("wisp");
        fs::create_dir_all(&dir).ok()?;
        let path = dir.join("wisp.log");
        let restart = fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES);
        let mut open = fs::OpenOptions::new();
        if restart {
            open.write(true).truncate(true);
        } else {
            open.append(true);
        }
        open.create(true).open(path).ok().map(std::sync::Mutex::new)
    });
}

pub fn write(msg: &str) {
    if let Some(Some(f)) = FILE.get() {
        let t = SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        let (h, m, s) = (t / 3600 % 24, t / 60 % 60, t % 60);
        if let Ok(mut f) = f.lock() {
            let _ = writeln!(f, "{} {h:02}:{m:02}:{s:02}Z {msg}", date(t / 86400));
        }
    }
}

/// Days since 1970-01-01 as YYYY-MM-DD (Howard Hinnant's civil_from_days).
fn date(days: u64) -> String {
    let z = days as i64 + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::date(0), "1970-01-01");
        assert_eq!(super::date(19_782), "2024-02-29");
        assert_eq!(super::date(20_817), "2026-12-30");
    }
}
