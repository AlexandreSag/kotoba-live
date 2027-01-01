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
| Translation   |    12 |       2.67 GB  | 112–640 MB   | ONNX Runtime     | Apache-2.0 (5), Apache-2.0 · CC-BY-4.0 (6), CC-BY-NC-4.0 (1) |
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
| `tr-fr-en` | French → EN | OPUS-MT | 235 MB | Apache-2.0 (Helsinki-NLP) · CC-BY-4.0 (ONNX conversion) | onnx-community/opus-mt-fr-en |
| `tr-en-fr` | EN → French | OPUS-MT | 235 MB | Apache-2.0 (Helsinki-NLP) · CC-BY-4.0 (ONNX conversion) | onnx-community/opus-mt-en-fr |
| `tr-ja-en` | JA → EN | OPUS-MT | 239 MB | Apache-2.0 (Helsinki-NLP) · CC-BY-4.0 (ONNX conversion) | onnx-community/opus-mt-ja-en |
| `tr-en-ja` | EN → JA | **M2M100** | 640 MB | CC-BY-NC-4.0 (M2M100, see below) | Xenova/m2m100_418M |
| `tr-en-es` | EN → ES | OPUS-MT | 119 MB | Apache-2.0 (Helsinki-NLP) | Xenova/opus-mt-en-es |
| `tr-es-en` | ES → EN | OPUS-MT | 119 MB | Apache-2.0 (Helsinki-NLP) | Xenova/opus-mt-es-en |
| `tr-en-de` | EN → DE | OPUS-MT | 230 MB | Apache-2.0 (Helsinki-NLP) · CC-BY-4.0 (ONNX conversion) | onnx-community/opus-mt-en-de |
| `tr-de-en` | DE → EN | OPUS-MT | 112 MB | Apache-2.0 (Helsinki-NLP) | Xenova/opus-mt-de-en |
| `tr-en-zh` | EN → ZH | OPUS-MT | 120 MB | Apache-2.0 (Helsinki-NLP) | Xenova/opus-mt-en-zh |
| `tr-zh-en` | ZH → EN | OPUS-MT | 253 MB | Apache-2.0 (Helsinki-NLP) · CC-BY-4.0 (ONNX conversion) | onnx-community/opus-mt-zh-en |
| `tr-en-ru` | EN → RU | OPUS-MT | 118 MB | Apache-2.0 (Helsinki-NLP) | Xenova/opus-mt-en-ru |
| `tr-ru-en` | RU → EN | OPUS-MT | 246 MB | Apache-2.0 (Helsinki-NLP) · CC-BY-4.0 (ONNX conversion) | onnx-community/opus-mt-ru-en |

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

## Licences des modèles — vérification (31 décembre 2026)

Licences vérifiées à partir des métadonnées Hugging Face et des fichiers `LICENSE` des
dépôts amont :

- **OPUS-MT (Helsinki-NLP)** : les poids et modèles originaux sont publiés sous
  **Apache-2.0** (cartes `Helsinki-NLP/opus-mt-*` vérifiées : `fr-en`, `en-fr`, `ja-en`,
  `en-de`, `en-es`, `en-zh`, `en-ru`, etc.).
- **Conversions ONNX `onnx-community/opus-mt-*`** (`tr-fr-en`, `tr-en-fr`, `tr-ja-en`,
  `tr-en-de`, `tr-zh-en`, `tr-ru-en`) : le dépôt de conversion déclare **CC-BY-4.0**.
  Ces packs cumulent donc l'attribution Apache-2.0 de Helsinki-NLP et CC-BY-4.0 de la
  conversion ONNX.
- **Conversions ONNX `Xenova/opus-mt-*`** (`tr-en-es`, `tr-es-en`, `tr-de-en`, `tr-en-zh`,
  `tr-en-ru`) : le dépôt de conversion ne porte aucune balise de licence ; les poids
  dérivent des modèles Helsinki-NLP **Apache-2.0**. Chaque fichier est épinglé sur un
  commit immuable et vérifié par SHA-256.
- **M2M100 418M** (`tr-en-ja`) : Meta AI a publié les poids sous **CC-BY-NC-4.0**
  (usage non commercial). La carte Hugging Face `facebook/m2m100_418M` déclare
  désormais `mit` et la conversion `Xenova/m2m100_418M` n'a pas de licence explicite.
  Par prudence, l'application conserve l'avertissement « usage non commercial » ;
  remplacez ce pack par une licence commerciale vérifiée avant tout usage professionnel.
- **TinyASR** (reconnaissance vocale, VAD, LID, ponctuation) : **Apache-2.0** (voir
  `vendor/tinyasr/LICENSE`), commit `c2e03f26442ab2e4b9e14c3919a85eede2f86d84`, avec des
  correctifs locaux Kotoba Live documentés dans `docs/ARCHITECTURE.md` (unités caractère
  pour le japonais, règles de fin de phrase japonaises, seuils de confirmation).
- **Silero VAD** : MIT. **tinylid / tinypar** : Apache-2.0.
- **ONNX Runtime** : MIT.

### Modèle direct japonais → français évalué

`Helsinki-NLP/opus-mt-ja-fr` (Apache-2.0) a été converti en ONNX et comparé au pivot
anglais sur les sous-titres réels de la vidéo de test : traduction directe chrF 0,31 /
BLEU 7,7 (int8) et chrF 0,33 / BLEU 8,2 (fp32) contre chrF 0,40 / BLEU 16,4 pour
`ja → en → fr`. La qualité du modèle direct étant nettement inférieure sur des phrases
ASR bruitées, il n'est pas embarqué ; le pivot `tr-ja-en` + `tr-en-fr` reste utilisé.

## Attribution

- **TinyASR** and its model packs — © dkaraush, Apache-2.0.
- **Qwen3-ASR** and its GGUF conversions — © Alibaba Qwen / ggml-org, Apache-2.0.
- **Hy-MT3** — © Tencent Hunyuan, Apache-2.0.
- **llama.cpp** — © ggml-org, MIT.
- **Silero VAD** — © Silero Team, MIT.
- **OPUS-MT** models — © Helsinki-NLP, Apache-2.0; ONNX conversions by `onnx-community`
  (CC-BY-4.0) and `Xenova`.
- **M2M100** — © Meta AI; historically CC-BY-NC-4.0 (see the verification notes above).
- **ONNX Runtime** — © Microsoft, MIT.
- **FFmpeg** — GPL/LGPL (sidecar binaries, unmodified).
- **Lucide** icons — ISC.
- **Inter** typeface — SIL Open Font License 1.1.

## Optional Studio engines (0.4)

TinyASR, OPUS-MT and the existing model manager work without extra software. The
optional engines below use files you install locally. Their executables and weights
are outside the managed pack catalogue. Use trusted binaries and check the publisher's
hashes and licence before opening a file. No model is included in the installers.

### Direct translation

1. Install [llama.cpp](https://github.com/ggml-org/llama.cpp/releases/tag/b13880)
   (MIT, tested with b13880) with its libraries. Put llama-server on PATH or set
   KOTOBA_LLAMA_SERVER to its full executable path before launching Kotoba.
2. Download a chat GGUF, for example [Qwen3 4B](https://huggingface.co/Qwen/Qwen3-4B-GGUF)
   or [Qwen3 8B](https://huggingface.co/Qwen/Qwen3-8B-GGUF), both Apache-2.0. The
   Q4_K_M files occupy about 2.4 and 4.7 GiB. Allow additional memory for inference.
   For the native Hy-MT3 adapter, download an official
   [Hy-MT3 7B GGUF](https://huggingface.co/tencent/Hy-MT3-7B-GGUF) or
   [Hy-MT3 1.8B GGUF](https://huggingface.co/tencent/Hy-MT3-1.8B-GGUF) (Apache-2.0;
   Q4_K_M files are about 5.2 GB and 1.35 GB). Hy-MT3-7B was the best Apache-2.0
   balance in the measured FR/EN tests; 1.8B is much faster but can swap character
   names under a glossary.
3. Choose a translation language, **Studio** and the GGUF file on Import.
   Settings → Translation selects CPU, GPU or automatic fitting. GPU offload depends
   on the llama.cpp build. On a small GPU start with 4B and Auto. The path is
   remembered on this machine. Choose the file again to switch models.
4. Use the vocabulary field for exact, case-sensitive mappings such as
   `板取裕二=Yuji Itadori, 少な=Sukuna` only when these spellings reliably identify
   the characters in this file. Matching is literal, including inside longer words.
   The source and times stay unchanged. A missing required spelling fails the batch.

A temporary authenticated llama-server binds only to 127.0.0.1. Requests disable
environment proxies and redirects. A first pass gathers proposed names from the
whole file. Each group of six cues has up to three preceding and following cues
and prior translations. JSON keys, count and non-empty text are validated before
applying results. A final review pass re-translates only cues whose draft contains a
neighbouring cue's translation, ignoring short stock phrases and repeated source
lines; a replacement is kept only if it still contains the required terms and does
not copy another neighbour. Semantic omissions, inventions and inconsistent names
are still possible. Review the output. Studio does not identify speakers by voice.

For **Hy-MT3** GGUFs, detected from GGUF metadata (`general.basename` / `general.name`)
or the filename, Studio uses the model's native single-cue prompt instead of the JSON
schema pipeline. A glossary mapping is injected only when its source term appears in
that cue, and a missing required target spelling fails the cue. Previous machine
translations are not sent as context, because they made terminology and register
unstable in the measured tests. Generic chat models such as Qwen3 keep the batched
pipeline with names, nearby cues and the review pass.

### Alternative speech recognition

#### Qwen3-ASR (llama.cpp)

1. Use the same llama.cpp b13880 (or newer) installation as Studio; it must include
   multimodal `--mmproj` support and the server `input_audio` endpoint. Put
   `llama-server` on PATH or set KOTOBA_LLAMA_SERVER.
2. Download an official GGUF pair from
   [ggml-org/Qwen3-ASR-1.7B-GGUF](https://huggingface.co/ggml-org/Qwen3-ASR-1.7B-GGUF)
   or [ggml-org/Qwen3-ASR-0.6B-GGUF](https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF)
   (Apache-2.0). The 1.7B pair is `Qwen3-ASR-1.7B-Q8_0.gguf` plus
   `mmproj-Qwen3-ASR-1.7B-Q8_0.gguf` (about 2.2 GB + 0.36 GB); the 0.6B pair is
   `Qwen3-ASR-0.6B-Q8_0.gguf` plus `mmproj-Qwen3-ASR-0.6B-Q8_0.gguf` (about 0.8 GB +
   0.21 GB). Put both files in the same folder.
3. In Import choose **Qwen3-ASR** and select the model `.gguf`; the matching
   `mmproj*.gguf` beside it is found automatically. On the CLI use
   `--qwen /abs/model.gguf` (optional `--mmproj /abs/mmproj.gguf` when the folder
   contains several mmproj files). Settings → Translation (or `--device`) selects
   CPU, GPU or automatic fitting.
4. Each import starts a private authenticated llama-server bound to 127.0.0.1 with
   `--mmproj`, `-c 8192`, `-fa on` and one slot. Audio is sent in windows of at most
   30 s, cut near the quietest interval of the last ten seconds, as base64 16-bit WAV.
   Cue times are distributed across each window; word-level timestamps and the
   separate Qwen3-ForcedAligner are not included. Output text is split into readable
   cues, and silence or an empty result reports `no_speech`. Automatic language uses
   an explicit reply language tag when present, tinylid when the engine packs are
   installed, otherwise a script heuristic. Qwen3-ASR needs a GPU build of llama.cpp
   (CUDA/Vulkan) for useful speed; CPU also works but is slower. On a Japanese
   reference clip the 1.7B model matched Whisper large-v3 CER about 20× faster on
   GPU; proper names still need a glossary in Studio. Keyword/context entries from
   Import are not sent to Qwen3-ASR in this version.

#### faster-whisper (Python)

Use a dedicated Python environment with faster-whisper installed (tested with
Python 3.12 and faster-whisper 1.2.1). Set KOTOBA_WHISPER_PYTHON to the absolute
path of its python or python.exe. Download the complete
[Systran faster-whisper-large-v3 folder](https://huggingface.co/Systran/faster-whisper-large-v3)
(MIT on the conversion card, [original weights](https://huggingface.co/openai/whisper-large-v3)
listed as Apache-2.0). Choose the folder containing model.bin in Import. The helper
runs offline in isolated Python mode. CPU uses INT8. GPU requires a compatible
CTranslate2 CUDA runtime, independently of ONNX DirectML. Choose CPU if unavailable.
The worker keeps one model and cuts near a low-energy interval every 50–60 s.
Speech crossing a cut can be lost. Automatic language selection locks after the
first nonempty window. Select TinyASR to return to the default engine.

Example after installation, with absolute local paths

```sh
export KOTOBA_LLAMA_SERVER=/opt/llama/llama-server
export KOTOBA_WHISPER_PYTHON=/opt/whisper/bin/python
kotoba transcribe film.mkv --language ja --to fr --device cpu \
  --whisper /models/faster-whisper-large-v3 --studio /models/Qwen3-4B-Q4_K_M.gguf \
  --format json --out film.json

kotoba transcribe film.mkv --language ja --to fr --device gpu \
  --qwen /models/qwen3-asr/Qwen3-ASR-1.7B-Q8_0.gguf \
  --studio /models/Hy-MT3-7B-Q4_K_M.gguf --format json --out film-hy.json
```

Omit either engine flag to use the standard engine for that step.

To compare engines on the same cues without running speech recognition again:

```sh
kotoba retranslate film.json --to fr > opus.json
kotoba retranslate film.json --to fr --studio /models/Qwen3-4B-Q4_K_M.gguf \
  --context "板取裕二=Yuji Itadori" > studio.json
```

`retranslate` keeps the source text, cue IDs, timing and word metadata, clears the
previous translations, and writes bilingual JSON to stdout without writing history.
`--context` entries are Studio name/term mappings and require `--studio`.


### GGUF files tested for 0.4.0

The downloaded bytes matched the SHA-256 digests in Hugging Face LFS metadata.
These identify the test files. The file picker checks the GGUF header and
extension only. It cannot certify arbitrary models.

| Repository revision | Quantization | SHA-256 |
| --- | --- | --- |
| [Qwen3 4B](https://huggingface.co/Qwen/Qwen3-4B-GGUF/tree/bc640142c66e1fdd12af0bd68f40445458f3869b) | Q4_K_M | `7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5` |
| [Qwen3 8B](https://huggingface.co/Qwen/Qwen3-8B-GGUF/tree/7c41481f57cb95916b40956ab2f0b139b296d974) | Q4_K_M | `d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785` |

Additional GGUF files tested for the Qwen3-ASR and Hy-MT3 adapters (SHA-256 of the
downloaded files, Hugging Face main on 2027-01-01):

| File | Source repository | Quantization | SHA-256 |
| --- | --- | --- | --- |
| `Qwen3-ASR-1.7B-Q8_0.gguf` | [ggml-org/Qwen3-ASR-1.7B-GGUF](https://huggingface.co/ggml-org/Qwen3-ASR-1.7B-GGUF) | Q8_0 | `cd5f5ce9d7c9c03ff47d54d7f2726e63a39e61e3001640c5d08b6e4d3aed1e6d` |
| `mmproj-Qwen3-ASR-1.7B-Q8_0.gguf` | [ggml-org/Qwen3-ASR-1.7B-GGUF](https://huggingface.co/ggml-org/Qwen3-ASR-1.7B-GGUF) | Q8_0 | `24eaf9a96fa94fe36ed0c1de68d44cccdb3f2229ee614e5b1b5bab951bc37883` |
| `Qwen3-ASR-0.6B-Q8_0.gguf` | [ggml-org/Qwen3-ASR-0.6B-GGUF](https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF) | Q8_0 | `05c9e10cecb37f6fc0cac0e786195dba82f12c15021f0b8a09473dbf3b6f090d` |
| `mmproj-Qwen3-ASR-0.6B-Q8_0.gguf` | [ggml-org/Qwen3-ASR-0.6B-GGUF](https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF) | Q8_0 | `3b5e371a03e7d14bc1b5a66f38ff3c5eec3a99b3f96deb72b3814da9adafb16d` |
| `Hy-MT3-7B-Q4_K_M.gguf` | [tencent/Hy-MT3-7B-GGUF](https://huggingface.co/tencent/Hy-MT3-7B-GGUF) | Q4_K_M | `e08a5098918c6615e1a84fbe714637237bfdc832e17761bdde4bb65878eb17c9` |
| `Hy-MT3-1.8B-Q4_K_M.gguf` | [tencent/Hy-MT3-1.8B-GGUF](https://huggingface.co/tencent/Hy-MT3-1.8B-GGUF) | Q4_K_M | `bae6e591103654ff43ef0de7d1492f6e6df1f955505f6bb2cc52e86fc399a942` |
