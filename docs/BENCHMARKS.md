# Kotoba Live — Benchmarks

The 0.4.0 tests use real models with the CLI and the desktop capture pipeline.
See the reproduction steps below. The earlier short-clip tables use `kotoba bench`
through `scripts/bench.sh`.

## Overlay replay after 0.4.0

Run `node scripts/replay_overlay.mjs /path/to/runs/*/trace/live.jsonl` after
`npm ci`. Replaying the six 0.4.0 GPU traces below through both display rules
reduced changes to a strict shorter prefix or suffix from 15 to 5 on A
(JA 9 → 3, EN 2 → 2, FR 4 → 0). B had zero in all three modes under both rules.
This counts normalized source changes, including possible legitimate corrections.
It measures neither screen paint time nor translation accuracy. The reducer only
holds a sentence when new finalized segments match its beginning. New speech
replaces it immediately. Stored segments and engine timings stay unchanged.

## 0.4.0 evaluation · 2027-01-01

Two complete audio tracks from [FN42T38Ok4k](https://www.youtube.com/watch?v=FN42T38Ok4k)
(A, 105.14 s) and [p8uEJBTwXoc](https://www.youtube.com/watch?v=p8uEJBTwXoc)
(B, 67.07 s). Linux, i7-10750H, 62 GiB RAM, RTX 3060 Laptop 6 GiB.
One pass per combination unless specified. The host was shared. These are development
measurements, not guarantees. Import used the original WebM audio, with no subtitle
tracks supplied to the engine. Live used 48 kHz stereo WAV playback in real time
through a PulseAudio monitor in Xvfb. No video or dialogue is redistributed.

### Import

Wall seconds include startup, decoding, recognition, translation and JSON export.
RSS is GNU time maximum resident set size in MiB (largest process, not a simultaneous
sum of all children). VRAM is whole-device peak sampled at 200 ms. ASR-only TinyASR
used beam 4. OPUS ran with CUDA. Qwen3 Q4_K_M ran through llama.cpp b13880 with
automatic fitting. All three used the same TinyASR source, 19 cues on A and 9 on B.
The matrix predates the addition of explicit alias enforcement. No aliases were used.

| Engine and target | A seconds | A RSS / VRAM MiB | B seconds | B RSS / VRAM MiB | B chrF / 100 |
|---|---:|---:|---:|---:|---:|
| TinyASR JA | 3.10 | 216 / 1 | 1.60 | 183 / 1 | — |
| faster-whisper large-v3 JA | 87.67 | 4035 / CPU | 51.33 | 3920 / CPU | — |
| OPUS EN | 6.52 | 944 / 813 | 4.16 | 926 / 781 | 27.04 |
| OPUS FR via EN | 9.67 | 1305 / 1439 | 6.13 | 1295 / 1439 | **38.59** |
| Qwen3 4B EN | 10.46 | 2707 / 3157 | 5.77 | 2707 / 3155 | 31.56 |
| Qwen3 4B FR | 11.14 | 2707 / 3157 | 5.88 | 2707 / 3155 | 28.49 |
| Qwen3 8B EN | 22.34 | 5125 / 4773 | 13.35 | 5125 / 4771 | **32.35** |
| Qwen3 8B FR | 25.11 | 5125 / 4773 | 14.21 | 5121 / 4771 | 35.13 |

A has Japanese rolling automatic captions, an imperfect reference. Character error
rate was **23.04% TinyASR vs 7.05% faster-whisper**. B has English and French captions
including production cards, no Japanese reference in the test set. No CER is claimed
for B or translation score for A. chrF uses alphanumeric NFKC text, n=1…6, β=2,
on the whole track. Scores are not directly comparable to tokenized BLEU or a
listening panel. The direct 8B model won EN here. The lighter pivot won FR.

The integrated faster-whisper 1.2.1 CPU INT8 run used four threads, beam 3,
temperature zero, word timestamps and windows cut near quiet intervals. It produced
29 and 14 cues. A separate preliminary whole-file five-thread beam-5 experiment
took 71.48 and 226.66 seconds excluding model load. Those settings and load differed.

**Name and dialogue audit.** On B we checked three audible names (Yuji Itadori,
Sukuna and Panda), accepting phonetic katakana. TinyASR recovered 0/3 as intended,
even in a separate run with the three Japanese hints. Whisper recovered 3/3
phonetically, without canonical kanji for the first two. No unassisted translation
of the TinyASR text recovered all three. On A Whisper itself alternated between
Denji and Renji. A glossary is useful only when the underlying mapping is correct.

A qualitative review of B exposed fluent but invented greetings in OPUS, a
misplaced reference to Jacob in 4B French, and an invented name in 8B French.
On the distrust line, 8B preserved the plural addressee in French, while 4B
changed the meaning entirely. All three struggled with the last challenge.
These are observations from output inspection. There was no independent native
speaker rating or blind naturalness study. Neither structural checks nor
context make the output publication-ready without review.

**Memory and timing controls.** B plus 1,800 seconds of generated silence, FLAC,
fixed JA, same beam, before and after the streaming change alone, byte-identical
SRT. Peak RSS fell from 315,220 to 200,112 KiB (−36.5%). Wall time was 4.37 vs
4.50 s. This isolates PCM retention. Dense speech still grows the word list.
After the separate word alignment change, B cue one ended at 5.280 s instead of
8.259 s (reference 5.255 s). A 300-frame 1080p30 test source encoded with
system FFmpeg h264_nvenc p4/hq. No new NVENC speedup was measured.

A separate **assisted** run on B with Qwen3 4B and two manually supplied mappings
(`板取裕二=Yuji Itadori`, `少な=Sukuna`) preserved both names in EN and FR.
That is 2/2 supplied terms, not spontaneous name recognition. The metaphor in the
opening line was still mistranslated. The original Japanese, all nine cue boundaries and word metadata matched
the unassisted import. chrF reached 33.73 EN and 32.42 FR in this assisted run.

**End-to-end Studio on B.** The final CLI engine (9410494) also ran both
stages together on CPU, with faster-whisper large-v3 INT8 (beam 3, five threads)
then Qwen3 8B Q4_K_M. No external glossary was supplied. Each language had a
fresh ASR pass. There were 14 translated cues per language.

| Target | Wall s | Translation s | Max RSS MiB | chrF / 100 |
|---|---:|---:|---:|---:|
| EN | 128.53 | 75.66 | 5969 | **40.87** |
| FR | 176.79 | 86.12 | 5976 | **44.84** |

The FR transcription overlapped the Debian live test. These wall times do not
isolate language effects. Both scores improved over TinyASR + OPUS on this track,
but the experiment changes recognition, segmentation and translation together.
The additional Panda line survived in both languages. The French output repeated
the curse-chain clause across two cues and lost the Sukuna name. English rendered
the name as Skuna. Neither result reliably conveyed Jacob's Ladder. A higher
character-overlap score still warrants a manual pass.

### Live

Development build with CUDA, balanced OPUS, beam 4, session learning enabled,
Japanese fixed, three hints on B. The replay used the live changes from 209f30d
before the final queue bounds and stop-drain change. The release Linux packages
use CPU ONNX. Timestamps measure backend snapshots, not optical display latency.
The time origin is the playback command aligned with the actual recording by
waveform correlation. Latencies are relative to the last ASR word end, not the
start of speech. B EN and FR were repeated after concurrent ASR/build work ended.

| Track | First JA ms | Corrections ms | Final JA ms | Updated translation ms | Final translation ms | RSS / GPU MiB |
|---|---:|---:|---:|---:|---:|---:|
| A JA | 493 / 930 | 453 / 1650 | 3613 / 9716 | — | — | 333 / 341 |
| A EN | 572 / 1255 | 525 / 2055 | 2834 / 9087 | 663 / 1559 | 2840 / 9264 | 973 / 1153 |
| A FR | 578 / 1118 | 545 / 1947 | 3999 / 9771 | 770 / 1820 | 4243 / 9875 | 1133 / 3564 |
| B JA | 440 / 1002 | 477 / 1288 | 2815 / 5929 | — | — | 305 / 341 |
| B EN | 608 / 893 | 513 / 1139 | 3002 / 6526 | 661 / 1123 | 3003 / 6571 | 960 / 3460 |
| B FR | 468 / 1016 | 542 / 1324 | 2887 / 6212 | 788 / 1501 | 2888 / 6508 | 1102 / 1847 |
| B EN under load | 829 / 2086 | 619 / 2061 | 3143 / 6180 | 832 / 2146 | 3216 / 6230 | 951 / 1153 |
| B FR under load | 652 / 2000 | 580 / 2147 | 3276 / 9248 | 967 / 2743 | 3545 / 9494 | 1114 / 1847 |

Each latency cell is median / P95. First means a changed partial after an empty
snapshot. A substring already present in the last 12 s is classified separately
as a replay (can also be genuine repetition). Corrections are visible changes
that cease to extend the normalized open phrase. Translation updates count a
changed nonempty partial translation. Final means the first snapshot of each
committed ID, excluding the end-of-session paragraph rewrite. The last translation
may not have arrived for every ID before that rewrite. GPU samples are device-wide
and include other processes. No DirectML inference measurements were made.

| Track | First / extension / correction / replay counts | Replay P95 ms | Accuracy |
|---|---:|---:|---:|
| A JA | 21 / 51 / 48 / 5 | 9294 | CER 17.89% |
| A EN | 22 / 51 / 50 / 2 | 2651 | CER 12.74% |
| A FR | 20 / 58 / 38 / 7 | 9186 | CER 17.89% |
| B JA | 11 / 23 / 27 / 0 | — | no JA reference |
| B EN | 9 / 23 / 28 / 1 | 1784 | chrF 28.13 |
| B FR | 10 / 24 / 28 / 1 | 2054 | chrF 39.49 |

The 0.5–0.6 s objective holds approximately for median initial source display in
these runs, not for tail latency, translation or finalization. On A an already
visible phrase was committed in fragments after a pause. The remainder reappeared
over nine seconds late. Do not equate time to first text with stable captions.
The earlier 0.3.1 tables below used a different fresh-partial metric.

The signed Debian build (8ee8d74, CPU ONNX) also ran B in FR while CPU Whisper
was active. It saved all 13 cues with translations. First display was 1006 / 2377 ms,
corrections 1089 / 1950 ms, final source 4949 / 10748 ms and final translations
5212 / 11376 ms. Peak app RSS was 1756 MiB. This stress test is not a controlled
CPU versus CUDA comparison. Repeating the same Debian test without a concurrent
import produced 11/11 translated cues and 38.65 chrF. First display was 737 / 2431 ms
(8 new partial starts), corrections 882 / 1860 ms, final source 3063 / 7900 ms and
final translations 3354 / 8082 ms. Peak app RSS was 1738 MiB. The packaged CPU
build missed the initial display target in both runs.

### Reproduce

Use authorized local media and VTT files. The CLI flags below use beam 4 by default.
Run the same command without --to for source only, or without --studio for OPUS.
Set the translation device in the data directory for OPUS. For the Whisper comparison
use --whisper /absolute/model/folder --device cpu --threads 4 --beam 3.

```bash
/usr/bin/time -v kotoba transcribe B.webm --language ja --to fr --no-history \
  --format json --out B.json --studio /models/Qwen3-4B-Q4_K_M.gguf
python3 scripts/score_subtitles.py B.json --target B.fr.vtt
python3 scripts/score_subtitles.py A.json --ja A.ja.vtt
python3 scripts/score_subtitles.py run-directory --source B.16k.wav --target B.fr.vtt
```

For live use a fresh KOTOBA_DATA_DIR at run-directory/data with recording enabled.
Set KOTOBA_TRACE to run-directory/trace/live.jsonl, select system capture, start
listening, record epoch milliseconds in trace/play_start.txt immediately before
paplay, then stop after the tail. Keep the saved recording. The alignment WAV
is the same playback audio converted to 16 kHz mono signed PCM16. Install numpy
for live scoring. Optional samples.csv (rss_kb) and gpu.csv (mem_used_mb) supply
peak memory. JSON metrics contain [count, median, P95] or null for missing data.
Traces contain private dialogue. Do not upload them with a benchmark report.

## Earlier measurements (0.3.1 and prior)

### Environment

| Component        | Value                                                                 |
| ---------------- | --------------------------------------------------------------------- |
| CPU              | Intel Core i7-10750H, 6 cores / 12 threads @ 2.60 GHz                 |
| RAM              | 62 GB                                                                 |
| OS               | Linux (Ubuntu 24.04), headless Docker container                       |
| Rust             | 1.101.0, release profile (`opt-level = 3`, thin LTO)                  |
| Tauri            | 2.13.1                                                                |
| FFmpeg / FFprobe | static build `N-131207-gda8c815cd5` (bundled as sidecars in the app)  |
| ONNX Runtime     | ONNX Runtime 1.31.0, `ort` 2.0.0-rc.15 prebuilt bundle, **CPU execution provider** (plus CUDA 13.0 EP in the GPU section) |
| GPU (GPU section only) | NVIDIA GeForce RTX 3060 Laptop GPU (6 GB, Ampere), driver 580.196.11, CUDA 13.0 runtime libraries |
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

## Live subtitles — before/after on real YouTube audio

Measured with the real desktop app (release build, `gpu-cuda` feature) capturing **system
audio** through the PulseAudio monitor of a null sink playing the video's 16 kHz track —
no test feeder. Two Japanese videos were replayed in full, once with transcription only
and once translating to English and to French, on CPU and CUDA translation:

- `p8u` — <https://www.youtube.com/watch?v=p8uEJBTwXoc> (60 s, reference EN/FR captions)
- `fn` — <https://www.youtube.com/watch?v=FN42T38Ok4k> (105 s, reference JA auto-captions)

Method:

- The app writes a WAV recording of the captured stream and an opt-in JSONL trace
  (`KOTOBA_TRACE`). The recording is aligned sample-exactly to the played WAV by FFT
  cross-correlation (drift 0 ms, playback offset within one buffer), so every trace event
  maps to a true stream position and wall-clock time. The streaming pipeline is decomposed
  from the trace: capture latency (speech end → PCM pushed to the recogniser) is 0–12 ms,
  the bounded input queue adds 70–107 ms median (190–330 ms P95), and on-device recognition
  takes 370–440 ms median (680–1500 ms P95).
- **Partial source / partial translation (first display)** — delay between the end of the
  speech covered by a cue and the first snapshot that displays it (source text, or its
  partial translation), in ms median / P95. Updates that only re-display text the user has
  already seen (streaming re-decode rollbacks, discarded cues) are excluded, because they
  never delay the first readable subtitle. **Source all-updates P95** is the raw P95 over
  every source snapshot and update, shown to make the rollback tail explicit.
- **Sentence freeze** — delay between the end of the last word of a committed phrase and
  the commit event that finalises it in the transcript (this is also what queues its final
  translation; rows before 0.3.0 committed coarser whole-utterance chunks, shown here for
  reference).
- **Translation after commit** — delay between the commit and the first snapshot showing
  its translation (cache hits from the partial translation make this ~1 ms).
- **Accuracy** — chrF / BLEU against the reference subtitles (p8u EN/FR); for fn only the
  Japanese reference was available (YouTube rate-limited the EN/FR subtitle download), so
  source chrF and CER are reported. YouTube auto-caption rolling duplicates are removed.
- **CPU / GPU** — mean process-tree CPU during playback (6 cores / 12 threads). Peak RSS
  was 1.0–1.8 GB with translation loaded (vs 1.1–1.8 GB before). GPU utilisation, memory
  and board power were sampled every 250 ms with NVML during playback on the CUDA runs.
- Accuracy and profile tuning are from the 0.3.0 measurements; the CUDA rows below were
  re-run on the 0.3.1 build after capping CUDA sessions' CPU-fallback thread pool at 4
  (see GPU utilisation).

### p8u (60 s)

| Scenario | Source first display med / P95 (ms) | Translation first display med / P95 (ms) | Source all-updates P95 (ms) | Sentence freeze med / P95 (ms) | Translation after commit med / P95 (ms) | Accuracy | CPU |
| --- | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| none · cpu | 2116 / 3639 → 464 / 883 | — / — → — / — | 3639 → 904 | 3001 / 5509 → 1930 / 6353 | — / — → — / — | — → — | 272% → 259% |
| none · gpu | 2194 / 3614 → 473 / 725 | — / — → — / — | 3614 → 803 | 3103 / 5442 → 2791 / 12653 | — / — → — / — | — → — | 280% → 257% |
| en · cpu | 2319 / 3697 → 501 / 806 | 3150 / 3720 → 520 / 971 | 3753 → 1028 | 2987 / 5417 → 2310 / 8336 | 113 / 462 → 1 / 367 | chrF 0.21 / BLEU 5.5 → chrF 0.30 / BLEU 6.3 | 364% → 366% |
| en · gpu | 2318 / 3893 → 508 / 969 | 3078 / 3647 → 522 / 1052 | 3798 → 1304 | 3173 / 6237 → 2205 / 12617 | 73 / 230 → 2 / 258 | chrF 0.21 / BLEU 4.2 → chrF 0.31 / BLEU 10.2 | 328% → 320% |
| fr · cpu | 2240 / 3679 → 532 / 983 | 4042 / 4872 → 602 / 1423 | 4027 → 1422 | 3101 / 4376 → 2770 / 8634 | 645 / 1513 → 1 / 916 | chrF 0.24 / BLEU 6.5 → chrF 0.39 / BLEU 12.6 | 430% → 434% |
| fr · gpu | 2291 / 4133 → 494 / 929 | 3037 / 3977 → 536 / 942 | 4104 → 1480 | 2748 / 4883 → 2258 / 8388 | 61 / 471 → 1 / 556 | chrF 0.32 / BLEU 9.4 → chrF 0.39 / BLEU 12.4 | 351% → 333% |

### fn (105 s)

| Scenario | Source first display med / P95 (ms) | Translation first display med / P95 (ms) | Source all-updates P95 (ms) | Sentence freeze med / P95 (ms) | Translation after commit med / P95 (ms) | Accuracy | CPU |
| --- | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| none · cpu | 2195 / 3349 → 473 / 837 | — / — → — / — | 3382 → 1330 | 3416 / 8227 → 2313 / 8261 | — / — → — / — | src chrF 0.78 / CER 0.13 → chrF 0.79 / CER 0.13 | 316% → 302% |
| none · gpu | 2110 / 3465 → 461 / 721 | — / — → — / — | 3837 → 1007 | 3348 / 28636 → 2196 / 8369 | — / — → — / — | src chrF 0.64 / CER 0.32 → chrF 0.77 / CER 0.14 | 315% → 288% |
| en · cpu | 2201 / 3609 → 485 / 870 | 3127 / 5798 → 522 / 958 | 4199 → 2633 | 3309 / 5828 → 2290 / 9417 | 721 / 1593 → 2 / 277 | src chrF 0.73 / CER 0.21 → chrF 0.76 / CER 0.17 | 450% → 418% |
| en · gpu | 2161 / 3507 → 486 / 797 | 2628 / 5842 → 514 / 903 | 5216 → 1384 | 3324 / 29079 → 2604 / 8996 | 73 / 732 → 2 / 233 | src chrF 0.65 / CER 0.31 → chrF 0.78 / CER 0.17 | 366% → 354% |
| fr · cpu | 2247 / 3971 → 545 / 966 | 3587 / 5092 → 600 / 1414 | 4117 → 1512 | 3342 / 30833 → 2614 / 6669 | 237 / 3481 → 1 / 472 | src chrF 0.60 / CER 0.37 → chrF 0.77 / CER 0.13 | 560% → 523% |
| fr · gpu | 2266 / 3454 → 504 / 994 | 3127 / 4801 → 565 / 1286 | 4148 → 1518 | 3394 / 7839 → 2610 / 8780 | 809 / 1615 → 2 / 381 | src chrF 0.72 / CER 0.21 → chrF 0.78 / CER 0.13 | 399% → 375% |

Reading the tables:

- **First-display latency is inside the targets on every scenario, CPU and GPU alike.**
  Source partials drop from ~2.1–2.3 s median (P95 3.3–4.1 s) to **0.46–0.55 s median and
  0.72–0.99 s P95** (target < 1 s). Partial translations drop from ~2.6–4.0 s median (P95
  3.6–5.8 s) to **0.51–0.60 s median and 0.90–1.42 s P95** (target < 2 s).
- The all-updates source P95 is higher (0.80–2.63 s) because the streaming recogniser
  occasionally rolls back and re-displays an already shown cue (for example fn en CPU
  2.63 s); those updates refine text the viewer already reads, so they are reported
  separately rather than mixed into first-display latency. Per-job translation inference
  stays at 98–185 ms median on GPU (168–337 ms on CPU).
- Sentences are finalised 0.7–1.1 s sooner (median 1.9–2.8 s after the last word instead
  of 3.0–3.4 s); P95 freeze tails (6–13 s) are unpunctuated speech stretches that the
  recogniser only closes on a pause or the 10 s cap. The committed translation is applied
  in **1 ms median** (cache hit from the partial translation), P95 233–916 ms.
- Accuracy improves on every measured axis: p8u EN chrF 0.21 → 0.30–0.31 and BLEU
  4.2–5.5 → 6.3–10.2; p8u FR chrF 0.24–0.32 → 0.39 and BLEU 6.5–9.4 → 12.4–12.6;
  fn Japanese CER 0.13–0.37 → 0.13–0.17 (chrF 0.77–0.79), thanks to character-level
  segmentation, cleanup and shorter, better-timed cues.
- Process CPU is comparable to the baseline (within a few percent; lower on the heavier fn
  runs, e.g. fn fr 560% → 523%) while latency drops 3–6×.

### GPU utilisation (CUDA translation)

NVML sampled at 250 ms during each tuned CUDA playback (`final2` runs, after the CUDA
session CPU-fallback threads were capped at 4):

| Scenario | GPU util avg / P95 / max (%) | GPU mem avg / peak (MB) | Power avg / peak (W) | Partial translation inference med / P95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| p8u · en · gpu | 1.8 / 16 / 24 | 1147 / 1153 | 21.5 / 23.3 | 98.5 / 184.9 |
| p8u · fr · gpu | 4.2 / 25 / 27 | 1837 / 1847 | 21.6 / 25.2 | 191 / 351 |
| fn · en · gpu | 3.0 / 22 / 28 | 1181 / 1185 | 21.2 / 23.0 | 92 / 181 |
| fn · fr · gpu | 6.4 / 27 / 33 | 1840 / 1847 | 21.7 / 24.7 | 185 / 350 |

The GPU is idle most of the time because only warm partial translations run there (short
100–350 ms inference bursts between speech updates); average utilisation is therefore low
(2–6%) while the active bursts reach 24–33%, and board power stays near idle level. Memory
is the two loaded ONNX models plus the CUDA runtime (1.15 GB for the single en/fr model,
1.85 GB for the two-pack ja → en → fr route). Capping the ORT intra-op pool at 4 threads
for GPU sessions (only quantized fallback ops and I/O run on CPU) leaves cores for the
recogniser; on the previously spikiest scenario (fn ja → en on GPU) source partial P95
dropped 2591 → 1385 ms and translation P95 2522 → 1312 ms, with other medians unchanged.

### NVENC encode (burn-in)

Burn-in hardware encoding uses `h264_nvenc -preset p4 -tune hq -rc vbr -b:v 0 -cq <crf>
-pix_fmt yuv420p` instead of the previous `-preset p5 -rc vbr -cq <crf>`. Benchmark on the
RTX 3060 (driver 580.196.11, FFmpeg 6.1.1, synthetic 1920×1080 30 fps 30 s `testsrc2`
source, constant-quality cq 20):

| Encoder | Wall time (30 s clip) | Speed | Output size |
| --- | ---: | ---: | ---: |
| `h264_nvenc` old args (`p5`, no tune) | 3.76–3.77 s | ~8 fps | 52.12 MB |
| `h264_nvenc` tuning (`p4`, `-tune hq`, `-b:v 0`) | **2.77 s** | **~11 fps** | 52.16 MB (same quality/size) |
| `libx264 -preset medium` (CPU baseline) | 8.77 s | ~3 fps | — |

The tuned NVENC path is ~36% faster encode at the same output size and ~3.2× faster than
the CPU encoder. (The app's bundled FFmpeg sidecar is built against a newer NVENC API than
the 580 driver exports, so this host benchmark used the distribution FFmpeg 6.1.1.)

### Translation profiles

Real runs on p8u (CPU, translation enabled), same build:

| Profile | Run | Partial translation (all updates) med / P95 (ms) | Partial inference med (ms) | Notes |
| --- | --- | ---: | ---: | --- |
| Fast | p8u ja → en | 559 / 1517 | 128 | shorter cues (0.8×), decode budget 1.5× input (cap 160), partial from 3 chars |
| Balanced (default) | p8u ja → en | 581 / 1041 | 168 | 30 CJK / 46 Latin chars, budget 2× (cap 240), partial from 4 chars |
| Quality | p8u ja → fr | 875 / 1511 | 314 | 1.15× cues, budget 2.8× (cap 320), 1.4× chunks, 120 ms partial debounce |

All three stay within the 2 s translation target; Fast cuts per-cue inference by ~25 %,
Quality deliberately adds a 120 ms settle delay and a larger budget for longer cues and
coarser chunking on files. (Quality was measured on the harder two-pack `ja → en → fr`
route, which is why its absolute numbers sit above the English rows.)

### Long files (block processing)

`kotoba transcribe FN42T38Ok4k.wav --language ja --to en` (105 s audio, CLI release build):
decode 0.13 s, transcription **2.65 s (RTF 0.023)**, 19 cues (longest 30 CJK characters),
translation 4.32 s, total 7.4 s. The recogniser streams 0.25 s blocks with bounded memory
and each committed phrase is cut into readable subtitle cues before translation, whose
chunks are bounded by the translation profile.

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
| `Kotoba.Live_0.2.3_amd64.deb` (Linux installer) | ≈68 MiB (71 MB) |
| `Kotoba.Live_0.2.3_amd64.AppImage` (Linux portable) | ≈136 MiB (142 MB) |
| Installed size (`Installed-Size`, deb)          | ≈186 MB    |
| Bundled `ffmpeg` sidecar (Linux / Windows)      | ≈80 / 83 MB |
| Bundled `ffprobe` sidecar (Linux / Windows)     | ≈64 / 63 MB |
| `kotoba-live` executable (Linux / Windows)      | ≈46 / 45 MB |
| `Kotoba.Live_0.2.3_x64-setup.exe` (Windows installer) | ≈340 MiB (357 MB) |
| Windows payload (`kotoba-live.exe` / `ffmpeg.exe` / `ffprobe.exe` / `DirectML.dll` / VC++ runtime DLLs) | 45 / 83 / 63 / 18.5 / 1.2 MB, plus a 295 MB embedded WebView2 offline installer |

Updater signatures (`.sig`) and `latest.json` are a few hundred bytes each and are
published next to the installers on GitHub Releases. The sizes above are those of the
published `0.2.3` artifacts (Linux and Windows; `0.2.0`–`0.2.2` were within 1% of these
figures).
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
- The `kotoba bench` tables measure speed and memory, not accuracy; the live-subtitle
  section above reports chrF / BLEU / CER against reference captions.
- Live GPU utilisation, memory and power come from NVML 250 ms sampling during playback;
  average utilisation is low because translation runs in short bursts between speech
  updates (peaks are reported alongside averages). Live GPU figures cover CUDA only.
- timings vary with CPU load, thermal state and thread count (`settings.live_threads` /
  `--threads`); absolute milliseconds will differ on other machines, while RTF and memory
  orders of magnitude should hold.
- GPU figures come from a single laptop RTX 3060 and a CUDA 13.0 runtime; integrated
  GPUs, DirectML on Windows and other CUDA devices were not measured here. Burn-in
  hardware encoding was benchmarked only for `h264_nvenc` (with distribution FFmpeg 6.1.1
  as noted above); `h264_qsv`, `h264_amf` and `h264_videotoolbox` are implemented and
  unit-tested for argument selection but no Intel/AMD/Apple media hardware was present on
  the measurement host.
