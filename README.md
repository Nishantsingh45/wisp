# Wisp

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%2F11-blue.svg)](#install)
[![Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)](https://www.rust-lang.org/)
[![Downloads](https://img.shields.io/github/downloads/Nishantsingh45/wisp/total)](https://github.com/Nishantsingh45/wisp/releases)

Free, offline voice typing for Windows. Hold **Ctrl + `**, speak, and see your words as you talk. Release, and the text
is pasted into the app you are in.

- **Fast:** text about half a second after you release. It recognizes speech while you are still talking.
- **Small:** under 3 MB of memory when idle, about 65 MB while you dictate. No GPU needed.
- **English and Hindi included**, plus Marathi, Urdu, Russian and Ukrainian.
- **Private:** nothing you say leaves your PC. No account, no telemetry, no network access.

## Why Wisp

Typing by voice should not need a subscription, a cloud service or a powerful PC. Wisp began with that goal: private
dictation that works well on an ordinary Windows laptop.

**Version 0.1** proved the idea. It ran OpenAI's Whisper model on your own machine, with a hotkey and a paste, and
nothing left the PC. But Whisper is a big model for a small laptop. It started working only after you stopped talking,
so every sentence ended with a wait. It needed hundreds of MB of memory, and it was weak in Hindi.

**Version 0.2** keeps the goal and changes the engine. [TinyASR](https://github.com/dkaraush/tinyasr) is small enough to
listen along on the CPU, so your words appear while you speak and little is left to do when you release. We rebuilt the
app around it, talking to Windows directly, to keep everything else as small as the model.

| | 0.1 (Whisper) | 0.2 (TinyASR) |
|---|---|---|
| Text appears | after you release | **while you speak** |
| Wait after release, 4 to 15 s of English | 2.5 to 5 s | **0.4 to 0.8 s** |
| Download | 199 MB | **68 MB** |
| Memory, idle | about 50 MB | **under 3 MB** |
| Memory, peak | about 690 MB | **90 to 125 MB** |
| Wrong words, English | 7.0% | 7.0% |
| Wrong words, Hindi | 66.3% | **10.4%** |
| Custom words | no | **yes** |
| Languages | **about 99** | 6 |
| Detects the language | **yes** | no, choose it in the tray menu |

<sub>Speed and accuracy: 36 English and 24 Hindi clips of read speech (FLEURS) on an Intel Core 5 210H laptop on battery.
0.1 used its default settings, detecting the language itself, with the Vulkan build; 0.2 was told the language and used
only the CPU.</sub>

If you need another language or automatic detection, [v0.1.0](https://github.com/Nishantsingh45/wisp/releases/tag/v0.1.0)
is still available, but no longer developed.

## Install

1. Download the latest zip from the [Releases page](https://github.com/Nishantsingh45/wisp/releases).
2. Extract it anywhere you like.
3. Run `wisp.exe`. Its icon appears near the clock, maybe under the **^** arrow.

Wisp is not code-signed, so Windows may show "Windows protected your PC" the first time. Click **More info**, then
**Run anyway**.

To uninstall, turn off **Start with Windows**, quit Wisp and delete its folder. Settings are in `%APPDATA%\wisp` and the
log is in `%LOCALAPPDATA%\wisp`.

## Use

- Hold the hotkey, wait for "Listening…", and speak. Release to paste.
- Click the tray icon to choose the language. Wisp recognizes **one language at a time**: there is no automatic
  detection, and sentences that mix Hindi and English come out less well.
- **Start with Windows** in the same menu starts it when you sign in.
- The transcript stays on the clipboard, replacing what was there.

### Custom words

**Custom words…** in the tray menu opens a list of your own words. Put in names and jargon that come out wrong, one per
line, spelled the way you want them:

```text
AeroChat
Supabase
cooper netties = Kubernetes
```

Wisp favors these words and writes them as you did. The last form is for a word that still comes out wrong: what was
typed, then what you want. Save the file and the next dictation uses it. Up to 64 words are favored. Leave out everyday
words: they make other words come out worse.

### Settings

`%APPDATA%\wisp\config.toml`, written on first run. Restart Wisp after editing.

| Key | Default | |
|---|---|---|
| `hotkey` | `Ctrl+Backquote` | For example `Ctrl+Alt+Space` or `F9` |
| `language` | `en` | Also in the tray menu |
| `threads` | `4` | `2` uses a little less memory and is somewhat slower |
| `unload_after_secs` | `60` | Free the speech model after this idle time. It loads again while you speak. `0` keeps it loaded |
| `show_live_text` | `true` | `false`: the caption shows only that it is listening |

The log, `%LOCALAPPDATA%\wisp\wisp.log`, has timings and memory use, never your text.

## Build from source

Needs [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```powershell
git clone https://github.com/Nishantsingh45/wisp.git
cd wisp
powershell -ExecutionPolicy Bypass -File .\scripts\download-models.ps1 -Hindi   # without -Hindi: English pack only
cargo build --release
.\target\release\wisp.exe
```

`scripts\package.ps1` builds the release zip. To try the recognizer on a 16 kHz mono 16-bit WAV file:
`cargo run --release --example transcribe -- --live en clip.wav`

## Downloads

![Total downloads over time](https://raw.githubusercontent.com/Nishantsingh45/wisp/stats/downloads.svg)

## License

MIT, see [LICENSE](LICENSE). Speech recognition is [TinyASR](https://github.com/dkaraush/tinyasr): code and models are
Apache-2.0. Silero VAD is MIT.
