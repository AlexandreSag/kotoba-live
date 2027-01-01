"""Private length-prefixed PCM protocol. Invoked in isolated Python mode."""
import json
import struct
import sys
import time

import numpy as np
from faster_whisper import WhisperModel

path, language, device, beam, threads, terms = sys.argv[1:]
start = time.monotonic()
model = WhisperModel(path, device=device, compute_type="int8" if device == "cpu" else "default",
                     cpu_threads=int(threads), local_files_only=True)
loaded = round((time.monotonic() - start) * 1000)
while header := sys.stdin.buffer.read(4):
    size, = struct.unpack("<I", header)
    audio = np.frombuffer(sys.stdin.buffer.read(size), dtype="<f4")
    pieces, info = model.transcribe(
        audio, language=None if language == "auto" else language, beam_size=int(beam),
        temperature=0.0, condition_on_previous_text=False, no_repeat_ngram_size=5,
        word_timestamps=True, hotwords=terms or None,
    )
    rows = []
    for piece in pieces:
        if piece.no_speech_prob > 0.6 and piece.avg_logprob < -1:
            continue
        words = [[w.start, w.end, w.word] for w in piece.words or []]
        if words:
            rows.append(words)
    if language == "auto" and rows:
        language = info.language
    print(json.dumps([loaded, info.language, info.language_probability, rows]), flush=True)
