# Kotoba Live — Architecture

Kotoba Live is a local-first desktop application for real-time transcription, translation
and subtitling. It is organised as a small Cargo workspace plus a Tauri 2 shell and a
React/TypeScript interface.

```
┌──────────────────────────────────────────────────────────────────────────┐
│  Tauri 2 shell  (src-tauri/)                                             │
│  commands · live worker · file jobs · capture (CPAL) · overlay window    │
│  settings sync · global shortcuts · model downloads                      │
└───────────────┬──────────────────────────────────────────────┬───────────┘
                │ Rust API (crates/kotoba-core)                │ events (live://, job://,
                ▼                                              ▼ model://, overlay://)
┌───────────────────────────────────────┐        ┌──────────────────────────┐
│ kotoba-core                           │        │ React UI (src/)          │
│ ASR (TinyASR) · LID · translation     │        │ Main window · Overlay    │
│ (ONNX Runtime) · FFmpeg · formats      │        │ i18n fr/en/ja · design   │
│ history (SQLite) · model store        │        │ system · settings        │
└───────────────┬───────────────────────┘        └──────────────────────────┘
                │
        ┌───────┴────────┐
        │ kotoba CLI     │  scripts/ benchmarks · diagnostics · automation
        └────────────────┘
```

## Repository layout

| Path | Purpose |
| ---- | ------- |
| `crates/kotoba-core/` | Headless engine shared by CLI and desktop app |
| `crates/kotoba-cli/` | `kotoba` command line tool (doctor, models, transcribe, translate, burn, bench) |
| `src-tauri/` | Tauri 2 backend: commands, state, live worker, capture, jobs, shortcuts, overlay, bundling |
| `src/` | React 19 + TypeScript interface (main window + transparent overlay) |
| `assets/` | Brand source: `icon.svg` (Fuji Caption, also the README hero and the `tauri icon` input) |
| `public/` | Static web assets (`favicon.svg`) |
| `vendor/tinyasr/` | TinyASR v10 source, vendored and pinned (Apache-2.0) |
| `scripts/` | Model manifest generator, sidecar preparation, benchmark helpers |
| `docs/` | Architecture, models, benchmarks |
| `RELEASE_NOTES.md` | Plain-text "what's new" for the next release: GitHub release body and `latest.json` notes (app update card) |
| `.github/workflows/` | CI (tests) and cross-platform release builds |

### `kotoba-core` modules

| Module | Responsibility |
| ------ | -------------- |
| `error.rs` | `KotobaError` with stable machine codes, `JobPhase` / `JobProgress` |
| `types.rs` | Serialisable domain types (`Transcript`, `Segment`, `Word`, `MediaInfo`, `LiveSnapshot`…) |
| `languages.rs` | Language catalogue (names in EN/FR/JA + native), code canonicalisation |
| `settings.rs` | `AppSettings` persisted as JSON with forward-compatible defaults and sanitisation |
| `models.rs` | Embedded manifest, `ModelStore`, resume + SHA-256 verified downloads, routes |
| `asr.rs` | TinyASR runtime wrapping, streaming sessions, language identification (tinylid) |
| `glossary.rs` | Bounded live vocabulary, session-only learned terms |
| `whisper.rs`, `whisper.py` | Local CTranslate2 subprocess, PCM windows, word timing and cancellation |
| `gguf.rs` | Minimal GGUF header metadata reader for model-family detection |
| `llama.rs` | Shared private llama-server lifecycle, GGUF validation, cancellation and JSON POSTs |
| `qwen_asr.rs` | Qwen3-ASR through llama-server (`--mmproj`, base64 WAV `input_audio`), chunking and reply parsing |
| `studio.rs` | Studio translation: generic JSON-schema pipeline and native Hy-MT3 single-cue adapter |
| `translate.rs` | ONNX Runtime translation (Marian / M2M100), KV-cache decoding, tokenizer patching, cache |
| `audio.rs` | FFmpeg discovery (env / sidecar / `PATH`), probing, PCM decoding, subtitle burn-in |
| `resampler.rs`, `wav.rs` | Streaming windowed-sinc resampler (to 16 kHz mono) and WAV writer |
| `formats.rs` | SRT, WebVTT, TXT, JSON exporters and ASS generator matching the overlay style |
| `history.rs` | SQLite history (FTS search, stats, CRUD) |
| `text.rs` | Word joining, sentence segmentation, chunking, Japanese-aware normalisation |

### Tauri backend (`src-tauri/src`)

| File | Responsibility |
| ---- | -------------- |
| `state.rs` | Shared `AppState`: settings, model store, history, translator, download/job registries, live snapshot |
| `commands.rs` | 33 `#[tauri::command]` endpoints consumed by the UI (bootstrap, settings, models, history, media, live, overlay, CLI helpers) |
| `updater.rs` | Signed in-app updates through `tauri-plugin-updater`: `update_check`, `update_install`, `update://progress`, live-session flush before install |
| `capture.rs` | CPAL capture: microphone, native loopback (WASAPI / CoreAudio / PulseAudio monitor), test feeder; transient `Xrun` / `DeviceChanged` errors are ignored so loopback sessions survive playback start/stop/seek |
| `live.rs` | Real-time worker: capture → LID → TinyASR stream → translation thread → snapshot events; auto-detect fails with `no_asr_model:<code>` when the speech language has no installed pack |
| `jobs.rs` | Blocking file jobs (transcribe + translate, burn-in) with progress events and cancellation |
| `windows.rs` | Overlay window show/hide, click-through, positioning, state events |
| `shortcuts.rs` | Global shortcuts via `tauri-plugin-global-shortcut` |
| `error.rs` | `ApiError` serialisable to the frontend with stable codes and detail payloads |
| `lib.rs` | Builder, plugins, close handling, command registration |

### Frontend (`src/`)

| Path | Responsibility |
| ---- | -------------- |
| `state/AppContext.tsx` | Bootstrap, settings sync + debounced autosave, event subscriptions, models, toasts, editor draft |
| `lib/` | Tauri API wrapper, types, formatting, subtitle style computation, error localisation |
| `i18n/index.tsx` | Complete FR / EN / JA dictionaries (type-checked key parity, runtime parity test) |
| `components/` | Title bar, sidebar, UI primitives, subtitle renderer, level meter, export / burn modals |
| `assets/brand/` | Fuji Caption tile SVGs (`original` / `minimal` × light / dark) used by `BrandMark` |
| `pages/` | Live, Import, Editor, History, Models, Settings |
| `OverlayApp.tsx` | Transparent always-on-top overlay window |
| `styles/` | Design tokens, base, components, layout, pages, overlay |

### Branding

Every surface uses one mark — **Fuji Caption**: a rising vermilion sun behind Mount Fuji
with two overlapping bilingual caption cards (`src/assets/brand/`).

- `original` carries the 日本語 / English lettering. It is the app and installer icon
  (`assets/icon.svg`, regenerated into `src-tauri/icons/` with
  `npx tauri icon assets/icon.svg`; the Windows NSIS `installerIcon` / `uninstallerIcon`
  also point at `icons/icon.ico`), the README hero and the 72 px splash tile.
- `minimal` replaces the lettering with rounded caption bars for small sizes: the 24 px
  title-bar mark and the browser favicon (`public/favicon.svg`).
- Both ship as light (cream tile) and dark (navy tile) artwork. `BrandMark`
  (`src/components/BrandMark.tsx`) renders both and `.brand-mark` in `styles/layout.css`
  shows the one matching the resolved `data-theme` on the document root.

## Data flows

### Live transcription

```
System audio: PulseAudio monitor stream (20 ms fragments, direct client)
Microphone : CPAL input stream
      │
      ▼
16 kHz mono resampler ──► CaptureMsg::Audio channel
      │
      │ (auto) tinylid detection window
      ▼
Worker thread: 40 ms slices fed to the TinyASR session (bounded queue)
      │
      │  Event::Partial / Commit / Replace
      ▼
EvState: sentence freeze + cue segmentation (profile-scaled line length) +
         partial-time anchors for long-sentence cue timing
      │
      ├─► live://snapshot (segments + rolling partial cue)
      ├─► WAV recording (editor)
      └─► TransCtx queue ──► dedicated translation thread
                             • 64 queued commits, overflow backfilled at stop
                             • partial: latest-wins slot, stale jobs skipped
                             • results applied directly to the snapshot
```

- `live_start` validates the request against installed models, persists the live
  preferences, raises the overlay (if `overlayAutoShow`) and spawns a worker thread.
- On Linux, system audio is captured directly from the PulseAudio/PipeWire monitor
  source (`pulseaudio` crate) with a 20 ms fragment size, `adjust_latency` and a
  `u32::MAX` buffer, avoiding CPAL's server-default ~2 s fragments (measured capture
  latency went from ~1.9 s bursts to 0 ms median). CPAL remains the microphone and
  non-Linux path.
- With `language = auto`, audio is buffered until tinylid produces a confident guess
  (minimum `autoDetectSeconds`, hard cap 20 s) before the ASR model is loaded. Japanese is
  re-mapped to the script chosen in settings (`ja`, `ja-Hira`, `ja-Kana`).
- Capture callbacks use nonblocking sends to a 4,096-message channel. On saturation
  the worker stops at the first audio gap, drains the accepted prefix and reports an
  error. A replaced transcript invalidates queued translations for the old IDs.
  Untranslated cues are retried at shutdown if the engine is healthy. A blocked
  inference can still delay thread join. Snapshot and transcript size grow with text.
- The translation route is preloaded and warmed up (one tiny inference per pack, encoder
  + decoder sessions and KV-cache tensors) before the session reports `Listening`, so the
  first partial translation no longer pays model load or allocator warm-up.
- Translation runs on a dedicated worker with an `Arc<TranslationEngine>`; the KV cache
  values returned by ONNX Runtime are owned and fed back as views (zero-copy). A commit
  queue preserves order and an optional single-slot partial queue keeps only the newest
  cue, so obsolete intermediate translations are discarded instead of accumulating delay.
  The engine runs greedy decoding by default.
- **Translation profiles** (`TranslationSettings.profile`, UI selector):
  - `fast` — shorter cues (0.8× limit), smaller decode budget (1.5× input, cap 160) and
    shorter chunk size (0.7×), partial cues from 3 characters.
  - `balanced` — default (cue limit 30 CJK / 46 Latin characters, 2× budget cap 240,
    full chunk size, partial cues from 4 characters).
  - `quality` — wider cues (1.15×), larger budget (2.8×, cap 320), wider chunks (1.4×),
    partial translations debounced 120 ms so the cue settles before being sent.
- The trace facility (`KOTOBA_TRACE=/path/file.jsonl`) records session lifecycle,
  partial metadata, commits, snapshots, capture/push timing and translation queue stats
  for offline latency and accuracy analysis.
- `live_stop` flushes the recogniser, waits briefly for pending translations, finalises
  the WAV, stores the transcript in history and emits `live://snapshot` (`idle`) and
  `live://finished` (with the full `Transcript`).

### File transcription

```
probe (ffprobe) → decode to 16 kHz mono (ffmpeg, cancellable) → language mode
  → pcm_blocks → transcribe_blocks (TinyASR), isolated faster-whisper worker
    or Qwen3-ASR via llama-server (--mmproj, base64 WAV input_audio)
  → readable cue segmentation (long phrases split to subtitle line length)
  → chunked translation (profile-scaled chunk size) → history.save
  → job://progress events → editor
```

Progress phases: `probing`, `decodingAudio`, `detectingLanguage | loadingModel`,
`transcribing`, `translating`, `done | failed | cancelled`. `cancel_job` flips the job's
atomic flag; ffmpeg and the ASR loop check it cooperatively. Long files are processed as
a stream of 0.25 s blocks. TinyASR buffers up to 30 seconds for automatic language
detection. File cues are built from the recognized words and their timestamps.
The alternative Whisper worker holds at most about a minute of PCM per request.
Qwen3-ASR uses the same persistent private llama-server component as Studio with
`--mmproj`, `-c 8192` and `-fa on`. It sends at most 30 s of 16 kHz mono PCM per
request as a base64 WAV, cutting long audio in the last ten seconds of a full window
at the quietest interval. Returned text is split into subtitle cues with times
distributed across the window (Qwen3-ForcedAligner is not integrated). Automatic
language uses an explicit reply language tag when present, otherwise tinylid when the
engine packs are installed, otherwise a script heuristic. Silence below a peak
threshold is skipped and a final empty transcript returns `no_speech`. Word and cue
lists remain proportional to transcript length.

Studio runs one local llama-server per import. Model family comes from GGUF metadata
(`general.basename` / `general.name`, with filename fallback). Generic chat models
keep the JSON-schema pipeline: the first pass collects candidate names in groups of
16 source cues, then batches of six use three cues on either side, previous
translations and the glossary. Exact user corrections apply to a working copy.
Original text, word metadata and times survive translation. The worker validates each
group and applies the full result only after all groups succeed. A final review pass
re-translates only cues whose draft copies a neighbouring translation (beyond a
short-clause threshold and excluding repeated source lines); replacements must keep
required terms and pass the same borrowed-clause check. Hy-MT3 files use one native
single-cue prompt per request with no JSON schema and no previous machine-translated
context; only glossary mappings whose source term appears in that cue are injected,
and required target spellings are verified. A scope guard terminates the child on
exit or cancellation. The CLI `kotoba retranslate` runs the same translation step on
an existing JSON transcript without decoding audio, recognizing speech or writing
history, which allows comparing OPUS-MT and Studio on identical cues.

### Subtitle burn-in

FFmpeg `libass` burns an ASS file generated from the transcript and the current
`SubtitleStyle` (`BorderStyle 3` rounded box or outline, per-line bilingual layout,
font mapping, palette). The job writes to a temporary working directory and supports
hardware encoders (`h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_videotoolbox`) with CPU
`libx264` as fallback. Container is chosen from the output extension (mp4/mkv/mov/webm).

### Overlay

The `overlay` window is created hidden by `tauri.conf.json`: transparent, undecorated,
always on top, skipped from the taskbar, fixed 1040×230 anchored bottom-centre on first
show. It shares the same web bundle and detects its role (`window.__TAURI_INTERNALS__.metadata.currentWindow.label`).
It subscribes to `live://snapshot`, `overlay://state` and `settings://changed`, renders the
cue with the exact CSS produced by `lib/subtitle.ts` (shared with the settings preview),
and can be dragged anywhere. Click-through uses `set_ignore_cursor_events`; the global
shortcut toggles it at any time.

### Model downloads

`model_install` registers a cancellation token and spawns a thread running
`ModelStore::download`. The store streams files with resume, updates progress, verifies
SHA-256, extracts gzip for TinyASR, and reports `model://progress` (downloading, verifying,
extracting, installed/failed/cancelled). Installed translation models trigger a reload of
the translator engine. `models_list` returns live statuses; removing a pack deletes its
directory and rebuilds the translator.

## IPC surface

### Commands (frontend → Rust)

`app_bootstrap`, `settings_get`, `settings_update`, `models_list`, `model_install`,
`model_cancel`, `model_remove`, `history_list`, `history_get`, `history_delete`,
`history_clear`, `history_stats`, `save_transcript`, `probe_media`, `transcribe_file`,
`burn_subtitles`, `cancel_job`, `export_transcript`, `live_start`, `live_stop`,
`live_snapshot`, `audio_list_devices`, `overlay_set_visible`, `overlay_set_click_through`,
`overlay_get_state`, `overlay_reset_position`, `translation_capabilities`,
`clear_translation_cache`, `reveal_in_folder`, `open_in_browser`, `translation_languages`,
`ui_languages`, `audio_sources`, `update_check`, `update_install`.

### Events (Rust → frontend)

| Event | Payload | Consumers |
| ----- | ------- | --------- |
| `live://snapshot` | `LiveSnapshot` | main window, overlay |
| `live://level` | `{ level, elapsedMs, audioSeconds }` | level meter, timer |
| `live://finished` | `Transcript` | Live page (session summary), history refresh |
| `job://progress` | `JobProgress` | Import page, burn modal |
| `model://progress` | `DownloadProgress` | Model manager, model status everywhere |
| `models://changed` | `ModelStatus[]` | model list refresh |
| `settings://changed` | `AppSettings` | settings sync across windows |
| `overlay://state` | `{ visible, clickThrough }` | sidebar, live controls, overlay |
| `shortcut://error` | `ApiError` | toast notification |
| `update://progress` | `{ stage, downloaded, total }` | Settings → Updates |

## Storage

Everything lives under the application data directory (overridable with `KOTOBA_DATA_DIR`):

```
<data dir>/
  settings.json        user settings (atomic write, corrupt file backed up as .bak)
  history.db           SQLite database (transcripts + FTS index)
  models/<pack>/       verified model files
  recordings/<id>.wav  audio recorded during live sessions (16 kHz mono)
```

Browser media access is restricted to files explicitly authorised by `probe_media` and
`transcribe_file` (`asset_protocol_scope().allow_file`), under a strict CSP.

## Hardware acceleration

- **Recognition** runs on CPU using TinyASR's SIMD kernels; `threads` (0 = automatic) is
  configurable for live and file jobs.
- **Translation** uses ONNX Runtime. Default builds are CPU. Cargo features
  `gpu-cuda` and `gpu-directml` link the CUDA or DirectML execution provider; the release
  workflow builds the Windows installer with `gpu-directml` (DirectML is part of Windows
  and `DirectML.dll` is bundled), while Linux/macOS releases stay CPU-only unless built
  with `--features gpu-cuda`. The Settings page reports the compiled backend
  (`TranslationCapabilities`) and exposes a device preference:
  - `auto` (default) requests the GPU provider when the build ships one and falls back to
    the CPU automatically when the provider cannot start (missing driver/libraries,
    unsupported GPU). Once a provider fails in a process, `auto` sessions go straight to
    the CPU.
  - `gpu` requires the provider and surfaces its error (the Settings hint suggests
    switching back to Automatic or CPU).
  - `cpu` never loads a GPU provider.
  Providers are registered with `error_on_failure()` so a failed registration is reported
  instead of being swallowed by ONNX Runtime. `KOTOBA_ORT_LOG=1` streams verbose ONNX
  Runtime diagnostics (provider registration, node placement) to stderr.
  The quantised translation models mix ops handled by the GPU provider with ops that fall
  back to the CPU (`MatMulInteger` / `DynamicQuantizeLinear` on the CUDA EP), so placement
  is hybrid. On GPU providers the session's intra-op thread pool is capped at 4 threads
  (the fallback ops and graph I/O only) so the live recogniser keeps CPU cores without
  oversubscription; see [BENCHMARKS.md](BENCHMARKS.md#gpu-translation-cuda) and the live
  GPU utilisation section for measured numbers.
- **Burn-in** selects hardware H.264 encoders (`h264_nvenc`, `h264_qsv`, `h264_amf`,
  `h264_videotoolbox`) when the user chooses one; the encoder name is validated against
  an allow-list before being passed to FFmpeg and falls back to `libx264` otherwise.
  NVENC runs with `-preset p4 -tune hq -rc vbr -b:v 0 -cq <crf> -pix_fmt yuv420p`
  (constant-quality VBR; ~36 % faster than `p5` at the same output size on an RTX 3060),
  keeping the subtitles filter on CPU frames while the H.264 encode runs on the GPU.
- **TinyASR Japanese patches** (local vendor patches, `vendor/tinyasr`): Japanese models
  emit space-less text as one "word", so Japanese is treated as character units (one
  timed unit per character) for sentence freezing, cue timing and display; Japanese
  full-width sentence ends (`。！？`), full stop and comma-trim rules are supplied when
  the model file omits them; sentence-end confirmation tolerates 0.5 s token-time jitter
  and a shorter 0.9 s sure-audio window; character-unit languages cap their open
  re-decode region at 10 s and cut at the longest pause. These changes cut partial
  latency by more than half and produce readable per-sentence commits.

## Windows packaging

The prebuilt ONNX Runtime linked on Windows imports `DirectML.dll`; `ort-sys` copies it
next to the compiled binary, but `tauri-build` resolves bundle resources before normal
dependencies are compiled and the NSIS bundler only ships the main binary, sidecars and
configured resources. The `beforeBuildCommand` / `beforeDevCommand` hook
(`scripts/tauri-before.mjs`) therefore compiles `kotoba-core` first on Windows, stages
`DirectML.dll` in `src-tauri/resources/` (git-ignored) and
`src-tauri/tauri.windows.conf.json` maps it to the installer root.

The same hook locates the Visual Studio redistributable directory (`VCToolsRedistDir`,
`vswhere.exe`, or the default 2022 install roots, taking the newest
`VC\Redist\MSVC\<version>\x64\Microsoft.VC143.CRT`) and stages the four Visual C++
runtime DLLs (`msvcp140.dll`, `msvcp140_1.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`)
in `src-tauri/resources/`, mapped to the installer root as well. `kotoba-live.exe` imports
them through its C++ dependencies (the statically linked ONNX Runtime) and clean Windows
installations ship none of them — without this the exe fails at load time with
« MSVCP140_1.dll was not found ». Deploying them app-local (Microsoft's supported local
deployment) avoids any administrator prompt or dependency on a VC++ Redistributable being
installed on the machine.

Release executables use the Windows GUI subsystem, NSIS installs per-user with an
embedded offline WebView2 installer and the release workflow selects platforms through a
`workflow_dispatch` input. On Windows a warm WebView2 launch can deliver the first
`app_bootstrap` IPC before `setup()` calls `app.manage(state)`; `AppContext` retries that
`state not managed` error automatically for a short window instead of showing the fatal
screen.

## Updates

In-app updates use `tauri-plugin-updater` against the public GitHub release feed:

- `plugins.updater` in `src-tauri/tauri.conf.json` embeds the minisign public key, the
  endpoint `https://github.com/AlexandreSag/kotoba-live/releases/latest/download/latest.json`
  and the Windows `passive` install mode. `requireSignedVersion` rejects a signed artifact
  whose trusted comment names a different version than the feed announces.
- `updater.rs` exposes `update_check` (returns `UpdateInfo` or `null`, never throws for a
  missing update) and `update_install` (re-checks, downloads with `update://progress`
  events, verifies the signature and installs). On Windows the plugin launches the signed
  NSIS installer and exits; an `on_before_exit` hook first stops an active live session and
  waits for its recording to flush. On Linux/macOS the app restarts itself after install.
- `AppContext` performs one silent check ~3 s after startup; an available update raises a
  toast and a dot on the Settings entry. Nothing downloads or installs without the user
  pressing *Install and restart* in Settings → Updates.
- The release workflow builds with `createUpdaterArtifacts: true` and the
  `TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)` secrets. `tauri-action` (`includeUpdaterJson`,
  `updaterJsonPreferNsis`) uploads the signed artifacts and creates/merges `latest.json`
  (`windows-x86_64` + `windows-x86_64-nsis` from the NSIS `.exe.sig`,
  `linux-x86_64` from the AppImage `.sig`, `linux-x86_64-deb` from the `.deb.sig`). The
  Linux release job runs on `ubuntu-24.04` because the ONNX Runtime 1.31 prebuilt needs a
  newer glibc/libstdc++ than `ubuntu-22.04`.
- Release notes come from `RELEASE_NOTES.md`: the workflow's *Prepare release notes* step
  checks that its first line names the version being built and passes the file to
  `tauri-action` as `releaseBody`, so the GitHub release body and the `latest.json`
  `notes` shown in the update card are the same text. The step is pinned to `shell: bash`
  because the Windows runner defaults to PowerShell.
- Error codes surfaced to the UI: `update_unreachable`, `update_signature`,
  `update_failed`, `update_none`, `update_busy`.

## Testing and benchmarks

- `cargo test -p kotoba-core -p kotoba-cli` — 91 unit tests covering settings, text
  segmentation, formats, resampler, WAV, model manifest/download, history, ASR/translation
  helpers, Studio prompt/alias/review helpers, GGUF metadata, Qwen3-ASR WAV/base64/reply
  parsing and chunk cuts, `retranslate` and Qwen CLI argument validation,
  hardware-encoder argument selection, GPU device resolution and error codes.
- `npm test` — Vitest suites for formatting, subtitle style computation, error mapping,
  route planning and dictionary completeness.
- Headless end-to-end testing: setting `KOTOBA_LIVE_TEST_AUDIO` makes `capture.rs` stream a
  real audio file through the live pipeline (optionally via `KOTOBA_LIVE_TEST_SPEED`), and
  `KOTOBA_START_ROUTE` / `KOTOBA_AUTOSTART_LIVE` drive the UI in Xvfb. The real system
  audio path (`pulseaudio` monitor stream) was exercised with a PulseAudio null sink fed
  by `paplay` playing YouTube audio, measuring speech-to-display latency from the trace
  (`KOTOBA_TRACE`) against the played WAV aligned to the app recording; the trace also
  yields the speech → capture → queue → recognition decomposition, first-display partial
  latency, sentence-freeze and commit-translation metrics. NVML sampling (GPU utilisation,
  memory, power) and hardware-encoder benchmarks are documented in
  [BENCHMARKS.md](BENCHMARKS.md). `KOTOBA_ORT_LOG=1` prints ONNX Runtime provider
  registration and node placement for GPU diagnostics.
- `scripts/bench.sh` runs the `kotoba bench` command against real models and writes
  reproducible numbers (see `docs/BENCHMARKS.md`).
