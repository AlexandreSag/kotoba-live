<p align="center">
  <img src="assets/icon.svg" width="88" height="88" alt="Kotoba Live">
</p>

<h1 align="center">Kotoba Live</h1>

<p align="center">
  <strong>Local-first transcription, translation and subtitling.</strong><br>
  Live bilingual subtitles over any video, game or browser — and a complete subtitle studio for your files.<br>
  Everything runs on your machine. No account, no subscription, no cloud API.
</p>

<p align="center">
  <img src="docs/screenshots/live.png" alt="Kotoba Live — Live transcription with bilingual subtitles" width="900">
</p>

## Highlights

- **Live transcription & translation** of your microphone **or system audio** (what is playing
  on your computer), with automatic spoken-language detection, bilingual segments and an
  always-on-top, transparent, draggable subtitle overlay.
- **File studio** — import audio or video, transcribe, translate, edit with a synchronized
  video player, export to **SRT, VTT, TXT or JSON**, and **burn subtitles** into a video copy
  with the same visual style as the overlay.
- **Japanese mode** — kanji + kana, hiragana-only or katakana-only reading, with Japanese
  source and translation packs.
- **On-demand model manager** — 53 verified packs (TinyASR v10 speech models, OPUS-MT and
  M2M100 translation models, VAD/LID/punctuation engines) downloaded only when you ask for
  them. Once installed, the app works fully offline.
- **Private by design** — audio, transcripts, history and models never leave the machine.
  Model downloads and update checks use the network. Inference works offline.
- **Premium interface** — a warm “Sumi & Vermilion” design language built around one
  unified **Fuji Caption** mark (rising sun, Mount Fuji, bilingual caption cards) on every
  surface — app icon, splash screen, title bar and favicon — in light and dark themes,
  French / English / Japanese UI, keyboard-first, with Lucide icons and fluid motion.
- **Native speed** — Rust engine, TinyASR INT4 SIMD recognition (~20–40× faster than real
  time on CPU after load), ONNX Runtime translation with optional GPU acceleration
  (DirectML on Windows, CUDA builds on Linux — 2.0–2.7× faster warm translation measured on
  an RTX 3060), bundled FFmpeg sidecars.
- **Signed in-app updates** — from 0.2.0, Kotoba Live checks the public GitHub release feed
  at startup and installs new versions from Settings after verifying their minisign
  signature.

## Screenshots

| Guided setup (first run) | Live (dark) |
| --- | --- |
| ![Guided setup](docs/screenshots/setup.png) | ![Live dark](docs/screenshots/live-dark.png) |

| Import & file pipeline | Transcript editor |
| --- | --- |
| ![Import](docs/screenshots/import.png) | ![Editor](docs/screenshots/editor.png) |

| Model manager | Settings |
| --- | --- |
| ![Models](docs/screenshots/models.png) | ![Settings](docs/screenshots/settings.png) |

| History | Signed updates |
| --- | --- |
| ![History](docs/screenshots/history.png) | ![Updates](docs/screenshots/updates.png) |

> Screenshots are captured from the real Linux build running under Xvfb with real models.

## Features in detail

### Live

- Capture from a **microphone** or **system audio**. On Linux, PulseAudio/PipeWire monitor
  sources are discovered automatically; on Windows/macOS, CPAL loopback capture is used
  (WASAPI loopback, CoreAudio process loopback). On Windows, transient WASAPI buffer
  discontinuities (when playback starts, pauses or seeks) are ignored so the session keeps
  running; to subtitle a video playing in the browser, pick **System audio** as the source.
- Automatic language identification (`engine-lid`) or a pinned language, beam width,
  context/hotword phrases, and automatic Japanese script handling. Automatic detection
  only picks among the **installed** speech models and the Live page lists them; when the
  speech is clearly in another language, the session stops with a message naming it and a
  shortcut to the Models page (for example Japanese with only French/English installed).
- Streaming partial transcript with live translation of the current cue and of finished
  lines; input level meter; timer and latency diagnostics. Translation is asynchronous
  (obsolete intermediate texts are dropped, models are preloaded before the session
  starts) and offers three profiles in Settings: **Fast**, **Balanced** and **High
  quality**. Japanese is segmented per sentence and per readable cue, with subtitle timing
  interpolated from live partial updates.
- **Subtitle overlay**: separate transparent, frameless, always-on-top window positioned
  bottom-centre by default. Drag it anywhere; toggle **click-through** so clicks reach the
  video, game or browser behind it. When idle it shows a styled sample of your current
  subtitle look.
- Session summary with duration, processing time, segment count and a shortcut to open the
  transcript in the editor.

### Import & editor

- Drag and drop (or pick) audio and video files — MP3, WAV, M4A, AAC, FLAC, OGG, Opus, WMA,
  MP4, MKV, MOV, WebM, AVI, M4V, TS, MPG, WMV, FLV.
- Probe panel with container, codecs, resolution, frame rate, sample rate, duration and size.
- Options: title, source language (auto or fixed), target language, Japanese script,
  bilingual mode, quality (fast / balanced / high, beam 1 / 4 / 5) and context phrases.
- Background job with phase-by-phase progress, ETA and cancellation; transcripts are saved
  to local history automatically.
- Editor with a **synchronized video player** (or audio waveform), scrubber, playback speed,
  active-segment highlighting, follow-playhead, editable timestamps (`MM:SS.mmm`), inline
  source and translation editing, add/delete segments, dirty-state tracking and `Ctrl/Cmd+S`.
- **Export** to SRT, VTT, TXT or JSON — source only, translation only, or bilingual — via
  the native save dialog.
- **Burn-in**: hardsub a video copy in source, translation or bilingual mode, with CRF
  quality choice and CPU (x264) or hardware encoders (NVENC, Quick Sync, AMF, VideoToolbox)
  when the bundled FFmpeg reports them.

### Models, history, settings

- **Model manager & guided setup**: on first launch with no models installed, the app opens
  the Models page with a welcome panel: pick your languages (Français, English, 日本語,
  Español, Deutsch, 中文, Русский) and **Install everything** downloads every required engine,
  speech and translation pack (direct pairs, or both legs of the English pivot) in one
  batch with a live per-pack plan, overall progress and cancel. A **Quick setup** banner
  reopens the same panel whenever models are already installed. Individual packs remain
  available below with storage ring, search and filters, size and language chips, speed/ETA
  progress, SHA-256 verification, extraction states, cancellation and confirmed removal.
- **History**: local SQLite store with stats, search, source/target info, reopen in editor,
  delete.
- **Settings**: theme (light / dark / system), interface language, subtitle appearance
  (font, size, colours, background colour and opacity, position, shadow, Japanese script)
  with a live preview stage, overlay defaults, live capture defaults, translation
  device/threads/cache, rebindable global shortcuts, storage paths and “clear history”.
- Model display names, metadata and sources are documented in [docs/MODELS.md](docs/MODELS.md).

### Global shortcuts

| Action | Default |
| --- | --- |
| Start / stop live transcription | `Ctrl/Cmd + Shift + L` |
| Show / hide subtitle overlay | `Ctrl/Cmd + Shift + O` |
| Toggle overlay click-through | `Ctrl/Cmd + Shift + T` |
| Show / hide main window | `Ctrl/Cmd + Shift + K` |
| Editor: play / pause · save | `Space` · `Ctrl/Cmd + S` |

All four global shortcuts can be re-recorded in Settings → Shortcuts.

## Using Kotoba Live

### 1. Install

**Linux (built and verified here)** — a Debian package is produced by the release build:

```bash
sudo apt install ./artifacts/Kotoba.Live_0.2.3_amd64.deb
kotoba-live
```

The package installs the app, the `kotoba-live` binary and bundled `ffmpeg` / `ffprobe`
sidecars (≈68 MiB download, ≈186 MB installed) and declares its runtime dependencies
(WebKitGTK 4.1, GTK 3, PulseAudio/ALSA libraries, GStreamer codecs for video playback).
A self-contained `Kotoba.Live_0.2.3_amd64.AppImage` (≈136 MiB) is produced by the same
build. Both are attached to the public release `v0.2.3` together with the update
signatures and `latest.json`.

**Windows** — the NSIS installer `Kotoba.Live_0.2.3_x64-setup.exe` (≈340 MiB) is built by
the release workflow (`.github/workflows/release.yml`, `platform=windows`) and attached to
the public GitHub release `v0.2.3` (a copy is kept in `artifacts/`). It installs per-user
with French, English and Japanese installer languages and bundles `kotoba-live.exe`,
`ffmpeg.exe`, `ffprobe.exe`, `DirectML.dll` (imported by the statically linked ONNX
Runtime), the Microsoft Visual C++ runtime DLLs (`msvcp140.dll`, `msvcp140_1.dll`,
`vcruntime140.dll`, `vcruntime140_1.dll`) right next to the executable, and the offline
WebView2 runtime installer. Setup therefore works without a network connection and without
a pre-installed Visual C++ Redistributable. It is compiled with the `gpu-directml` feature,
so translation uses DirectML when a compatible GPU is present and falls back to the CPU
automatically. The setup program embeds the Fuji Caption icon
(`bundle.windows.nsis.installerIcon`), the uninstaller is pointed at the same icon
(`uninstallerIcon`), and the installed `kotoba-live.exe` embeds it as well. See
[Platform status](#platform-status).

**macOS** — the `.app`/`.dmg` bundles for Apple Silicon and Intel are configured in
`src-tauri/tauri.conf.json` and built by the same workflow (`platform=macos` or a `v*`
tag); they were not compiled or run in this Linux-only environment.

### 2. Install models (first run)

Kotoba Live ships no models inside the installer. On first launch, the app opens the
**Models** page with a welcome panel: select your languages (for example Français, English
and 日本語) and press **Install everything**. The plan lists every pack that will be
downloaded — the three engine packs (`engine-vad`, `engine-lid`, `engine-para`, ≈6.5 MB),
one speech pack per language (`asr-fr-de`, `asr-en-es-it-pt`, `asr-ja`, 32–39 MB each) and
the direct or English-pivot translation packs (`tr-fr-en`, `tr-en-fr`, `tr-ja-en`,
`tr-en-ja`, 235–640 MB) — with total size and live progress. A full FR/EN/JA setup is
≈1.46 GB; FR↔EN alone is ≈540 MB. You can also dismiss the panel and install packs one by
one from the catalogue below.

Downloads are verified per file with SHA-256, resume by skipping already-valid files, and
can be removed at any time. If Hugging Face is unreachable, the downloader automatically
retries on `hf-mirror.com` (still SHA-256-checked); proxy environment variables and the
Windows system proxy are honoured. After installation you can disconnect from the network:
transcription, translation, export and burn-in stay fully local.

### 3. Go live or import a file

- **Live**: choose microphone or system audio, source = automatic, pick a target language
  and press *Start* (`Ctrl/Cmd + Shift + L`). Show the overlay with `Ctrl/Cmd + Shift + O`;
  drag it over your video and press `Ctrl/Cmd + Shift + T` to let clicks pass through.
- **Import**: drop a file, confirm language/translation options and follow the job. The
  transcript opens in the **Editor**, where you can refine it, export subtitles or burn
  them into the video.

### Names and optional Studio engines

In Settings → Live, enter comma-separated names before starting. Optional Japanese
session memory boosts repeated katakana terms after two separate commits. It never
writes learned terms to disk. A hint can still be ignored by the recognizer.

Import streams audio in bounded blocks. Standard profiles use TinyASR and OPUS-MT.
For difficult dialogue, try **faster-whisper** with a local model directory or
**Qwen3-ASR** with a local model GGUF and its matching `mmproj` beside it, both through
llama-server. For direct contextual translation, choose **Studio**, a target language
and a GGUF chat model. Hy-MT3 files automatically use their native single-cue prompt
and glossary; other chat models keep the JSON contextual pipeline. These optional
engines require [local setup](docs/MODELS.md#optional-studio-engines-04). Qwen3-ASR
estimates cue timestamps over 30-second audio windows (no word-level aligner yet).
Studio checks names across the file and uses nearby dialogue. It also reviews cues
whose translation copies a neighbouring cue and re-translates only those suspicious
lines. Review the result against the original before export. See the
[measured comparison](docs/BENCHMARKS.md).

### Data directory

Settings, history and models live in the platform application-data directory for
`com.kotobalive.app` (for example `~/.local/share/com.kotobalive.app` on Linux). Set
`KOTOBA_DATA_DIR` to use a custom directory for both the app and the CLI.

## Updates and releases

Kotoba Live publishes signed releases on the public GitHub repository
<https://github.com/AlexandreSag/kotoba-live/releases> (latest:
<https://github.com/AlexandreSag/kotoba-live/releases/latest>). Every build from
**0.2.0** on:

- checks `https://github.com/AlexandreSag/kotoba-live/releases/latest/download/latest.json`
  silently at startup — an available update shows a toast and a dot on the Settings entry,
  and nothing is installed without user consent;
- exposes **Settings → Mises à jour** with the current version, a manual *Check for
  updates* button, the release notes and a download progress bar;
- downloads the platform installer, verifies its minisign signature against the public key
  embedded in `src-tauri/tauri.conf.json` (`requireSignedVersion` also rejects a signature
  issued for a different version) and installs it: passive NSIS installer on Windows,
  `.deb` or AppImage on Linux, `.app` archive on macOS — then restarts the app.

Published releases: **v0.4.2** (Qwen3-ASR engine via llama.cpp in Import and CLI, Hy-MT3 native Studio translation with cue-scoped glossary), **v0.4.1** (stable overlay lines across split TinyASR commits, `kotoba retranslate` CLI and Studio review of copied neighbouring cues), **v0.4.0** (streamed imports, timed words, live vocabulary and optional local Studio engines), **v0.3.1** (GPU translation sessions cap CPU-fallback
threads for lower live latency, tuned NVENC p4/hq burn-in encoding, first-display
latency metrics and GPU NVML sampling; see `RELEASE_NOTES.md`), **v0.3.0** (real-time live
subtitles and translation with preloaded models, translation profiles, direct
PulseAudio/PipeWire capture on Linux, Japanese character-level segmentation, block
cueing for long files, MIT licence and verified model licences), **v0.2.3** (Windows
launches on a clean installation thanks to bundled Visual C++ runtime DLLs, WASAPI
loopback survives playback discontinuities, automatic detection names speech languages
whose model is missing, the Live page lists the installed detection languages, bootstrap
retries while app state registers), **v0.2.2** (Fuji Caption logo on the app, packages and the Windows
installer/uninstaller), **v0.2.1** (first release with the unified Fuji Caption branding;
its Windows setup still used Tauri's default installer icon) and **v0.2.0** (first release
with signed in-app updates; previous icon).

The update path was exercised for real on Linux twice: the published `v0.2.0` AppImage
detected `0.2.1`, downloaded the 142 MB AppImage, verified its minisign signature, replaced
itself (resulting SHA-256 identical to the published `0.2.1` asset) and exited to restart;
the resulting `0.2.1` build then detected `0.2.2`, installed it the same way (SHA-256
identical to the published `0.2.2` asset) and, once relaunched, the app showed *Version
actuelle : 0.2.2* with « Vous utilisez la dernière version de Kotoba Live. ». A mismatched
signature is rejected and leaves the installed binary untouched.

On Windows the whole flow was exercised inside a QEMU/KVM Windows 11 24H2 VM with no
Visual C++ runtime installed: the `0.2.2` app (its missing VC DLLs placed next to the
executable by hand) detected `0.2.3`, showed the `RELEASE_NOTES.md` text in the update
card, downloaded the signed 356 MB installer, verified its signature, ran the passive NSIS
installer (which replaces the executable and installs the bundled VC DLLs) and relaunched
as `0.2.3` (*Version actuelle : 0.2.3*, *Kotoba Live 0.2.3*). A clean silent install of
the published `0.2.3` installer on the same VM, still without any VC runtime in
`System32`, launched straight into live Japanese → French system-audio transcription with
the bilingual overlay. The `docs/screenshots/updates.png` screenshot above was refreshed
from the published `0.2.3` AppImage.

The published `v0.3.0` Windows release was also validated in the same VM: the installed
`0.2.3` app detected `0.3.0`, downloaded the published 356 MB installer, verified its
signature, installed it and relaunched as `0.3.0`; the release notes and the Fast /
Balanced / High quality profile cards appeared with the DirectML backend. A clean
uninstall and silent reinstall from the published installer (matching the published
SHA-256) launched straight into live Japanese → French system-audio transcription with
bilingual overlay and bilingual transcript. The published `v0.3.1` Windows release was then validated the same way: the installed
`0.3.0` app detected `0.3.1` at startup (toast and Settings dot), displayed the `0.3.1`
release notes in the update card, downloaded the published 356 MB installer, verified its
signature and installed it (file version `0.3.1`). Relaunched against the test data
directory, Settings → Mises à jour reported *Current version: 0.3.1* and *Kotoba Live
0.3.1* (`windows · x86_64`); Settings → Translation showed the Fast / Balanced / High
quality profile cards with *Compiled GPU backend: DIRECTML*. A live Japanese → French
system-audio run on `0.3.1` produced 10 segments (00:39) with bilingual transcript and
overlay, survived partial translations displayed live and saved the session to history.

### Publishing a new version

1. Bump the version in `Cargo.toml` (workspace), `src-tauri/Cargo.toml`,
   `src-tauri/tauri.conf.json`, `package.json` and `package-lock.json`.
2. Write the release notes in `RELEASE_NOTES.md` for the upcoming release. Its first line
   must be `Kotoba Live X.Y.Z — what's new` (matching the new version) followed by the
   user-facing changes, one per line starting with `- `. Keep it plain text — no `**bold**`
   or `#` headings — because the same text is used verbatim as the GitHub release body and
   as the `latest.json` notes displayed in the app's update card (Settings → Mises à jour).
   The Release workflow fails before building if the first line does not contain the
   version being built, so notes can never silently fall back to the generic template.
   That step is a POSIX `sh` script pinned to `shell: bash`, because the Windows runner's
   default shell is PowerShell.
3. Commit and push to `main`, then run the Release workflow (`platform=desktop` for Windows
   and Linux, or `all` to include macOS). Each job signs its installer with the
   `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` repository secrets and
   creates or merges `latest.json` on the draft release `vX.Y.Z`.
4. Download the draft assets and run `python3 scripts/verify_release.py <folder> X.Y.Z`
   with Python 3.11+ and cryptography installed. Optionally run the Windows walkthrough in a local Windows VM
   (silent install of the draft installer, live system-audio transcription, in-app update
   from the previous release), then publish the draft release
   (`gh release edit vX.Y.Z --draft=false --latest`, or the GitHub UI). Installed apps
   pick it up on their next check.

The minisign key pair was generated with `npx tauri signer generate`; the public key lives
in `src-tauri/tauri.conf.json`. Keep the private key (on the machine that produced the
release: `~/.tauri/kotoba-live.key`, password in `kotoba-live.key.password`) and the GitHub
secrets safe — losing them means existing installations can no longer receive signed
updates. Local builds that should produce installable updater artifacts must export
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

## Engine CLI

The `kotoba` CLI drives the same engine without the UI:

```bash
cargo build --release -p kotoba-cli          # produces target/release/kotoba

kotoba doctor                                # environment + installed packs diagnostics
kotoba models list                           # catalogue, sizes and installation state
kotoba models install engine-vad asr-fr-de tr-fr-en
kotoba detect interview.wav                  # spoken-language identification
kotoba transcribe video.mp4 --language auto --to en --bilingual \
  --format srt --out video.en.srt --context "Kotoba Live, TinyASR"
kotoba transcribe film.mkv --language ja --to fr --device gpu \
  --qwen /models/qwen3-asr/Qwen3-ASR-1.7B-Q8_0.gguf \
  --studio /models/Hy-MT3-7B-Q4_K_M.gguf --format json --out film.json
kotoba translate "Bonjour le monde" --from fr --to en
kotoba burn video.mp4 transcript.json video.subtitled.mp4 --mode bilingual
kotoba bench clip1.mp3 clip2.mp3 --language auto --to en --repeat 3
```

To compare engines on identical cues, run `kotoba retranslate source.json --to fr > opus.json`
or `kotoba retranslate source.json --to fr --studio /path/model.gguf > studio.json`.
Use a separate output file. `retranslate` reads a Kotoba JSON transcript, keeps its
source text, cue IDs, timing and word metadata, clears previous translations, and
writes a bilingual JSON document to stdout without decoding audio, recognizing speech
or writing history. `--to` is required and must differ from the transcript language;
`--studio` enables Studio, while `--device` and repeatable `--context` (exact Studio
name/term mappings) apply only with `--studio`. `--quiet` hides progress on stderr.

`transcribe` accepts `--format srt|vtt|txt|json`, `--out` (JSON prints to stdout when no
`--out` is given), `--beam 1..5`, `--threads`, `--title`, repeatable `--context`,
`--no-history` and `--quiet`. Optional engines are selected with `--whisper <dir>`,
`--qwen <model.gguf>` (plus optional `--mmproj <mmproj.gguf>`) and `--studio <model.gguf>`;
`--device auto|cpu|gpu` applies to those llama.cpp/Whisper engines. Qwen3-ASR finds the
matching `mmproj*.gguf` next to its model. FFmpeg is discovered from `KOTOBA_FFMPEG` /
`KOTOBA_FFPROBE`, the bundled sidecars, or `PATH`.

## Building from source

### Prerequisites

- Node.js 22+ and npm
- Rust stable (1.85+; tested with 1.101) with `rustfmt` and `clippy`
- Platform Tauri 2 requirements: on Linux `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`,
  `libayatana-appindicator3-dev`, `librsvg2-dev`, `libasound2-dev`, `libpulse-dev`,
  `patchelf`; on Windows the MSVC build tools and WebView2; on macOS Xcode command-line
  tools.
- Static FFmpeg/FFprobe binaries for the sidecars.

### Steps

```bash
npm ci
npm install --no-save ffmpeg-static ffprobe-static   # or set FFMPEG_BIN / FFPROBE_BIN
node scripts/prepare-sidecars.mjs                    # copies sidecars with the Rust target triple
npm run tauri build                                  # release app + installers in target/release/bundle
```

Development mode: `npm run tauri dev` (Vite on port 1420 + Tauri shell). Frontend-only
checks: `npm run typecheck && npm test && npm run build`.

On Windows the `beforeDevCommand` / `beforeBuildCommand` hook
(`scripts/tauri-before.mjs`) first compiles `kotoba-core` so `ort-sys` provides
`DirectML.dll`, stages it into `src-tauri/resources/` and
`src-tauri/tauri.windows.conf.json` bundles it next to the app — required for the app to
start. The installer is written to `target\release\bundle\nsis\`. On Linux and macOS
the hook only runs the frontend step.

**GPU translation.** Builds without a GPU feature use the ONNX Runtime CPU execution
provider. Cargo features forwarded through the Tauri app enable the GPU providers:

```bash
npm run tauri build -- --features gpu-cuda       # CUDA-enabled ONNX Runtime (Linux/Windows)
npm run tauri build -- --features gpu-directml   # Windows DirectML (used by the release build)
cargo build -p kotoba-cli --release --features gpu-cuda   # GPU-capable CLI for benchmarks
```

The translation device preference in Settings defaults to **Automatic**: it requests the
compiled GPU provider and silently falls back to the CPU when the provider cannot start
(missing driver/libraries, no compatible GPU); **GPU** requires the provider and reports
an error if it fails; **CPU** never loads a GPU provider. The Settings page reports the
compiled backend. See [docs/BENCHMARKS.md](docs/BENCHMARKS.md#gpu-translation-cuda) for
measured CUDA numbers (2.0–2.7× faster warm translation on an RTX 3060 Laptop GPU).

### Reproducible Linux build environment

`scripts/Dockerfile.builder` defines the Debian trixie image used to build and test this
release (Rust + Node 24, WebKitGTK 4.1, GStreamer codecs for video playback, Xvfb and
xdotool for headless UI verification):

```bash
docker build -t kotoba-builder -f scripts/Dockerfile.builder .
docker run --rm -v "$PWD":/app -v kotoba-cargo:/cargo -v kotoba-target:/target \
  -v "$HOME/.tauri:/keys:ro" \
  -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=/target \
  -e TAURI_SIGNING_PRIVATE_KEY=/keys/kotoba-live.key \
  -e TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat "$HOME/.tauri/kotoba-live.key.password")" \
  -w /app kotoba-builder npx tauri build --bundles deb,appimage
```

The resulting packages are written to `/target/release/bundle/deb/` and
`/target/release/bundle/appimage/`, each with a `.sig` updater signature. Copies of the
verified build are kept in `artifacts/` (ignored by git).

## 0.4.0 release validation

[Windows and Linux release build](https://github.com/AlexandreSag/kotoba-live/actions/runs/53130141862)
at `8ee8d74`. The native Windows runner opened the application window. The installer
includes DirectML, the Visual C++ libraries, FFmpeg and the offline WebView2 runtime.
This does not test DirectML inference, WASAPI or an installed upgrade on Windows.
The Debian binary ran Japanese system-audio capture and French translation in Xvfb.
The [published feed](https://github.com/AlexandreSag/kotoba-live/releases/latest/download/latest.json)
matched the verified draft at publication. The Windows NSIS package, AppImage and
Debian package all passed updater signature and signed-version checks.

## Tests and benchmarks

| Suite | Command | Result (this build) |
| --- | --- | --- |
| Frontend typecheck | `npm run typecheck` | clean |
| Frontend unit tests (Vitest) | `npm test` | 56 passed in 5 files |
| Rust core + CLI tests | `cargo test -p kotoba-core -p kotoba-cli` | 69 passed |
| Linux desktop tests | `cargo test -p kotoba-live --lib` | 2 passed |
| Benchmark scoring | `python3 -m unittest discover -s scripts` | 2 passed |
| Lint / format | `cargo fmt --all -- --check` · `cargo clippy -p kotoba-core -p kotoba-cli --all-targets -- -D warnings` | clean |
| Desktop check | `cargo check -p kotoba-live` (CI installs Tauri deps first) | clean |

The frontend tests cover formatting, subtitle style resolution and overlay cue selection,
error mapping, and i18n completeness (key parity, placeholders, interpolation, literal key
usage). CI (`.github/workflows/ci.yml`) runs the same checks for frontend, core/CLI and the
Linux desktop build.

Real-model benchmarks (auto language detection, ASR, cold translation, memory) are
published in [docs/BENCHMARKS.md](docs/BENCHMARKS.md) and reproducible with
`scripts/bench.sh`. Headline numbers on an Intel i7-10750H (CPU only):

| Workload | Result |
| --- | --- |
| ASR + auto LID, 12 s clips | 500–860 ms total (RTF 0.041–0.066), ≈200–230 ms model load |
| Translation cold, fr/en/ja → en/fr (OPUS-MT) | 1.45–1.67 s |
| Translation cold, en → ja / fr → ja (M2M100, pivot for fr) | 5.4 s / 7.0 s |
| Warm translation, CPU → CUDA (RTX 3060, `gpu-cuda` build) | 2.0–2.7× faster (fr→en 554 → 268 ms, en→ja 3 153 → 1 182 ms) |
| Peak RSS | 108 MB ASR only · 644 MB with OPUS-MT · 1.7–2.3 GB with M2M100 |

## Architecture

```
Tauri 2 shell (src-tauri/)  ── commands · live worker · file jobs · CPAL capture
        │                      overlay window · global shortcuts · model downloads
        ▼ Rust API                         ▲ events (live://, job://, model://, overlay://)
kotoba-core (crates/)       ── TinyASR ASR · LID · VAD · ONNX translation · FFmpeg
        │                      SRT/VTT/TXT/JSON · ASS burn-in · SQLite history · settings
        ▼
kotoba CLI (crates/)        ── doctor · models · transcribe · translate · burn · bench
React + TypeScript UI (src/) ── main window + overlay · i18n fr/en/ja · “Sumi & Vermilion”
```

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — module map, repository layout, live/file
  data flows, IPC commands and events, storage, hardware acceleration, testing hooks.
- [docs/MODELS.md](docs/MODELS.md) — the 53-pack catalogue, routes and pivots, integrity
  checks, network activity, attribution.
- [docs/BENCHMARKS.md](docs/BENCHMARKS.md) — methodology, measured numbers, reproduction.

The vendored `vendor/tinyasr` crate is TinyASR pinned at
`c2e03f26442ab2e4b9e14c3919a85eede2f86d84` and is excluded from the workspace.

## Platform status

| Platform | Build | Runtime validation |
| --- | --- | --- |
| **Linux x64** | Release binary + `.deb` + signed `.AppImage` built and bundled here | Full GUI end-to-end under Xvfb: live pipeline via real CPAL/PulseAudio capture on virtual devices (system-audio monitor and virtual microphone, no test feeder) and via the deterministic feeder, bilingual overlay, video import, editor playback, export, burn-in, history, model download/removal, settings, fr/en/ja, light/dark, Updates section, real in-app self-updates from published `v0.2.0` to `v0.2.1` and `v0.2.1` to `v0.2.2`; CUDA translation measured on the host RTX 3060. The published `0.2.3` AppImage launches headless, reports version 0.2.3 and reaches the « Vous utilisez la dernière version de Kotoba Live. » state against the public feed |
| **Windows x64** | NSIS installer built by the release workflow (`platform=windows`): `Kotoba.Live_0.2.3_x64-setup.exe` (≈340 MiB) with `--features gpu-directml`, signed updater artifacts and `latest.json` attached to the public release `v0.2.3`; a copy is kept in `artifacts/` | Executed in a local QEMU/KVM VM running Windows 11 Enterprise Evaluation 24H2 (virtual Intel HDA audio, 1440×900, no Visual C++ runtime installed): the original `0.2.2` failed to start with « MSVCP140_1.dll was not found »; `0.2.3` installs silently per-user and launches directly (bundled VC DLLs byte-identical to the official redistributable), shows the Fuji Caption shortcut/taskbar icon, and transcribes + translates Japanese speech played through the VM's system output via WASAPI loopback (0.2.2 aborted on the first buffer discontinuity; 0.2.3 streams Japanese → French with the bilingual overlay). Automatic detection without the Japanese pack shows « No speech recognition model is installed for “Japanese” »; with it installed, detection picks `ja`. The in-app update `0.2.2` → `0.2.3` downloaded, verified its signature, installed through passive NSIS and relaunched as `0.2.3`; uninstall and clean reinstall verified. DirectML GPU translation, physical audio hardware/Bluetooth and exclusive-mode devices were not exercised in the VM |
| **macOS (arm64 / x64)** | `.app`/`.dmg` config, CoreAudio loopback path included; release workflow builds both architectures | Not built or run in this Linux environment |

Notes on validation limits:

- The headless container has no physical microphone or sound card, so hardware capture
  devices were not exercised there. The real CPAL/PulseAudio capture path was validated
  **without the test feeder** against virtual PulseAudio devices: a null-sink monitor for
  system audio and a pipe source as microphone, streaming a real clip into the live
  pipeline (transcription, translation, bilingual overlay). The Windows WASAPI loopback
  path was validated in the Windows 11 QEMU/KVM VM against its virtual Intel HDA endpoint
  (system audio played by a separate process while the app captured loopback), not on
  physical Windows hardware; Bluetooth, exclusive-mode endpoints and real browsers were
  not exercised. The macOS CoreAudio loopback path remains unexercised.
- The Linux package was installed with `dpkg`/dependency checks and launched from the
  installed binary; third-party video encoders (NVENC, QSV, AMF, VideoToolbox) depend on the
  host hardware/drivers and were not available here (x264 burn-in was verified; the bundled
  FFmpeg's NVENC requires a newer NVIDIA driver than this host). GPU translation was measured
  with the CUDA provider on the host RTX 3060; the DirectML provider is compiled into the
  Windows installer (and supports the quantised ops per ONNX Runtime's kernel table) but was
  not measured on Windows hardware.
- The Windows installer is produced by the release workflow and was launched on Windows
  in the QEMU/KVM VM (silent install, first-run UI, live system audio, in-app update,
  uninstall, clean reinstall — see above). Its contents were also checked with 7-Zip and
  PE inspection (subsystem, imported DLLs, sidecars). The updater feed (`latest.json`),
  signatures, the in-app update check, two real self-updates on Linux (published `v0.2.0`
  AppImage → `v0.2.1`, then → `v0.2.2`) and one on Windows (`0.2.2` → `0.2.3`) were
  verified. The Windows `0.2.3` `setup.exe` and its bundled `kotoba-live.exe` embed the
  Fuji Caption icon, their PE icon resources match `src-tauri/icons/icon.ico` (six sizes)
  byte-for-byte and the icon was rendered by Windows Explorer / the taskbar in the VM.
  The uninstaller icon is configured to the same file (`uninstallerIcon`) and is only
  generated during installation on Windows. DirectML on a physical Windows GPU was not
  measured (the VM has no GPU; translation automatically used the CPU, log visibly reports
  `DIRECTML` as the compiled GPU backend).

### Headless testing hooks

For automated UI tests, the app honours a few environment variables: `KOTOBA_DATA_DIR`,
`KOTOBA_START_ROUTE` (`live`, `import`, `models`, `settings`, …), `KOTOBA_AUTOSTART_LIVE=1`,
`KOTOBA_LIVE_TEST_AUDIO=/path/file` (streams the file as capture input),
`KOTOBA_LIVE_TEST_LOOP=1`, `KOTOBA_LIVE_TEST_SPEED=2`, `KOTOBA_FFMPEG` / `KOTOBA_FFPROBE`
and `KOTOBA_ORT_LOG=1` (verbose ONNX Runtime provider and node-placement logs on stderr).
They are inert unless set.

## Project layout

```
crates/kotoba-core/     engine library: ASR, LID, translation, media, formats, history, models
crates/kotoba-cli/      `kotoba` command-line front end
src-tauri/              Tauri 2 desktop shell (capture, live, jobs, overlay, updater, commands)
src/                    React 19 + TypeScript UI (pages, components, state, i18n, styles, brand tiles)
assets/                 Fuji Caption icon source (icon.svg → src-tauri/icons/ via `npx tauri icon`)
vendor/tinyasr/         pinned TinyASR source (excluded from the workspace)
scripts/                Docker builder, sidecar prep, Tauri before-build hook, benchmark wrapper, manifest tool
docs/                   architecture, model catalogue, benchmarks, screenshots
fixtures/               small test media
.github/workflows/      CI (typecheck/tests/lint/check) and multi-platform release
```

## Licences and credits

- Kotoba Live is released under the **MIT** licence.
- **TinyASR** (speech recognition, VAD, language ID, punctuation) is Apache-2.0 / MIT by
  Daniil Karaush — <https://github.com/dkaraush/tinyasr>.
- **OPUS-MT** translation models are Apache-2.0 by the Helsinki-NLP group (Hugging Face);
  the ONNX conversions come from `onnx-community` (CC-BY-4.0) and `Xenova`. The
  **M2M100 418M** model used for `en → ja` was released under CC-BY-NC-4.0 (non-commercial;
  see the licence verification notes in [docs/MODELS.md](docs/MODELS.md#licences-des-modèles--vérification-31-décembre-2026)).
- **FFmpeg** is a trademark of Fabrice Bellard; the bundled static builds come from
  `ffmpeg-static` / `ffprobe-static` and remain under their respective licences (LGPL/GPL).
- Fonts: **Inter** (SIL Open Font License) via `@fontsource-variable/inter`; Japanese serif
  fallbacks rely on system fonts (Noto Serif JP, Hiragino Mincho, Yu Mincho).
- Icons: **Lucide** (ISC licence).
