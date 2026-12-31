#!/usr/bin/env python3
"""Generate crates/kotoba-core/models_manifest.json.

Sources:
  * TinyASR models (Apache-2.0) pinned to a git commit on GitHub (hashed locally from a clone).
  * OPUS-MT / M2M100 ONNX quantized models pinned to a Hugging Face commit
    (LFS SHA-256 digests come from the Hugging Face API; small JSON files are hashed here).

Usage:
    python3 scripts/generate_manifest.py [--tinyasr-models DIR] [--out PATH]

If --tinyasr-models is omitted, the TinyASR repository is cloned shallowly into a
temporary directory (only used to compute digests; models are NOT redistributed).
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

TINYASR_COMMIT = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84"
TINYASR_RAW = "https://raw.githubusercontent.com/dkaraush/tinyasr/{commit}/models/{file}"

ENGLISH_NAMES = {
    "af": "Afrikaans", "am": "Amharic", "ar": "Arabic", "as": "Assamese", "az": "Azerbaijani",
    "ba": "Bashkir", "be": "Belarusian", "bg": "Bulgarian", "bn": "Bengali", "bs": "Bosnian",
    "cs": "Czech", "da": "Danish", "de": "German", "el": "Greek", "en": "English", "es": "Spanish",
    "et": "Estonian", "fa": "Persian", "fi": "Finnish", "fr": "French", "gu": "Gujarati",
    "he": "Hebrew", "hi": "Hindi", "hr": "Croatian", "hu": "Hungarian", "hy": "Armenian",
    "id": "Indonesian", "is": "Icelandic", "it": "Italian", "ja": "Japanese", "ka": "Georgian",
    "kk": "Kazakh", "km": "Khmer", "kn": "Kannada", "ko": "Korean", "ku": "Kurdish", "ky": "Kyrgyz",
    "lo": "Lao", "lt": "Lithuanian", "lv": "Latvian", "mk": "Macedonian", "ml": "Malayalam",
    "mn": "Mongolian", "mr": "Marathi", "ms": "Malay", "my": "Burmese", "nl": "Dutch",
    "no": "Norwegian", "or": "Odia", "pa": "Punjabi", "pl": "Polish", "pt": "Portuguese",
    "ro": "Romanian", "ru": "Russian", "si": "Sinhala", "sk": "Slovak", "sl": "Slovenian",
    "sq": "Albanian", "sr": "Serbian", "sv": "Swedish", "ta": "Tamil", "te": "Telugu", "tg": "Tajik",
    "th": "Thai", "tk": "Turkmen", "tr": "Turkish", "tt": "Tatar", "uk": "Ukrainian", "ur": "Urdu",
    "uz": "Uzbek", "vi": "Vietnamese", "yue": "Cantonese", "zh": "Chinese",
}

# Exact ASR language codes per TinyASR model file (verified by loading every model with TinyASR 10).
ASR_LANGUAGES = {
    "am.tzf.gz": ["am"],
    "ar.tzf.gz": ["ar", "ar-EG", "ar-Levantine", "ar-Gulf", "ar-IQ", "ar-MA", "ar-DZ", "ar-TN", "ar-LY", "ar-SD", "ar-YE", "ar-MR"],
    "be.tzf.gz": ["be"],
    "bg-sr-hr-bs-sl-mk.tzf.gz": ["bg", "sr", "sr_latn", "hr", "bs", "sl", "mk"],
    "bn.tzf.gz": ["bn"],
    "el.tzf.gz": ["el"],
    "en-es-it-pt.tzf.gz": ["en", "es", "it", "pt"],
    "en-fa.tzf.gz": ["en", "fa"],
    "en-km.tzf.gz": ["en", "km"],
    "en-ru-uk.tzf.gz": ["en", "ru", "uk"],
    "fa.tzf.gz": ["fa"],
    "fr-de.tzf.gz": ["fr", "de"],
    "gu-bn-pa-si-or-as.tzf.gz": ["gu", "bn", "pa", "si", "or", "as"],
    "he.tzf.gz": ["he"],
    "hi-mr-ur.tzf.gz": ["hi", "hi-Deva", "mr", "mr-Deva", "ur"],
    "hu-fi-et.tzf.gz": ["hu", "fi", "et"],
    "id-ms.tzf.gz": ["id", "ms"],
    "ja.tzf.gz": ["ja", "ja-Hira", "ja-Kana"],
    "ka-hy.tzf.gz": ["ka", "hy"],
    "kk-ky.tzf.gz": ["kk", "ky"],
    "ko.tzf.gz": ["ko"],
    "ku.tzf.gz": ["ku-Kurmanji", "ku-Sorani"],
    "lt-lv.tzf.gz": ["lt", "lv"],
    "mn.tzf.gz": ["mn"],
    "my.tzf.gz": ["my"],
    "nl-sv-no-da-is-af.tzf.gz": ["nl", "sv", "no-Bokmål", "no-Nynorsk", "da", "is", "af"],
    "pl-cs-sk.tzf.gz": ["pl", "cs", "sk"],
    "ro-sq.tzf.gz": ["ro", "sq"],
    "ta-te-kn-ml.tzf.gz": ["ta", "te", "kn", "ml"],
    "tg.tzf.gz": ["tg"],
    "th-lo.tzf.gz": ["th", "lo"],
    "tk.tzf.gz": ["tk"],
    "tr-az.tzf.gz": ["tr", "az"],
    "tt-ba.tzf.gz": ["tt", "ba"],
    "uz.tzf.gz": ["en", "uz-Latn", "uz-Latin-Russian", "uz-Cyrl"],
    "vi.tzf.gz": ["vi"],
    "yue.tzf.gz": ["yue"],
    "zh.tzf.gz": ["zh-Hans", "zh-Hant"],
}

RECOMMENDED_BASES = {"fr", "en", "ja", "zh", "es", "de", "ru", "ko", "pt", "it", "ar", "hi"}

# Translation packs (source, target, Hugging Face repo, engine).
TRANSLATION_PACKS = [
    ("fr", "en", "onnx-community/opus-mt-fr-en", "marian"),
    ("en", "fr", "onnx-community/opus-mt-en-fr", "marian"),
    ("ja", "en", "onnx-community/opus-mt-ja-en", "marian"),
    ("en", "ja", "Xenova/m2m100_418M", "m2m100"),
    ("en", "es", "Xenova/opus-mt-en-es", "marian"),
    ("es", "en", "Xenova/opus-mt-es-en", "marian"),
    ("en", "de", "onnx-community/opus-mt-en-de", "marian"),
    ("de", "en", "Xenova/opus-mt-de-en", "marian"),
    ("en", "zh", "Xenova/opus-mt-en-zh", "marian"),
    ("zh", "en", "onnx-community/opus-mt-zh-en", "marian"),
    ("en", "ru", "Xenova/opus-mt-en-ru", "marian"),
    ("ru", "en", "onnx-community/opus-mt-ru-en", "marian"),
]

UA = {"User-Agent": "Kotoba-Live-manifest-generator/0.1"}


def http_json(url: str):
    req = urllib.request.Request(url, headers=UA)
    with urllib.request.urlopen(req, timeout=40) as r:
        return json.load(r)


def http_bytes(url: str) -> bytes:
    req = urllib.request.Request(url, headers=UA)
    with urllib.request.urlopen(req, timeout=180) as r:
        return r.read()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def base_lang(code: str) -> str:
    return code.split("-")[0].split("_")[0].lower()


def engine_packs():
    specs = [
        ("engine-vad", "Silero VAD", "Voice activity detection (Silero VAD v5/v6 ONNX) used by TinyASR and tinylid.", "silero_vad.onnx.gz", "silero_vad.onnx", "vad", "MIT", "https://github.com/snakers4/silero-vad", 30),
        ("engine-lid", "tinylid — spoken language identification", "Identifies the spoken language among 78 languages before recognition (4-bit Whisper encoder).", "tinylid.bin.gz", "tinylid.bin", "lid", "Apache-2.0", "https://github.com/dkaraush/tinyasr", 60),
        ("engine-para", "tinypar — paragraph & line breaks", "Formats long transcripts with paragraph and line breaks (optional, 700 KB).", "tinypar.tpar.gz", "tinypar.tpar", "para", "Apache-2.0", "https://github.com/dkaraush/tinyasr", 20),
    ]
    out = []
    for pid, name, desc, remote, local, tag, lic, home, ram in specs:
        out.append({
            "id": pid, "category": "engine", "name": name, "description": desc,
            "languages": [], "files": [{
                "url": TINYASR_RAW.format(commit=TINYASR_COMMIT, file=remote),
                "path": local, "gzip": True, "sha256": "", "sizeBytes": 0,
            }],
            "runtimeFiles": [local], "recommended": True, "license": lic, "homepage": home,
            "approxRamMb": ram, "tags": [tag],
        })
    return out


def fill_tinyasr_hashes(packs, models_dir: Path):
    for pack in packs:
        for f in pack["files"]:
            remote = f["url"].rsplit("/", 1)[-1]
            path = models_dir / remote
            if not path.exists():
                raise SystemExit(f"missing {path}; clone dkaraush/tinyasr or pass --tinyasr-models")
            f["sha256"] = sha256_file(path)
            f["sizeBytes"] = path.stat().st_size


def asr_packs(models_dir: Path):
    out = []
    for remote in sorted(ASR_LANGUAGES):
        langs = ASR_LANGUAGES[remote]
        stem = remote[:-len(".tzf.gz")]
        bases = []
        for c in langs:
            b = base_lang(c)
            if b not in bases:
                bases.append(b)
        names = [ENGLISH_NAMES.get(b, b) for b in bases]
        display = " · ".join(names)
        pid = "asr-" + stem
        out.append({
            "id": pid,
            "category": "asr",
            "name": display,
            "description": f"TinyASR INT4 Zipformer speech recognition for {', '.join(names)} (~{display}).",
            "languages": langs,
            "files": [{
                "url": TINYASR_RAW.format(commit=TINYASR_COMMIT, file=remote),
                "path": f"{stem}.tzf", "gzip": True, "sha256": "", "sizeBytes": 0,
            }],
            "runtimeFiles": [f"{stem}.tzf"],
            "recommended": any(b in RECOMMENDED_BASES for b in bases),
            "license": "Apache-2.0",
            "homepage": "https://github.com/dkaraush/tinyasr",
            "approxRamMb": 130,
            "tags": ["speech", "asr"],
        })
    return out


def translation_packs(cache_dir: Path):
    out = []
    runtime = ["tokenizer.json", "config.json", "onnx/encoder_model_quantized.onnx", "onnx/decoder_model_merged_quantized.onnx"]
    for src, tgt, repo, engine in TRANSLATION_PACKS:
        info = http_json(f"https://huggingface.co/api/models/{repo}")
        sha = info["sha"]
        tree = http_json(f"https://huggingface.co/api/models/{repo}/tree/main?recursive=true")
        by_path = {x["path"]: x for x in tree if x["type"] == "file"}
        files = []
        for path in runtime:
            meta = by_path.get(path)
            if meta is None:
                raise SystemExit(f"{repo} is missing {path}")
            if "lfs" in meta:
                digest = meta["lfs"]["oid"]
                size = meta["lfs"]["size"]
            else:
                cache_name = f"{repo.replace('/', '__')}__{sha[:10]}__{path.replace('/', '__')}"
                cached = cache_dir / cache_name
                if not cached.exists():
                    cached.write_bytes(http_bytes(f"https://huggingface.co/{repo}/resolve/{sha}/{path}"))
                digest = sha256_file(cached)
                size = cached.stat().st_size
            files.append({
                "url": f"https://huggingface.co/{repo}/resolve/{sha}/{path}",
                "path": path,
                "gzip": False,
                "sha256": digest,
                "sizeBytes": size,
            })
        src_name = ENGLISH_NAMES.get(src, src)
        tgt_name = ENGLISH_NAMES.get(tgt, tgt)
        if engine == "m2m100":
            desc = (f"M2M100 418M quantized ONNX (100 languages) used for {src_name} → {tgt_name}. "
                    "Larger download; runs fully offline with ONNX Runtime.")
            lic = ("CC-BY-NC-4.0 (M2M100, Meta AI; historical) — optional pack, "
                   "non-commercial use; see docs/MODELS.md")
            ram = 1300
        else:
            desc = f"OPUS-MT quantized ONNX neural translation model for {src_name} → {tgt_name}."
            # The Helsinki-NLP OPUS-MT weights are Apache-2.0; the onnx-community
            # conversions declare CC-BY-4.0, the Xenova conversions carry no licence tag.
            if repo.startswith("onnx-community/"):
                lic = "Apache-2.0 (Helsinki-NLP) · CC-BY-4.0 (ONNX conversion)"
            else:
                lic = "Apache-2.0 (Helsinki-NLP)"
            ram = 420
        out.append({
            "id": f"tr-{src}-{tgt}",
            "category": "translation",
            "name": f"{src_name} → {tgt_name}",
            "description": desc,
            "languages": [],
            "sourceLanguage": src,
            "targetLanguage": tgt,
            "engine": engine,
            "note": "m2m100 tokenizer is patched at load time" if engine == "m2m100" else None,
            "files": files,
            "runtimeFiles": runtime,
            "recommended": (src in ("fr", "en", "ja") and tgt in ("fr", "en", "ja")),
            "license": lic,
            "homepage": f"https://huggingface.co/{repo}",
            "approxRamMb": ram,
            "tags": ["translation", "mt", engine],
        })
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tinyasr-models", type=Path, default=None)
    ap.add_argument("--out", type=Path, default=Path("crates/kotoba-core/models_manifest.json"))
    args = ap.parse_args()

    tmp = None
    models_dir = args.tinyasr_models
    if models_dir is None:
        local = Path("/tmp/kotoba-recon/tinyasr/models")
        if local.exists():
            models_dir = local
        else:
            tmp = tempfile.mkdtemp(prefix="tinyasr-models-")
            subprocess.run(["git", "clone", "--depth", "1", "https://github.com/dkaraush/tinyasr.git", tmp], check=True, stdout=subprocess.DEVNULL)
            models_dir = Path(tmp) / "models"

    cache_dir = Path("/tmp/kotoba-manifest-cache")
    cache_dir.mkdir(parents=True, exist_ok=True)

    engines = engine_packs()
    fill_tinyasr_hashes(engines, models_dir)
    asr = asr_packs(models_dir)
    fill_tinyasr_hashes(asr, models_dir)
    translations = translation_packs(cache_dir)
    # Drop null notes to keep the manifest tidy.
    for p in translations:
        if p.get("note") is None:
            p.pop("note", None)
    packs = engines + asr + translations
    for p in packs:
        for k in list(p.keys()):
            if p[k] is None:
                p.pop(k)
    manifest = {
        "version": 1,
        "generatedAt": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "packs": packs,
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
    if tmp:
        shutil.rmtree(tmp, ignore_errors=True)
    total = sum(sum(f["sizeBytes"] for f in p["files"]) for p in packs)
    print(f"wrote {args.out} with {len(packs)} packs ({total / 1e9:.2f} GB total download)")


if __name__ == "__main__":
    main()
