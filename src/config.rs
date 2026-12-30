//! Settings: flat `key = value` lines in `%APPDATA%\wisp\config.toml`.

use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub hotkey: String,
    pub language: String,
    pub threads: usize,
    pub unload_after_secs: u64,
    pub show_live_text: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { hotkey: "Ctrl+Backquote".into(), language: "en".into(), threads: 4, unload_after_secs: 60, show_live_text: true }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("wisp").join("config.toml"))
    }

    /// The saved settings; written with the defaults on first run.
    pub fn load() -> Config {
        let Some(path) = Self::path() else { return Config::default() };
        match fs::read_to_string(&path) {
            Ok(s) => Self::parse(&s),
            Err(_) => {
                let c = fs::read_to_string(path.with_file_name("config").join("config.toml")).map_or(Config::default(), |s| Self::from_v0_1(&s));
                c.save();
                c
            }
        }
    }

    /// The hotkey and language of Wisp 0.1, which had its settings in `%APPDATA%\wisp\config\config.toml`.
    fn from_v0_1(s: &str) -> Config {
        let (old, mut c) = (Self::parse(s), Config::default());
        if crate::hotkey::parse(&old.hotkey).is_some() {
            c.hotkey = old.hotkey;
        }
        if old.language != "auto" {
            c.language = old.language;
        }
        c
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Err(e) = fs::write(&path, self.to_text()) {
            crate::log::write(&format!("cannot save settings: {e}"));
        }
    }

    fn to_text(&self) -> String {
        format!(
            "# Restart Wisp after editing.\n\
             hotkey = \"{}\"\n\
             # Also in the tray menu. One language at a time, from the packs in the models folder.\n\
             language = \"{}\"\n\
             threads = {}\n\
             # Free the model's memory after this many idle seconds (0 = keep it loaded).\n\
             unload_after_secs = {}\n\
             show_live_text = {}\n",
            self.hotkey, self.language, self.threads, self.unload_after_secs, self.show_live_text
        )
    }

    /// Unknown keys and bad values are logged and skipped, so one typo does not lose the other settings.
    fn parse(s: &str) -> Config {
        let mut c = Config::default();
        for line in s.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            let v = match v.strip_prefix('"') {
                Some(q) => q.split('"').next().unwrap_or(""),
                None => v.split('#').next().unwrap_or("").trim(),
            };
            let ok = match k.trim() {
                "hotkey" => set(&mut c.hotkey, v),
                "language" => set(&mut c.language, v),
                "threads" => set(&mut c.threads, v),
                "unload_after_secs" => set(&mut c.unload_after_secs, v),
                "show_live_text" => set(&mut c.show_live_text, v),
                _ => false,
            };
            if !ok {
                crate::log::write(&format!("settings: ignored line: {line}"));
            }
        }
        c.threads = c.threads.clamp(1, 16);
        c
    }
}

fn set<T: std::str::FromStr>(to: &mut T, v: &str) -> bool {
    match v.parse() {
        Ok(x) if !v.is_empty() => {
            *to = x;
            true
        }
        _ => false,
    }
}

/// The `models` folder: next to the exe, or in the current directory or a parent of the exe (cargo builds).
pub fn models_dir() -> PathBuf {
    let has = |d: &Path| d.join("silero_vad.onnx").is_file();
    let exe = std::env::current_exe().unwrap_or_default();
    let near: Vec<PathBuf> = exe.ancestors().skip(1).take(4).map(|d| d.join("models")).collect();
    near.iter().find(|d| has(d)).cloned().or_else(|| Some(PathBuf::from("models")).filter(|d| has(d))).unwrap_or_else(|| near.first().cloned().unwrap_or_default())
}

/// Every installed (language, pack file). A pack is named after its languages: `en-ru-uk.tzf`.
pub fn languages(models: &Path) -> Vec<(String, PathBuf)> {
    let mut packs: Vec<PathBuf> = fs::read_dir(models).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "tzf")).collect();
    packs.sort();
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for p in packs {
        for l in p.file_stem().and_then(|s| s.to_str()).unwrap_or("").split('-') {
            if !l.is_empty() && !out.iter().any(|(have, _)| have == l) {
                out.push((l.to_string(), p.clone()));
            }
        }
    }
    out
}

pub fn language_name(code: &str) -> &str {
    match code {
        "en" => "English",
        "hi" => "Hindi",
        "mr" => "Marathi",
        "ur" => "Urdu",
        "ru" => "Russian",
        "uk" => "Ukrainian",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let c = Config { hotkey: "Ctrl+Alt+Space".into(), language: "hi".into(), threads: 2, unload_after_secs: 0, show_live_text: false };
        assert_eq!(Config::parse(&c.to_text()), c);
    }

    #[test]
    fn upgrade_from_0_1() {
        let c = Config::from_v0_1("hotkey = \"Ctrl+Alt+Space\"\nmodel_path = \"m.bin\"\nlanguage = \"auto\"\nsilence_ms = 800");
        assert_eq!(c, Config { hotkey: "Ctrl+Alt+Space".into(), ..Config::default() });
        let c = Config::from_v0_1("hotkey = \"Ctrl+NoSuchKey\"\nlanguage = \"hi\"");
        assert_eq!(c, Config { language: "hi".into(), ..Config::default() });
    }

    #[test]
    fn bad_lines_keep_the_rest() {
        let c = Config::parse("\u{feff}threads = lots\nlanguage = \"hi\" # Hindi\nnonsense\nunload_after_secs = 5 # s\nthreads = 99");
        assert_eq!((c.language.as_str(), c.unload_after_secs, c.threads), ("hi", 5, 16));
        assert_eq!(c.hotkey, Config::default().hotkey);
    }
}
