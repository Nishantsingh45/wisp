//! Runs WAV files (16 kHz mono 16-bit) through the app's recognizer, and prints timing, memory and text.
//!
//!     cargo run --release --example transcribe -- [--live] [--threads N] [--words FILE] <lang> <file.wav>...
//!
//! --live feeds the audio at the pace of speech, as the app does; without it, as fast as it is recognized.

use std::{sync::mpsc::sync_channel, thread, time::{Duration, Instant}};

use wisp_lib::{config, engine::Engine, mem, wav, words::Words};

fn main() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let live = args.iter().position(|a| a == "--live").map(|i| args.remove(i)).is_some();
    let threads = match args.iter().position(|a| a == "--threads") {
        Some(i) if i + 1 < args.len() => args.drain(i..i + 2).nth(1).unwrap().parse().map_err(|_| "bad --threads")?,
        _ => 4,
    };
    let words = match args.iter().position(|a| a == "--words") {
        Some(i) if i + 1 < args.len() => Words::parse(&std::fs::read_to_string(args.drain(i..i + 2).nth(1).unwrap()).map_err(|e| e.to_string())?),
        _ => Words::default(),
    };
    let (lang, files) = args.split_first().ok_or("usage: transcribe [--live] [--threads N] [--words FILE] <lang> <file.wav>...")?;
    let dir = config::models_dir();
    let pack = config::languages(&dir).into_iter().find(|(l, _)| l == lang).ok_or(format!("no pack for {lang} in {}", dir.display()))?.1;
    let mut engine = Engine::new(dir, threads);
    for f in files {
        let audio = wav::read(f)?;
        let (tx, rx) = sync_channel(if live { 10_000 } else { 0 });
        thread::spawn(move || {
            let start = Instant::now();
            for (i, c) in audio.chunks(640).enumerate() {
                if live {
                    thread::sleep(Duration::from_millis(40 * (i as u64 + 1)).saturating_sub(start.elapsed()));
                }
                if tx.send(Ok((Instant::now(), c.to_vec()))).is_err() {
                    return;
                }
            }
        });
        let d = engine.dictate(&pack, lang, &words, &rx, |_| {})?;
        println!("{f}\t{}\t{}\t{}", d.audio.as_millis(), d.wait.as_millis(), d.text);
    }
    eprintln!("loaded: {}", mem::text());
    engine.unload();
    eprintln!("unloaded: {}", mem::text());
    Ok(())
}
