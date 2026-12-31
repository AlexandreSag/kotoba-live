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
| ONNX Runtime     | ONNX Runtime 1.31.0, `ort` 2.0.0-rc.15 prebuilt bundle, **CPU execution provider** (plus CUDA 13.0 EP in the GPU section) |
| GPU (GPU section only) | NVIDIA GeForce RTX 3060 Laptop GPU (6 GB, Ampere), driver 580.196, CUDA 13.0 runtime libraries |
| TinyASR          | v10 INT4 packs, commit `c2e03f26…` (CPU SIMD kernels)                 |
| Translation      | OPUS-MT (Marian) quantised ONNX; M2M100 418M for `en → ja`            |

The ASR, translation and memory tables below were measured with the default CPU build.
The [GPU translation](#gpu-translation-cuda) section compares the same engine built with
the `gpu-cuda` Cargo feature on the same machine with the RTX 3060 exposed.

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
- **Translation** runs on the transcript segments with the translation cache **disabled**.
  With `--repeat 1` each process translates once, so `translate_ms` is the **cold** cost
  (model load + inference), which is what the CPU table below reports. With
  `--repeat N` (`N > 1`) the engine keeps the loaded sessions in memory and the printed
  `translate_ms` is the **last (warm)** iteration — the steady-state latency used in the
  GPU comparison. Pivot routes run both legs inside that time.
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

## GPU translation (CUDA)

Same `kotoba bench` runs with the engine built with `--features gpu-cuda` (ONNX Runtime
1.31.0 CUDA execution provider, CUDA 13.0 runtime) on the RTX 3060 Laptop GPU, using the
same model packs and audio. `settings.json` selected `device: "cpu"` or `"gpu"` and the
engine kept its loaded sessions across repeats.

**Warm translation** — `--repeat 5`, sessions resident, translation cache disabled;
`translate_ms` of the last iteration (single-segment transcripts):

| Route | Engine            | CPU (ms) | CUDA (ms) | Speed-up |
| ----- | ----------------- | -------: | --------: | -------: |
| fr → en | OPUS-MT `tr-fr-en` |      554 |       268 |    2.1× |
| en → fr | OPUS-MT `tr-en-fr` |      641 |       328 |    2.0× |
| ja → en | OPUS-MT `tr-ja-en` |      301 |       148 |    2.0× |
| en → ja | M2M100 `tr-en-ja`  |    3 153 |     1 182 |    2.7× |
| fr → ja | OPUS-MT → M2M100 pivot | 3 732 |  1 461 |    2.6× |

**Cold translation** — `--repeat 1`, fresh process, model load included:

| Route | CPU (ms) | CUDA (ms) |
| ----- | -------: | --------: |
| fr → en | 1 711 | 3 584 |
| en → fr | 1 683 | 1 976 |
| ja → en | 1 365 | 1 847 |
| en → ja | 5 439 | 4 707 |
| fr → ja | 7 028 | 6 270 |

Reading the numbers:

- Once a pack is loaded, CUDA is **2.0–2.7× faster** than the CPU across both model
  families; the M2M100 418M model benefits most.
- The first session for a pack pays CUDA provider startup (≈1.5–2 s), so a single cold
  translation of a small Marian model is slower on the GPU; M2M100 already wins cold.
  The app loads each pack once and reuses the session, so live and file jobs run in the
  warm regime.
- The models are INT8 dynamic-quantised (`DynamicQuantizeLinear` + `MatMulInteger`). The
  CUDA EP has no kernels for those two ops, so they stay on the CPU while the remaining
  nodes run on the GPU (verbose ONNX Runtime placement: encoder 395 CUDA / 146 CPU,
  decoder 1 289 CUDA / 881 CPU). The result is a hybrid execution that still roughly
  halves translation time.
- Only the CUDA EP was measured here. The Windows installer is built with
  `gpu-directml`; per ONNX Runtime's operator kernel table the DirectML EP implements
  both `MatMulInteger` and `DynamicQuantizeLinear`, so it should keep those ops on the
  GPU as well, but no DirectML (Windows) hardware was available in this environment to
  measure it.
- `device: "auto"` resolved to the GPU on this machine (same timings as `gpu` within
  noise); on a host where the provider cannot start, `auto` falls back to the CPU (see
  [ARCHITECTURE.md](ARCHITECTURE.md#hardware-acceleration)).

Reproduction (Linux, NVIDIA GPU, CUDA 13 runtime supplied without touching the system,
e.g. from NVIDIA's `nvidia-*` wheels):

```bash
python3 -m pip install --target /tmp/cuda13-libs --no-deps \
  nvidia-cuda-runtime==13.0.96 nvidia-cublas==13.0.2.14 \
  nvidia-curand==10.4.0.35 nvidia-cuda-nvrtc==13.0.88
export LD_LIBRARY_PATH=/tmp/cuda13-libs/nvidia/cu13/lib
cargo build -p kotoba-cli --release --features gpu-cuda

printf '{"translation":{"device":"gpu"}}' > "$KOTOBA_DATA_DIR/settings.json"
target/release/kotoba bench fr_demo.mp3 --language fr --to en --repeat 5   # warm
target/release/kotoba bench fr_demo.mp3 --language fr --to en --repeat 1   # cold
KOTOBA_ORT_LOG=1 target/release/kotoba translate "Bonjour" --from fr --to en  # EP placement log
```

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
| `Kotoba.Live_0.2.2_amd64.deb` (Linux installer) | ≈68 MiB (71 MB) |
| `Kotoba.Live_0.2.2_amd64.AppImage` (Linux portable) | ≈136 MiB (142 MB) |
| Installed size (`Installed-Size`, deb)          | ≈186 MB    |
| Bundled `ffmpeg` sidecar (Linux / Windows)      | ≈80 / 83 MB |
| Bundled `ffprobe` sidecar (Linux / Windows)     | ≈64 / 63 MB |
| `kotoba-live` executable (Linux / Windows)      | ≈46 / 45 MB |
| `Kotoba.Live_0.2.2_x64-setup.exe` (Windows installer) | ≈340 MiB (357 MB) |
| Windows payload (`kotoba-live.exe` / `ffmpeg.exe` / `ffprobe.exe` / `DirectML.dll`) | 45 / 83 / 63 / 18.5 MB, plus a 295 MB embedded WebView2 offline installer |

Updater signatures (`.sig`) and `latest.json` are a few hundred bytes each and are
published next to the installers on GitHub Releases. The sizes above are those of the
published `0.2.2` artifacts (Linux and Windows; `0.2.0` and `0.2.1` were within 1% of
these figures, the Linux AppImage being byte-for-byte the same size as 0.2.1).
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

# 3. ASR + cold translation, one file per direction
#    (TRANSLATE_REPEAT=1, the default: a single translation call, model load included)
TO=en LANGUAGE=auto TRANSLATE_REPEAT=1 scripts/bench.sh fr_demo.mp3
TO=fr LANGUAGE=auto TRANSLATE_REPEAT=1 scripts/bench.sh en_demo.mp3
TO=en LANGUAGE=auto TRANSLATE_REPEAT=1 scripts/bench.sh ja_demo.mp3
TO=ja LANGUAGE=auto TRANSLATE_REPEAT=1 scripts/bench.sh en_demo.mp3
TO=ja LANGUAGE=auto TRANSLATE_REPEAT=1 scripts/bench.sh fr_demo.mp3

# 4. ASR + warm translation: TRANSLATE_REPEAT=5, the reported translate_ms is the
#    last (warm) iteration with the translation sessions kept in memory
TO=en LANGUAGE=auto TRANSLATE_REPEAT=5 scripts/bench.sh fr_demo.mp3

# 5. Arbitrary audio/video files work the same way
TO=en TRANSLATE_REPEAT=5 scripts/bench.sh /path/to/recording.mp4
```

`scripts/bench.sh` prints the CPU model and a UTC timestamp in its header, then the raw
TSV table (`file`, `audio_s`, `decode_ms`, `asr_ms`, `load_ms`, `rtf`, `segments`,
`words`, `translate_ms`, `model`). Set `KOTOBA_BIN` to benchmark another build, `REPEAT`
for the ASR-only pass and `TRANSLATE_REPEAT` for the translation pass (default `1` =
cold). The GPU section uses `kotoba bench` directly with a `gpu-cuda` build and
`device: "gpu"` in the data directory's `settings.json`.

## Caveats

- Numbers come from short (≈9–13 s) single-sentence clips on a 6-core laptop CPU; longer
  files amortise model load and typically lower the RTF further.
- These benchmarks measure speed and memory, not accuracy. There is no WER or BLEU
  evaluation suite in the repository.
- timings vary with CPU load, thermal state and thread count (`settings.live_threads` /
  `--threads`); absolute milliseconds will differ on other machines, while RTF and memory
  orders of magnitude should hold.
- GPU figures come from a single laptop RTX 3060 and a CUDA 13.0 runtime; integrated
  GPUs, DirectML on Windows and other CUDA devices were not measured here. Hardware video
  encoders for burn-in (`h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_videotoolbox`) are
  implemented and unit-tested for argument selection but could not be executed on this
  host (the bundled FFmpeg requires a newer NVIDIA driver for NVENC, and no Intel/AMD
  media stack was present); burn-in benchmarks are libx264 only.
