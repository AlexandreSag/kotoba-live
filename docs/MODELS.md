# Kotoba Live — Model catalogue

Kotoba Live ships **no models inside the installer**. Instead, it embeds a manifest of
verified model packs and downloads only the ones you choose from GitHub and Hugging Face.
Once a pack is installed, transcription, translation and subtitle burn-in work with the
network completely disconnected.

## Pack overview

| Category      | Packs | Total download | Typical size | Runtime          | Licences                          |
| ------------- | ----: | -------------: | ------------ | ---------------- | --------------------------------- |
| Engine        |     3 |        6.5 MB  | 0.7–3.9 MB   | TinyASR / ONNX   | MIT, Apache-2.0                   |
| Speech (ASR)  |    38 |       1.35 GB  | 30–40 MB     | TinyASR v10 INT4 | Apache-2.0                        |
| Translation   |    12 |       2.67 GB  | 112–640 MB   | ONNX Runtime     | CC-BY-4.0 (11), CC-BY-NC-4.0 (1)  |
| **Total**     | **53**| **4.03 GB**    |              |                  |                                   |

You normally install **3 engine files + one or two speech packs + one or two translation
packs**, i.e. roughly 300–600 MB for a complete bilingual workflow.

### Engine packs

| Pack          | Role                                     | Size   | RAM (approx.) | Licence     | Source |
| ------------- | ---------------------------------------- | ------ | ------------- | ----------- | ------ |
| `engine-vad`  | Voice activity detection (Silero VAD)    | 1.9 MB | 30 MB         | MIT         | TinyASR v10 |
| `engine-lid`  | Spoken-language identification (tinylid) | 3.9 MB | 60 MB         | Apache-2.0  | TinyASR v10 |
| `engine-para` | Punctuation / paragraph model (tinypar)  | 0.7 MB | 20 MB         | Apache-2.0  | TinyASR v10 |

`engine-vad` is required for every transcription. `engine-lid` is required when the spoken
language is set to **Automatic detection**.

### Speech recognition — TinyASR v10

All 38 speech packs come from [TinyASR](https://github.com/dkaraush/tinyasr) pinned at
commit `c2e03f26442ab2e4b9e14c3919a85eede2f86d84` and licensed under Apache-2.0. They are
INT4 quantised models (30–40 MB on disk, ~130 MB of RAM) executed with TinyASR's SIMD CPU
kernels; no GPU is needed for recognition.

- 94 language/variant codes in total, grouped into 38 multilingual packs (e.g.
  `asr-en-es-it-pt` covers English, Spanish, Italian and Portuguese).
- **Japanese mode**: `asr-ja` exposes three selectable scripts — `ja` (kanji + kana),
  `ja-Hira` (hiragana) and `ja-Kana` (katakana). The script is chosen in the Live page,
  the Import page or Settings; the engine can also combine Japanese with English
  translation packs.
- Recommended packs are highlighted in the Model manager (Arabic, Chinese, English /
  Spanish / Italian / Portuguese, French / German, Hindi / Marathi / Urdu, Japanese,
  Korean, Persian, Russian / Ukrainian, Uzbek, Khmer…).

### Translation — OPUS-MT (Marian) and M2M100

| Pack        | Direction   | Engine       | Size    | Licence      | Upstream                                              |
| ----------- | ----------- | ------------ | ------- | ------------ | ----------------------------------------------------- |
| `tr-fr-en`  | French → EN | OPUS-MT      | 235 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-fr-en (ONNX, quantised)           |
| `tr-en-fr`  | EN → French | OPUS-MT      | 235 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-en-fr                             |
| `tr-ja-en`  | JA → EN     | OPUS-MT      | 239 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-ja-en                             |
| `tr-en-ja`  | EN → JA     | **M2M100**   | 640 MB  | CC-BY-NC-4.0 | Xenova/m2m100_418M (quantised)                         |
| `tr-en-es`  | EN → ES     | OPUS-MT      | 119 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-en-es                             |
| `tr-es-en`  | ES → EN     | OPUS-MT      | 119 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-es-en                             |
| `tr-en-de`  | EN → DE     | OPUS-MT      | 230 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-en-de                             |
| `tr-de-en`  | DE → EN     | OPUS-MT      | 112 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-de-en                             |
| `tr-en-zh`  | EN → ZH     | OPUS-MT      | 120 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-en-zh                             |
| `tr-zh-en`  | ZH → EN     | OPUS-MT      | 253 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-zh-en                             |
| `tr-en-ru`  | EN → RU     | OPUS-MT      | 118 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-en-ru                             |
| `tr-ru-en`  | RU → EN     | OPUS-MT      | 246 MB  | CC-BY-4.0    | Helsinki-NLP/opus-mt-ru-en                             |

Why M2M100 for English → Japanese? The original `Helsinki-NLP/opus-mt-en-jap` checkpoint
produces unusable output, so Kotoba Live uses Meta's M2M100 418M (quantised) for this
direction. It is published under **CC-BY-NC-4.0**, i.e. **non-commercial use only**; the
app shows this restriction on the model card. Replace it with a commercially licensed
checkpoint by adding a new Marian/M2M100 pack to the manifest.

#### Routes and pivots

- A **direct** pack is used when installed: `tr-{src}-{tgt}`.
- Pairs without a direct pack automatically **pivot through English**: for example
  French → Japanese requires `tr-fr-en` and `tr-en-ja`; Japanese → French requires
  `tr-ja-en` and `tr-en-fr`; German → Spanish requires `tr-de-en` and `tr-en-es`.
- Same-language pairs need no pack and translation is skipped.
- If a route is impossible the engine returns `no_translation_route` with the exact missing
  packs so the interface can list them.

The UI exposes 12 translation packs covering 7 languages (`fr`, `en`, `ja`, `es`, `de`,
`zh`, `ru`), which through pivots gives every ordered pair among them except the two
M2M100-only cases (which are available through English).

## Download, integrity and storage

- Every file entry in `crates/kotoba-core/models_manifest.json` carries its HTTPS URL
  (pinned to a GitHub commit or Hugging Face revision), byte size and SHA-256 digest.
- Downloads are streamed to temporary `.part` files; an interrupted install resumes by skipping files that are already complete and match their digest.
- After the last byte, each file is hashed (SHA-256). A mismatch discards the download and
  reports `checksum_mismatch`; the model is never activated on unverified bytes.
- Gzip-compressed TinyASR files are inflated after verification.
- Model files are stored under the OS application-data directory:

| OS      | Location                                                        |
| ------- | --------------------------------------------------------------- |
| Windows | `%APPDATA%\com.kotobalive.app\models\`                          |
| macOS   | `~/Library/Application Support/com.kotobalive.app/models/`       |
| Linux   | `~/.local/share/com.kotobalive.app/models/`                     |

Set `KOTOBA_DATA_DIR=/some/dir` to relocate everything (settings, history, recordings and
models) — used by the CLI, tests and portable setups.

- Removing a pack in the Model manager deletes its files and frees the space immediately.
- No model, licence key or account is needed at runtime beyond what is stored locally.

## Network activity

The only outbound requests Kotoba Live ever performs are model downloads when you click
**Download** in the Model manager (or **Install everything** in the quick setup). There is
no telemetry, update check, analytics or cloud API. Fonts (Inter variable) are bundled in
the application binary.

- **Mirror fallback.** Translation packs are hosted on `huggingface.co`. When that host is
  unreachable (connection reset during TLS, timeouts, HTTP errors), the downloader retries
  the same immutable path on `hf-mirror.com`. Every file is still checked against the
  manifest SHA-256, so a mirror cannot substitute content. `KOTOBA_HF_MIRROR` overrides the
  mirror origin (an empty value disables it); `KOTOBA_HF_ENDPOINT` overrides the official
  origin.
- **Proxies.** `HTTPS_PROXY`, `HTTP_PROXY` and `ALL_PROXY` (HTTP or SOCKS5) are honoured
  for downloads. On Windows, when none of these variables is set, the system proxy from
  *Internet Settings* (the one VPN and proxy clients usually enable) is used automatically.

## Adding or updating a pack

`crates/kotoba-core/models_manifest.json` is embedded with `include_str!` at compile time.
The generator script `scripts/generate_manifest.py` documents how packs are described
(id, category, languages, files, SHA-256, runtime files, licence, RAM estimate,
recommendation flag). After editing the manifest, run `cargo test -p kotoba-core` — the
manifest consistency tests verify ids, checksums, file sizes and route coverage.

## Attribution

- **TinyASR** and its model packs — © dkaraush, Apache-2.0.
- **Silero VAD** — © Silero Team, MIT.
- **OPUS-MT** models — © Helsinki-NLP, CC-BY-4.0.
- **M2M100** — © Meta AI, CC-BY-NC-4.0 (non-commercial).
- **ONNX Runtime** — © Microsoft, MIT.
- **FFmpeg** — GPL/LGPL (sidecar binaries, unmodified).
- **Lucide** icons — ISC.
- **Inter** typeface — SIL Open Font License 1.1.
