# Kotoba Live — Benchmarks

Measured numbers from real runs of the release engine (`kotoba bench`) with the real
downloaded model packs — no simulated timings. Every figure below can be reproduced with
`scripts/bench.sh` on your own hardware.

## Environment

| Component        | Value                                                                 |
| ---------------- | --------------------------------------------------------------------- |
| CPU              | Intel Core i7-10750H, 6 cores / 12 threads @ 2.60 GHz                 |
| RAM              | 62 GB                                                                 |
| OS               | Linux (Ubuntu 24.04), headless Docker container                       |
| Rust             | 1.101.0, release profile (`opt-level = 3`, thin LTO)                  |
| Tauri            | 2.13.1                                                                |
| FFmpeg / FFprobe | static build `N-131207-gda8c815cd5` (bundled as sidecars in the app)  |
| ONNX Runtime     | `ort` 0.1.0 prebuilt static bundle, **CPU execution provider**        |
| TinyASR          | v10 INT4 packs, commit `c2e03f26…` (CPU SIMD kernels)                 |
| Translation      | OPUS-MT (Marian) quantised ONNX; M2M100 418M for `en → ja`            |

All measurements are CPU-only. GPU execution providers (`gpu-cuda`, `gpu-directml`) are
optional Cargo features and are not included in these numbers.

## Method

- Command: `kotoba bench <file> --language auto [--to <lang>] --repeat <N>`.
- Audio: 16 kHz mono PCM decoded from the input file by FFmpeg. The sample clips are
  8.7–13.1 s long and contain one continuous sentence each.
  - `fr_demo.mp3` — 11.76 s French
  - `en_demo.mp3` — 12.19 s English
  - `de_demo.mp3` — 8.71 s German
  - `ja_demo.mp3` — 13.08 s Japanese
- Language is set to **auto** for every run, so spoken-language identification
  (`engine-lid`) runs before recognition.
- **ASR** figures are the best of 3 runs per file with **cold model load** (model loaded
  from disk then transcribed) and beam width 4.
- **Translation** runs once per file on the transcript segments with the translation cache
  **disabled**, so the reported `translate_ms` is the real cold cost (model load +
  inference). Pivot routes run both legs inside that time.
- Columns:
  - `decode_ms` — FFmpeg decode of the container to 16 kHz PCM.
  - `asr_ms` — end-to-end recognition call: model load + LID + VAD/segmentation + decode
    + punctuation. RTF is computed against this number, so it includes load time.
  - `load_ms` — portion of `asr_ms` spent loading the ASR pack from disk.
  - `rtf` — real-time factor (`asr_ms / audio_ms`); lower is faster, `< 1` means faster
    than real time.
  - `translate_ms` — cold translation time for all segments (model load included).

## Speech recognition (auto language + transcription)

| File            | Audio (s) | Decode (ms) | ASR total (ms) | Model load (ms) | RTF   | Detected pack   |
| --------------- | --------: | ----------: | -------------: | --------------: | ----- | --------------- |
| `fr_demo.mp3`   |     11.76 |          17 |            635 |             207 | 0.054 | `asr-fr-de`     |
| `en_demo.mp3`   |     12.19 |          16 |            502 |             222 | 0.041 | `asr-en-es-it-pt` |
| `de_demo.mp3`   |      8.71 |          16 |            533 |             227 | 0.061 | `asr-fr-de`     |
| `ja_demo.mp3`   |     13.08 |          17 |            857 |             226 | 0.066 | `asr-ja`        |

Reading the table:

- After the one-time model load (~200–230 ms), recognition itself runs at roughly
  **20–40× real time** on CPU.
- Excluding load, the 11.76 s French clip is transcribed in ≈430 ms and the Japanese clip
  in ≈630 ms with automatic language identification enabled.
- Live mode keeps the model resident, so the per-utterance cost in the overlay is the
  incremental decode + translation, not the load time.

## Speech recognition + cold translation

Each row starts from the same input audio, runs automatic LID + ASR, then translates the
resulting segments to the target language (no cache).

| File          | Route                | Engine            | ASR total (ms) | Translation cold (ms) | End-to-end (ms) |
| ------------- | -------------------- | ----------------- | -------------: | --------------------: | --------------: |
| `fr_demo.mp3` | fr → en              | OPUS-MT `tr-fr-en` |            678 |                 1 551 |          2 229  |
| `en_demo.mp3` | en → fr              | OPUS-MT `tr-en-fr` |            543 |                 1 670 |          2 213  |
| `ja_demo.mp3` | ja → en              | OPUS-MT `tr-ja-en` |            750 |                 1 452 |          2 202  |
| `en_demo.mp3` | en → ja              | M2M100 `tr-en-ja`  |            395 |                 5 414 |          5 809  |
| `fr_demo.mp3` | fr → ja (via en)     | OPUS-MT + M2M100  |            534 |                 7 021 |          7 555  |

Observations:

- Single-leg OPUS-MT translation costs ~1.5 s cold, including loading the quantised
  Marian model once; the process keeps the session in memory and reuses it for later
  segments.
- `en → ja` uses the larger multilingual M2M100 418M model and costs ~5.4 s cold for a
  full 12 s sentence including model load.
- The `fr → ja` pivot chains `tr-fr-en` then `tr-en-ja`; both legs are represented in the
  7.0 s figure.
- In live mode the translation model stays loaded and segments are short, so per-cue
  latency is well below the cold end-to-end numbers above.

## Memory (peak RSS, whole CLI process)

| Workload                                   | Peak RSS (approx.) |
| ------------------------------------------ | -----------------: |
| ASR only (TinyASR pack + VAD + LID)        |            108 MB  |
| ASR + OPUS-MT translation (`fr → en`)      |            644 MB  |
| ASR + M2M100 translation (`en → ja`)       |       1.7 – 2.3 GB |
| Desktop app idle (Tauri process)           |            163 MB  |
| WebKitGTK main window (idle)               |            261 MB  |
| WebKitGTK overlay window (idle)            |            122 MB  |
| WebKit network process                     |             54 MB  |

The desktop app footprint is split across the Rust host and WebKit's processes; total
idle RSS observed was ≈600 MB. Loading an ASR pack adds ≈100 MB; adding a translation
pack adds the model working set shown above (M2M100 is the heavy one).

## Build / distribution sizes

| Artifact                                        | Size       |
| ----------------------------------------------- | ---------: |
| `Kotoba Live_0.1.0_amd64.deb` (Linux installer) | ≈159 MiB   |
| Installed size (`Installed-Size`)               | ≈398 MB    |
| Bundled `ffmpeg` sidecar                        | ≈174 MB    |
| Bundled `ffprobe` sidecar                       | ≈174 MB    |
| `kotoba-live` executable                        | ≈44 MB     |
| `Kotoba.Live_0.1.0_x64-setup.exe` (Windows installer) | ≈340 MiB (356 MB) |
| Windows payload (`kotoba-live.exe` / `ffmpeg.exe` / `ffprobe.exe` / `DirectML.dll`) | 43 / 83 / 63 / 18.5 MB, plus a 295 MB embedded WebView2 offline installer |

No models are embedded: the installer ships the app, engine and FFmpeg sidecars only.
Model packs are downloaded on demand (see [MODELS.md](MODELS.md)); a typical bilingual
setup is 300–600 MB.

## Reproducing

```bash
# 1. Install models once into a data directory (or use the Models page in the app)
export KOTOBA_DATA_DIR=/path/to/data
target/release/kotoba models install engine-vad engine-lid engine-para \
  asr-fr-de asr-en-es-it-pt asr-ja tr-fr-en tr-en-fr tr-ja-en tr-en-ja

# 2. ASR + automatic language identification (best of 3 by default)
scripts/bench.sh fr_demo.mp3 en_demo.mp3 de_demo.mp3 ja_demo.mp3

# 3. ASR + translation, one file per direction
TO=en LANGUAGE=auto REPEAT=3 scripts/bench.sh fr_demo.mp3
TO=fr LANGUAGE=auto REPEAT=3 scripts/bench.sh en_demo.mp3
TO=en LANGUAGE=auto REPEAT=3 scripts/bench.sh ja_demo.mp3
TO=ja LANGUAGE=auto REPEAT=3 scripts/bench.sh en_demo.mp3
TO=ja LANGUAGE=auto REPEAT=3 scripts/bench.sh fr_demo.mp3

# 4. Arbitrary audio/video files work the same way
TO=en REPEAT=5 scripts/bench.sh /path/to/recording.mp4
```

`scripts/bench.sh` prints the CPU model and a UTC timestamp in its header, then the raw
TSV table (`file`, `audio_s`, `decode_ms`, `asr_ms`, `load_ms`, `rtf`, `segments`,
`words`, `translate_ms`, `model`). Set `KOTOBA_BIN` to benchmark another build, and
`REPEAT` / `TRANSLATE_REPEAT` to control repetitions.

## Caveats

- Numbers come from short (≈9–13 s) single-sentence clips on a 6-core laptop CPU; longer
  files amortise model load and typically lower the RTF further.
- These benchmarks measure speed and memory, not accuracy. There is no WER or BLEU
  evaluation suite in the repository.
- timings vary with CPU load, thermal state and thread count (`settings.live_threads` /
  `--threads`); absolute milliseconds will differ on other machines, while RTF and memory
  orders of magnitude should hold.
