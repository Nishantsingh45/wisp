//! Recognition: TinyASR fed with audio while it is still being recorded.

use std::{
    cell::Cell,
    collections::VecDeque,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use tinyasr::{Event, Models, Options, Session, Word};

use crate::words::{self, Words};

/// When a piece of 16 kHz mono audio was recorded, and the audio; or why there is none.
pub type Audio = Result<(Instant, Vec<f32>), String>;

/// Shorter recordings are accidental key presses.
const MIN_SAMPLES: usize = 16_000 / 4;

pub struct Engine {
    models_dir: PathBuf,
    threads: usize,
    loaded: Option<(PathBuf, Models)>,
}

pub struct Dictation {
    pub text: String,
    pub audio: Duration,
    /// From the end of the recording to the final text.
    pub wait: Duration,
}

impl Engine {
    pub fn new(models_dir: PathBuf, threads: usize) -> Engine {
        Engine { models_dir, threads, loaded: None }
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded.is_some()
    }

    pub fn unload(&mut self) {
        self.loaded = None;
        crate::mem::trim();
    }

    fn models(&mut self, pack: &Path) -> Result<&Models, String> {
        if self.loaded.as_ref().is_none_or(|(p, _)| p != pack) {
            self.loaded = None; // never two packs in memory
            let mut m = Models::load_file(pack, self.models_dir.join("silero_vad.onnx")).map_err(|e| format!("Cannot load {}: {e}", pack.display()))?;
            m.set_threads(self.threads);
            self.loaded = Some((pack.to_path_buf(), m));
        }
        Ok(&self.loaded.as_ref().unwrap().1)
    }

    /// Recognize `audio` as it arrives, until its sender is dropped. `show` gets the text so far on every change;
    /// the first time, once the microphone delivers, it is empty.
    pub fn dictate(&mut self, pack: &Path, lang: &str, words: &Words, audio: &Receiver<Audio>, mut show: impl FnMut(&str)) -> Result<Dictation, String> {
        let mut queue: VecDeque<Audio> = audio.recv().into_iter().collect();
        show("");
        let models = self.models(pack)?;
        // The session spaces out its re-decodes by how long they take on its clock. After the recording has ended nobody
        // sees interim text, so the clock then runs far ahead: what is still queued goes straight to the final pass.
        let ended = Rc::new(Cell::new(false));
        let (is_ended, start, skew) = (ended.clone(), Instant::now(), Cell::new(0.0));
        let clock = move || {
            if is_ended.get() {
                skew.set(skew.get() + 60.0);
            }
            start.elapsed().as_secs_f64() + skew.get()
        };
        let options = Options { clock: Some(Box::new(clock)), low_cpu: true, keep_last_mark: true, ..Options::default() };
        let mut session = Session::new(models, lang, options)?;
        let phrases: Vec<&str> = words.phrases.iter().take(words::MAX).map(String::as_str).collect();
        session.set_context_phrases(&phrases, 0.0); // 0: the default strength
        let (mut done, mut samples, mut silent) = (String::new(), 0usize, true);
        let mut last_audio = Instant::now();
        loop {
            loop {
                match audio.try_recv() {
                    Ok(c) => queue.push_back(c),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        ended.set(true);
                        break;
                    }
                }
            }
            let Some(chunk) = queue.pop_front().or_else(|| audio.recv().ok()) else { break };
            let (recorded, chunk) = chunk?;
            last_audio = recorded;
            samples += chunk.len();
            silent &= chunk.iter().all(|s| *s == 0.0);
            for e in session.push(&chunk) {
                match e {
                    Event::Commit(w) => append(&mut done, &w),
                    Event::Partial { open, tail } => {
                        let mut now = done.clone();
                        append(&mut now, &open);
                        append(&mut now, &tail);
                        show(&words.fix(&now));
                    }
                    _ => {}
                }
            }
        }
        if samples < MIN_SAMPLES {
            done.clear();
        } else if silent {
            return Err("The microphone is silent. Check Windows Settings > Privacy > Microphone.".into());
        } else {
            for e in session.finish() {
                match e {
                    Event::Commit(w) => append(&mut done, &w),
                    Event::Replace(w) => {
                        done.clear();
                        append(&mut done, &w);
                    }
                    _ => {}
                }
            }
        }
        // the recognizer marks speech cut off mid-sentence with "...": not something to paste
        let text = words.fix(done.trim_end_matches("...").trim());
        Ok(Dictation { text, audio: Duration::from_secs_f64(samples as f64 / 16_000.0), wait: last_audio.elapsed() })
    }
}

fn append(to: &mut String, words: &[Word]) {
    for w in words {
        if !w.join && !to.is_empty() {
            to.push(' ');
        }
        to.push_str(&w.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_spaced() {
        let w = |t: &str, join| Word { text: t.into(), start: 0.0, end: 0.0, join };
        let mut s = String::new();
        append(&mut s, &[w("Hello", false), w("wor", false), w("ld.", true)]);
        append(&mut s, &[w("Yes.", false)]);
        assert_eq!(s, "Hello world. Yes.");
    }
}
