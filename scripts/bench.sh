#!/usr/bin/env bash
# Reproducible real-model benchmarks for Kotoba Live.
#
# Prerequisites:
#   * `target/release/kotoba` built (`cargo build --release -p kotoba-cli`), or KOTOBA_BIN set
#   * `KOTOBA_DATA_DIR` pointing to a directory with the required models installed
#   * FFmpeg/ffprobe available (KOTOBA_FFMPEG or PATH)
#
# Usage:
#   scripts/bench.sh audio1.mp3 audio2.wav ...          # ASR + language ID only
#   TO=en scripts/bench.sh audio_fr.mp3 ...             # ASR + translation to English
#   REPEAT=5 scripts/bench.sh ...                       # more repetitions for stable numbers
#
# Output: TSV with columns
#   file  audio_s  decode_ms  asr_ms  load_ms  rtf  segments  words  translate_ms  model
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
KOTOBA="${KOTOBA_BIN:-$ROOT/target/release/kotoba}"
LANG_CODE="${LANGUAGE:-auto}"
REPEAT="${REPEAT:-3}"
TRANSLATE_REPEAT="${TRANSLATE_REPEAT:-1}"

if [[ $# -lt 1 ]]; then
  echo "Usage: [TO=<lang>] [LANGUAGE=<code|auto>] [REPEAT=N] $0 <media-file>..." >&2
  exit 1
fi

if [[ ! -x "$KOTOBA" ]]; then
  echo "Building release CLI…" >&2
  (cd "$ROOT" && cargo build --release -p kotoba-cli)
fi

echo "# Kotoba Live benchmark — $(date -u +%Y-%m-%dT%H:%M:%SZ)"
echo "# CPU: $(grep -m1 'model name' /proc/cpuinfo 2>/dev/null | cut -d: -f2- | sed 's/^ //' || uname -m)"
echo "# Language: $LANG_CODE · repeat: $REPEAT · target: ${TO:-none}"

if [[ -n "${TO:-}" ]]; then
  echo "# ASR-only pass"
  for f in "$@"; do
    "$KOTOBA" bench "$f" --language "$LANG_CODE" --repeat "$REPEAT" | tail -n +2
  done
  echo "# ASR + translation pass (cold cache)"
  for f in "$@"; do
    "$KOTOBA" bench "$f" --language "$LANG_CODE" --to "$TO" --repeat "$TRANSLATE_REPEAT" | tail -n +2
  done
else
  "$KOTOBA" bench "$@" --language "$LANG_CODE" --repeat "$REPEAT"
fi
