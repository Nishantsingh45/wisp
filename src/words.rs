//! The user's own words, one per line in `%APPDATA%\wisp\words.txt`. The recognizer favors them, and they are
//! written the way the file spells them.

use std::{fs, path::PathBuf};

/// What the recognizer takes.
pub const MAX: usize = 64;

const HEADER: &str = "\
# Your own words: names, products, jargon. One per line, spelled the way you want them written.\r\n\
# Up to 64. Save this file and the next dictation uses them; no restart needed.\r\n\
# Only add words that come out wrong: everyday words here make other words come out worse.\r\n\
#\r\n\
# If a word still comes out wrong, put what was typed on the left and what you want on the right:\r\n\
#   cooper netties = Kubernetes\r\n\
\r\n";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    /// For the recognizer.
    pub phrases: Vec<String>,
    /// (what may be heard, as `key` makes it; what to write), longest first.
    fixes: Vec<(String, String)>,
}

pub fn path() -> Option<PathBuf> {
    Some(crate::config::Config::path()?.with_file_name("words.txt"))
}

/// The file, made with instructions in it if there is none.
pub fn create() -> Result<PathBuf, String> {
    let path = path().ok_or("No settings folder.")?;
    if !path.exists() {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        fs::write(&path, HEADER).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    }
    Ok(path)
}

impl Words {
    pub fn load() -> Words {
        path().and_then(|p| fs::read(p).ok()).map_or(Words::default(), |b| Words::parse(&String::from_utf8_lossy(&b)))
    }

    pub fn parse(s: &str) -> Words {
        let mut w = Words::default();
        for line in s.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (heard, write) = line.split_once('=').map_or((line, line), |(h, w)| (h.trim(), w.trim()));
            if write.is_empty() {
                continue;
            }
            if !w.phrases.iter().any(|p| p == write) {
                w.phrases.push(write.to_string());
            }
            for from in [heard, write] {
                let k = key(from);
                if k.chars().count() > 1 && !w.fixes.iter().any(|(have, _)| *have == k) {
                    w.fixes.push((k, write.to_string()));
                }
            }
        }
        w.fixes.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
        w
    }

    /// Writes the words in `text` as the file does, also when they were heard as several words ("aero chat").
    pub fn fix(&self, text: &str) -> String {
        let tokens: Vec<&str> = text.split(' ').collect();
        let mut out: Vec<String> = Vec::with_capacity(tokens.len());
        let mut i = 0;
        while i < tokens.len() {
            match self.fixes.iter().find_map(|(k, write)| spans(&tokens[i..], k).map(|m| (m, write))) {
                Some(((n, before, after), write)) => {
                    out.push(format!("{before}{write}{after}"));
                    i += n;
                }
                None => {
                    out.push(tokens[i].to_string());
                    i += 1;
                }
            }
        }
        out.join(" ")
    }
}

fn is_mark(c: char) -> bool {
    c.is_ascii_punctuation() || "“”‘’«»…।–—¿¡".contains(c)
}

/// Lower case, without spaces and hyphens.
fn key(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '-').flat_map(char::to_lowercase).collect()
}

/// If `tokens` start with `wanted`: how many of them it takes, and the marks before and after it.
fn spans<'a>(tokens: &[&'a str], wanted: &str) -> Option<(usize, &'a str, &'a str)> {
    let first = tokens.first()?;
    let before = &first[..first.len() - first.trim_start_matches(is_mark).len()];
    let mut have = String::new();
    for (n, t) in tokens.iter().enumerate() {
        let t = if n == 0 { &t[before.len()..] } else { t };
        let mut core = t.trim_end_matches(is_mark);
        if let Some(c) = core.strip_suffix("'s").or_else(|| core.strip_suffix("’s")) {
            if have.clone() + &key(c) == wanted {
                core = c;
            }
        }
        have += &key(core);
        if core.is_empty() || !wanted.starts_with(&have) {
            return None;
        }
        if have.len() == wanted.len() {
            return Some((n + 1, before, &t[core.len()..]));
        }
        if core.len() < t.len() {
            return None; // a comma or full stop inside: not one name
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spelled_as_in_the_file() {
        let w = Words::parse("\u{feff}# names\r\nAeroChat\r\n\r\nNode.js\r\nPavel Durov\r\nair chart = AeroChat\r\nC\r\nनिशांत\r\n");
        assert_eq!(w.phrases, ["AeroChat", "Node.js", "Pavel Durov", "C", "निशांत"]);
        for (from, to) in [
            ("I use aerochat.", "I use AeroChat."),
            ("Aero chat, aero-chat and \"Aero Chat\"!", "AeroChat, AeroChat and \"AeroChat\"!"),
            ("Aerochat's new air chart", "AeroChat's new AeroChat"),
            ("The aero. Chat with us", "The aero. Chat with us"),
            ("an aerochats aero", "an aerochats aero"),
            ("node.js and pavel durov", "Node.js and Pavel Durov"),
            ("vitamin c", "vitamin c"),
            ("मैं निशांत।", "मैं निशांत।"),
            ("", ""),
        ] {
            assert_eq!(w.fix(from), to);
        }
        assert_eq!(Words::default().fix("As it is."), "As it is.");
    }

    #[test]
    fn instructions_are_not_words() {
        assert_eq!(Words::parse(HEADER), Words::default());
    }
}
