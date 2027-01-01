Kotoba Live 0.4.0 — what's new

- File imports now stream audio from FFmpeg. A 31-minute memory test used 36.5% less peak RSS. Subtitle cuts use recognized word times and preserve pauses.
- Live settings accept names and expressions. Optional session memory learns recurring Japanese katakana terms. Audio capture and translation queues have limits, and stopping drains accepted audio.
- Studio adds direct contextual translation from a local GGUF chat model. Choose a file in Import after installing llama-server. The optional faster-whisper engine requires a local CTranslate2 model and KOTOBA_WHISPER_PYTHON. See docs/MODELS.md for setup.
- TinyASR and OPUS-MT remain the defaults. Studio is experimental. Review translations before exporting, especially names, negations and dialogue over loud music. A structurally complete translation can still change meaning.
