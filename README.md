# Wisp

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%2F11-blue.svg)](#status)
[![Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)](https://www.rust-lang.org/)
[![Downloads](https://img.shields.io/github/downloads/Nishantsingh45/wisp/total)](https://github.com/Nishantsingh45/wisp/releases)

A lightweight, native-Rust local dictation tool for Windows. Push-to-talk a
hotkey, speak, release — your transcript is pasted into whichever app you're
typing in. **Everything runs locally; no audio leaves your machine.**

The Cargo crate is `wisp-rs`; the executable is `wisp.exe`.

The primary goal of this project is to **work well on ordinary Windows
laptops** — Intel/AMD integrated GPUs and even pure-CPU machines without a
discrete graphics card. Discrete GPUs (including NVIDIA) are also fully
supported and faster, but they are not required. If you're on a typical
Windows laptop with no GPU drama, this is built for you.

- **Engine:** [whisper.cpp](https://github.com/ggerganov/whisper.cpp) via
  [`whisper-rs`](https://github.com/tazz4843/whisper-rs).
- **Footprint:** ~240 MB on disk, ~50 MB RAM when long-idle (model evicted),
  ~690 MB peak during transcription. Measured numbers are below.
- **Status:** v0.1, Windows-first. Cross-platform is on the roadmap.

## Privacy

Wisp is fully offline. Specifically:

- **No network calls during dictation.** Audio is captured by your mic, run
  through Whisper locally, and pasted into the focused window. Nothing
  leaves the machine.
- **No telemetry, no analytics, no crash reporting.** The only thing Wisp
  writes is a local log file at `%LOCALAPPDATA%\wisp\data\wisp.log` for
  your own debugging.
- **The only network access** is the one-time model download via
  `scripts/download-model.ps1` (or the bundled model in the pre-built zip).
  After install, you can put Wisp on an air-gapped machine and it works
  the same.
- **Open source under MIT** — you can audit every line yourself.

## What you need

- A **Windows 10 or 11 x64** machine.
- A **microphone** (built-in laptop mic is fine).
- ~**240 MB of free disk space** for the binary + bundled model.
- ~**700 MB of free RAM** when actively transcribing (drops to ~50 MB
  after 10 min idle — see [Footprint](#footprint-measured) below).
- **Internet** for the one-time model download (~190 MB). Not needed
  after that.

You do **not** need: a GPU, an account, an API key, or admin rights.

## Status

| | |
|---|---|
| Platforms | Windows 10/11 (x64) |
| Hardware | CPU-only fully supported. Integrated GPU (Intel Iris Xe / Arc, AMD APUs) supported via Vulkan. Discrete GPUs (AMD & **NVIDIA**) supported via Vulkan or CUDA. |
| Model | Whisper small (q5_1 quant), ~190 MB |
| License | MIT |
| Distribution | Build from source. Pre-built binaries on the v0.2 roadmap. |

## Hardware support

This project is GPU-agnostic. Pick the build flag that matches your machine:

| Your hardware | Recommended build | Why |
|---|---|---|
| Any Windows laptop, no discrete GPU, no GPU SDK installed | `cargo build --release` (CPU-only) | Zero setup. Inference is slower but acceptable on small models. |
| Intel iGPU (Iris Xe / Arc), AMD iGPU, AMD discrete | `cargo build --release --features vulkan` | Vulkan is generic GPU compute — works on every modern Windows GPU. Big speed-up over CPU. |
| **NVIDIA discrete (GTX/RTX)** | `cargo build --release --features vulkan` *(works fine)* **or** `cargo build --release --features cuda` *(maximum speed)* | NVIDIA cards are fully supported through Vulkan; CUDA gives you the absolute fastest inference but requires the CUDA toolkit at build time. |

The release log writes a `backend=…` field at startup so you can confirm
which backend the binary is actually using on your machine. See
[A/B comparing GPU backends](#ab-comparing-gpu-backends) below for how to
benchmark.

## Install

### Recommended: download a pre-built zip

The fastest path — no toolchain, no clone, no scripts.

1. Grab the latest `wisp-<version>-windows-x64.zip` (~240 MB; binary plus
   the bundled Whisper-small model) from the
   [Releases page](https://github.com/Nishantsingh45/wisp/releases).
2. Extract it anywhere you like (e.g. `C:\Users\<you>\Wisp\`).
3. Double-click `wisp.exe`.

The first launch loads the model and warms up the engine (~3 s) before
the hotkey becomes responsive. After that, hold **Ctrl + `** (Ctrl +
backquote) and speak — see [Usage](#usage).

> **First-run warning from Windows SmartScreen:** because Wisp is not
> code-signed yet (signing certificates cost money), Windows may show
> "Windows protected your PC" the first time you run it. Click **More
> info → Run anyway**. The MSI installer planned for v0.2 will resolve
> this once signing is set up.

### Alternative: build from source

For contributors and anyone who wants a CPU-only or CUDA build instead of
the default Vulkan release.

#### 1. Install the prerequisites (one-time)

1. **Rust toolchain** — `rustup-init.exe` from [rustup.rs](https://rustup.rs).
2. **Visual Studio 2022 Build Tools** with the **Desktop development with
   C++** workload — needed so `cmake` can build `whisper.cpp` and `cpal` can
   link to WASAPI. Get it from
   [visualstudio.microsoft.com](https://visualstudio.microsoft.com/downloads/)
   under "Tools for Visual Studio" → "Build Tools for Visual Studio 2022".
3. **CMake** — if it didn't ship with VS Build Tools, install it separately
   from [cmake.org](https://cmake.org/download/) and add it to PATH.
4. *(Optional, for GPU acceleration)* **Vulkan SDK** —
   [vulkan.lunarg.com](https://vulkan.lunarg.com/sdk/home#windows). Only
   needed if you build with `--features vulkan`.

Verify:

```powershell
rustc --version
cargo --version
cmake --version
```

#### 2. Clone and download the model

```powershell
git clone https://github.com/Nishantsingh45/wisp.git
cd wisp
powershell -ExecutionPolicy Bypass -File .\scripts\download-model.ps1
```

The script fetches `ggml-small-q5_1.bin` (~190 MB) into `./models/` and
checks the SHA-256.

#### 3. Build

CPU-only (works without any GPU SDK):

```powershell
cargo build --release
```

With Vulkan GPU acceleration:

```powershell
cargo build --release --features vulkan
```

The release binary lands at `.\target\release\wisp.exe`.

> **Tip:** if the build dies with `FileTracker : error FTK1011` mid-link,
> you've hit Windows' MAX_PATH limit inside whisper.cpp's nested shader-gen
> sub-build. Set a short target dir and rebuild:
> ```powershell
> $env:CARGO_TARGET_DIR = "C:\b"
> cargo build --release --features vulkan
> ```
> The exe then lands at `C:\b\release\wisp.exe`.

#### 4. Run

Double-click the exe, or run it from a terminal. The icon appears in the
system tray.

### How releases are built

There's a [GitHub Actions workflow](.github/workflows/release.yml) that
runs on every `v*` tag push. It builds with Vulkan, downloads the model,
and packages everything into a versioned zip attached to a GitHub
Release. To cut a release as a maintainer:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

The workflow can also be triggered manually (`workflow_dispatch`) to
verify a build without publishing — the resulting zip ends up as a
14-day workflow artifact rather than a Release asset.

## Usage

1. Hold **Ctrl + ` ** (Ctrl + Backquote) and speak.
2. Release the hotkey.
3. The transcript pastes into whichever app currently has keyboard focus.

While you're holding the hotkey, a thin 180×3 strip appears at the bottom of
your primary monitor. The strip's highlight slides back-and-forth to show
state:

- **Red** — recording
- **Blue** — transcribing
- **Hidden** — done (your text has been pasted), or idle

The hotkey is configurable; see [Configuration](#configuration).

## Stopping & uninstalling

- **Stop the app:** right-click the tray icon → **Quit**.
- **Uninstall:** delete the `wisp.exe` (and the `models/` folder if
  you want to reclaim the ~190 MB), then optionally clear:
  - `%APPDATA%\wisp\` (your config)
  - `%LOCALAPPDATA%\wisp\` (the log file)

There's no installer, so there's nothing to "uninstall" via Add/Remove
Programs.

## Configuration

A defaults file is auto-created on first run at
`%APPDATA%\wisp\config\config.toml`. Edit it and restart the app.

```toml
hotkey = "Ctrl+Backquote"           # any global-hotkey-parseable chord
model_path = "models/ggml-small-q5_1.bin"
language = "auto"                   # or "en", "es", "fr", …
silence_ms = 800                    # reserved; auto-stop on silence is not yet wired
idle_evict_secs = 600               # drop the model from RAM after N seconds idle (0 disables)
show_success_notification = false   # Windows toast on each successful dictation
```

### Hotkey notes

- The chord must contain at least one non-modifier key — the parser rejects
  modifier-only combos like `Ctrl+Alt`.
- Modifier names: `Ctrl`/`Control`, `Alt`, `Shift`, `Super` (the Windows key).
  `Win` is *not* accepted by the parser; use `Super`.
- Solid two-key alternatives if `Ctrl+Backquote` clashes for you:
  `Alt+Backquote`, `Ctrl+Period`, `Ctrl+Apostrophe`, `Ctrl+Slash`.
  Avoid `Alt+Space` (Windows reserves it for the focused window's menu).

### Idle eviction

After `idle_evict_secs` of inactivity, the model is dropped from RAM and
working-set drops to ~50 MB. The next hotkey press lazy-loads the model
(~1 s) and the **first** dictation after eviction is slower than steady-state
because the GPU shader cache hasn't been re-warmed. Subsequent dictations
return to normal speed. Set `idle_evict_secs = 0` to disable eviction
entirely (model stays loaded forever).

## Footprint (measured)

Below are **real, reproducible numbers** from the most recent build, taken
on a Windows 11 + Intel Core Ultra 5 210H + Vulkan setup. To get the same
numbers on your hardware, set `OPENWHISPR_METRICS=1` and check
`%LOCALAPPDATA%\wisp\data\wisp.log` — every line below
appears verbatim there.

| State | RSS (working set) | Private bytes |
|---|---|---|
| Cold start (process up, model not yet loaded) | **11 MB** | 2 MB |
| Long idle (model evicted after 10 min inactivity) | **44 MB** *(Task Manager, after Windows working-set trim)* | low tens |
| Active idle (model warm, between dictations) | **646 MB** | 1042 MB |
| Peak during transcription | **687 MB** | 1070 MB |
| Per-inference RAM growth above warm idle | +42 MB | +28 MB |
| Disk install (binary + model) | **240 MB** | — |

**Read this for the honest take:** RSS (working set) is what shows up in
Task Manager and is the number that matters for "does this app use too
much RAM". The much-larger "private bytes" figure is mostly Vulkan
reserving GPU address space without committing it to physical memory —
it's bookkeeping, not actual usage.

### How does this compare to the original Electron OpenWhispr?

| Metric | Wisp (this project, **measured**) | OpenWhispr Electron (estimated) | Reduction |
|---|---|---|---|
| Disk install | 240 MB | 800 MB – 1 GB | ~70% smaller |
| Cold start RAM | 11 MB | 200–400 MB | ~95% less |
| Long idle (after eviction) | 44 MB | ~400–600 MB (Electron has no eviction) | ~90% less |
| Active idle RAM | 646 MB | 800 MB – 1.2 GB | ~30–45% less |
| Peak transcription RAM | 687 MB | 1.5 – 2.2 GB | ~55–70% less |

> **Sourcing note (please read before quoting these numbers):** the
> Wisp column is directly measured on the project author's machine. The
> OpenWhispr Electron column is **not** a side-by-side measurement —
> those numbers reflect typical 2025-era Electron + Whisper overhead and
> should not be cited as authoritative head-to-head benchmarks. If
> you've measured the original OpenWhispr alongside Wisp, please open
> an issue with your numbers and we'll update the table with first-party
> data.

### Is this idle RAM number "good"?

The honest answer is "good but not great, and easy to make great in
practice":

- **646 MB active idle is higher than the original v0.1 plan target of
  300–400 MB.** The cost comes from Vulkan reserving shaders, command
  buffers, and GPU memory arenas at model load time. A pure-CPU build
  drops this to roughly 250 MB at the cost of slower inference.
- **It's still 30–45% smaller than Electron-based dictation tools**, even
  in the worst-case "model is loaded and waiting" state.
- **Idle eviction (already shipped in v0.1) cuts effective idle RAM to
  44 MB after 10 minutes of not dictating** (verified in Task Manager on
  the project author's machine). If you press the hotkey occasionally
  during the day rather than constantly, the long-idle number is what
  you'll spend most of your time at — and 44 MB is in "ignorable"
  territory: less than the average open browser tab, less than
  practically any open document.

If you want the smallest possible footprint and don't mind slightly
slower inference, build with no GPU features (`cargo build --release`)
instead of `--features vulkan`. The same idle eviction trick still fires.

## Architecture

```
hotkey (global-hotkey)
   │
   ▼
recorder (cpal / WASAPI) ─► ringbuf ─► pipeline (resample + VAD silence trim)
                                                │
                                                ▼
                                  engine::Whisper (whisper-rs, CPU or Vulkan)
                                                │
                                                ▼
                                  inject (clipboard + Ctrl+V)
```

- The engine + recorder live on a dedicated worker thread. Vulkan device
  contexts have thread affinity on Windows; crossing threads serializes
  through kernel mode and tanks performance, so we keep them pinned.
- The audio pipeline trims leading/trailing silence with `webrtc-vad` before
  feeding samples to whisper, which cuts wasted inference time.
- The overlay window is always-on-top, transparent, click-through, and only
  visible while recording or transcribing.

## Roadmap

Ordered by intended sequence:

1. **Model picker.** Let users choose between Whisper tiny / base / small /
   medium for the accuracy-vs-speed tradeoff that fits their machine.
   Auto-download on first launch with progress shown in the overlay,
   replacing the manual PowerShell script.
2. **NVIDIA Parakeet** as a second engine (English-only, ~3× faster than
   Whisper-small at comparable WER). Plugs into the existing `Engine` trait
   alongside Whisper; users select per-language.
3. **macOS launch.** Mostly portable code already; the work is platform
   packaging + CoreML acceleration via whisper.cpp's CoreML backend.
4. **Linux launch.** Same shape — portable code + Vulkan/CPU.
5. **Other improvements** (lower priority, no fixed order):
   - GitHub Actions release pipeline (pre-built `.exe` so end users skip
     the toolchain).
   - Streaming transcription (chunked rolling-window) for sub-second
     end-of-utterance latency on long dictations.
   - Settings UI accessible from the tray menu.
   - Optional Intel-specific acceleration (OpenVINO / SYCL) for Intel Core
     Ultra laptops, where vendor-tuned kernels beat generic Vulkan.

## Developer notes

### Resource metrics

To measure RAM, install footprint, and per-stage timing on your hardware,
launch with `OPENWHISPR_METRICS=1` set in the environment:

```powershell
$env:OPENWHISPR_METRICS = "1"
.\target\release\wisp.exe
```

When unset, no metrics-related log lines are emitted (the env var is checked
once at startup). The full log lives at
`%LOCALAPPDATA%\wisp\data\wisp.log` either way.

Log lines you'll see when metrics are on:

```
disk         exe_mb=58.6 model_mb=181.3 total_mb=239.9
ram          phase="startup"          rss_mb=11   private_mb=2
ram          phase="engine_warm"      rss_mb=646  private_mb=1042
ram          phase="recording_start"  rss_mb=649  …
ram          phase="transcribe_start" rss_mb=660  …
ram          phase="transcribe_done"  rss_mb=677  peak_rss_mb=687  peak_private_mb=1070
ram          phase="after_idle_evict" rss_mb=…
transcribed  resample_ms=8 infer_ms=2896 paste_ms=2 total_ms=2906 chars=10
```

### A/B comparing GPU backends

The release log writes a `backend="…"` field on the model-load line so you
can confirm which acceleration path your binary was compiled against. To
compare, build with each feature in turn and dictate the same sentence
three times, averaging the `infer_ms` values:

```powershell
cargo build --release                           # CPU
cargo build --release --features vulkan         # Vulkan
cargo build --release --features cuda           # NVIDIA only
```

If the new backend wins by less than ~10%, the extra runtime DLLs (when
applicable) probably aren't worth shipping for your hardware.

## Troubleshooting

**Hotkey doesn't seem to work.**
Another app may have grabbed the same global hotkey first. Try
`Alt+Backquote` or `Ctrl+Period` in `%APPDATA%\wisp\config\config.toml` and
restart the app. The log at `%LOCALAPPDATA%\wisp\data\wisp.log` will show
`failed to register global hotkey` if registration failed.

**Windows SmartScreen warning on first launch.**
Wisp is not code-signed yet (signing certificates cost money). Click
**More info → Run anyway**. Code signing is on the roadmap.

**Transcript pastes into the wrong app.**
Wisp pastes into whichever window has keyboard focus when you release the
hotkey. If you alt-tabbed mid-dictation, the focus moved with you. Keep
the target window focused while you speak.

**Transcript is empty / silent dictation.**
Check the mic level in Windows Settings → Sound, and make sure the right
input device is the system default. Wisp records from the OS default mic
and trims leading/trailing silence with VAD — if input level is too low
the trim removes everything.

**Transcript looks garbled or in the wrong language.**
Set `language = "en"` (or your language code) in
`%APPDATA%\wisp\config\config.toml`. Whisper auto-detect (`"auto"`) can
misfire on short clips.

**Build fails with `FileTracker : error FTK1011` mid-link.**
Windows MAX_PATH limit inside whisper.cpp's nested shader build. Set a
short target dir and rebuild — see the tip in
[Build from source](#alternative-build-from-source).

**RAM usage looks shockingly high in Task Manager (~1 GB private bytes).**
Most of that is Vulkan reserving GPU address space without actually using
physical memory. The number that matters for "is this app heavy" is the
Working Set / RSS column, not Private Bytes — see
[Footprint](#footprint-measured) for the honest take.

**Where are my logs / config?**
- Config: `%APPDATA%\wisp\config\config.toml`
- Log:   `%LOCALAPPDATA%\wisp\data\wisp.log`

If your problem isn't in this list, please open an issue with the relevant
log lines, your Windows version, GPU, and the build flags you used.

## Known limitations (v0.1)

Things that aren't in the v0.1 release — by design, not by oversight:

- **Windows only.** macOS and Linux are on the roadmap but not yet wired up.
- **No streaming transcription.** Wisp transcribes after you release the
  hotkey, not in real time. End-of-utterance latency on a 10-second clip
  is a few hundred ms; on long dictations it can grow. Streaming is on
  the roadmap.
- **One model, no in-app picker.** Whisper-small q5_1 is bundled. Switching
  to tiny/base/medium means swapping the file in `models/` and editing
  `config.toml`. A picker UI is planned.
- **English-tuned defaults.** The model is multilingual but auto-detect
  on very short clips can misfire — set `language = "en"` (or your
  language code) explicitly for best results.
- **No code signing.** Windows SmartScreen will warn on first launch.
- **No installer / auto-update.** Drop-the-zip-in-a-folder install only.
  An MSI installer is on the roadmap.
- **No settings UI.** Config is edited via the TOML file, not via the
  tray menu.
- **No auto-stop on silence.** The `silence_ms` config field is reserved
  but not yet wired up; recording stops only on hotkey release.
- **One concurrent dictation.** If you press the hotkey again while a
  transcription is still running, the new request queues behind it.

## Contributing

This is an early-stage project. Issues and PRs are welcome — please open an
issue first for non-trivial changes so we can discuss scope before you write
code. Small fixes (typos, obvious bugs) can go straight to a PR.

For local builds, follow the [Build from source](#alternative-build-from-source)
steps above. Run `cargo fmt` and `cargo clippy --all-targets` before pushing.

## Acknowledgements

Wisp stands on the shoulders of these excellent projects — please go star
them too:

- [**whisper.cpp**](https://github.com/ggerganov/whisper.cpp) by Georgi
  Gerganov — the C/C++ inference engine that does all the actual work.
- [**whisper-rs**](https://github.com/tazz4843/whisper-rs) — Rust bindings
  to whisper.cpp.
- [**OpenAI Whisper**](https://github.com/openai/whisper) — the original
  model and research.
- [**OpenWhispr**](https://github.com/OpenWhispr/openwhispr) — the
  Electron-based dictation tool that inspired this Rust rewrite.
- The Rust audio + windowing crates: `cpal`, `tao`, `tray-icon`,
  `global-hotkey`, `softbuffer`, `tiny-skia`, and many others (see
  `Cargo.toml`).

## Downloads

![Total downloads over time](https://raw.githubusercontent.com/Nishantsingh45/wisp/stats/downloads.svg)

## License

MIT — see [`LICENSE`](LICENSE).

The bundled Whisper model weights (`ggml-small-q5_1.bin`) are MIT-licensed
by OpenAI and redistributed via [Hugging Face](https://huggingface.co/ggerganov/whisper.cpp).
