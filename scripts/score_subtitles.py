#!/usr/bin/env python3
"""Score a Kotoba transcript or live trace. Requires numpy only for audio alignment."""
import argparse
import csv
import json
import re
import unicodedata
import wave
from collections import Counter
from pathlib import Path


def norm(s):
    return "".join(c for c in unicodedata.normalize("NFKC", s or "") if c.isalnum())


def reference(path):
    raw = path.read_text(encoding="utf-8-sig")
    rolling = bool(re.search(r"<\d+:\d+:", raw))
    result = []
    for block in re.split(r"\r?\n\s*\n", raw):
        lines = block.splitlines()
        for i, line in enumerate(lines):
            if "-->" in line:
                text = lines[i+1:]
                cue = re.sub(r"<[^>]*>", "", " ".join(text[-1:] if rolling else text)).strip()
                if cue and (not rolling or not result or result[-1] != cue):
                    result.append(cue)
                break
    return norm(" ".join(result))


def cer(hyp, ref):
    prev = list(range(len(ref) + 1))
    for i, char in enumerate(hyp, 1):
        row = [i]
        for j, target in enumerate(ref, 1):
            row.append(min(row[-1] + 1, prev[j] + 1, prev[j-1] + (char != target)))
        prev = row
    return round(100 * prev[-1] / len(ref), 2)


def chrf(hyp, ref):
    precision, recall = [], []
    for n in range(1, 7):
        def grams(s):
            return Counter(s[i:i+n] for i in range(len(s) - n + 1))
        a, b = grams(hyp), grams(ref)
        matches = sum((a & b).values())
        if a:
            precision.append(matches / sum(a.values()))
        if b:
            recall.append(matches / sum(b.values()))
    p = sum(precision) / max(1, len(precision))
    r = sum(recall) / max(1, len(recall))
    return round(500 * p * r / (4 * p + r), 2) if p + r else 0


def stats(values):
    if not values:
        return None
    values = sorted(values)

    def percentile(q):
        pos = q * (len(values)-1)
        i = int(pos)
        return round(values[i] + (pos-i)*(values[min(i+1, len(values)-1)]-values[i]), 1)
    return [len(values), percentile(.5), percentile(.95)]


def alignment(recording, source):
    import numpy as np

    def read(path):
        with wave.open(str(path)) as f:
            if (f.getframerate(), f.getnchannels(), f.getsampwidth()) != (16000, 1, 2):
                raise ValueError("use mono 16 kHz signed 16-bit WAV files")
            return np.frombuffer(f.readframes(f.getnframes()), dtype="<i2").astype(float)

    rec, src = read(recording), read(source)
    length = min(len(src), 160000)
    n = 1 << (len(rec) + length).bit_length()
    fft = np.fft.rfft(rec, n)
    scores = []
    for a in range(0, min(len(src)-length+1, 16*48000), 15*16000):
        clip = src[a:a+length]
        corr = np.fft.irfft(fft * np.conj(np.fft.rfft(clip, n)), n)
        idx = int(np.argmax(corr[:len(rec)-length+1]))
        score = corr[idx] / (np.linalg.norm(clip)*np.linalg.norm(rec[idx:idx+length])+1e-12)
        scores.append((float(score), (idx-a)/16))
    score, offset = max(scores)
    if score < .8:
        raise ValueError(f"unreliable alignment ({score:.3f})")
    return offset


def live(run, source):
    trace = run / "trace"
    events = [json.loads(line) for line in (trace/"live.jsonl").read_text().splitlines() if line]
    session = next(e["sessionId"] for e in events if e["type"] == "live_start")
    offset = alignment(run/"data"/"recordings"/(session+".wav"), source)
    zero = int((trace/"play_start.txt").read_text()) - offset
    first, extensions, revisions, replays = [], [], [], []
    recent = []
    final, translated, final_tr = [], [], []
    last = last_full = last_tr = ""
    meta = {}
    seen, seen_tr = set(), set()
    segments = []
    replaced = False
    for e in events:
        kind = e["type"]
        if kind == "partial_meta":
            meta[e["text"]] = e
        if kind == "replace":
            replaced = True
        if kind != "snapshot":
            continue
        if e["segments"]:
            segments = e["segments"]
        if replaced:
            continue
        for seg in e["segments"]:
            lag = e["t"] - zero - seg["endMs"]
            if seg["id"] not in seen:
                seen.add(seg["id"])
                final.append(lag)
            if seg["translation"] and seg["id"] not in seen_tr:
                seen_tr.add(seg["id"])
                final_tr.append(lag)
        text, tr = e["partialText"], e["partialTranslation"]
        if not text:
            last = last_full = last_tr = ""
            continue
        if text not in meta:
            continue
        event = meta[text]
        lag = e["t"] - zero - event["lastEndMs"]
        full = norm(event["fullText"])
        if text != last:
            recent = [(t, s) for t, s in recent if e["t"] - t < 12000]
            if not last_full and full and any(full in s for _, s in recent):
                replays.append(lag)
            elif not last_full:
                first.append(lag)
            elif not full.startswith(last_full):
                revisions.append(lag)
            else:
                extensions.append(lag)
            recent.append((e["t"], full))
            last, last_full = text, full
        if tr and tr != last_tr:
            translated.append(lag)
        last_tr = tr

    def peak(filename, key):
        path = trace/filename
        if path.exists():
            rows = csv.DictReader(line for line in path.read_text().splitlines() if not line.startswith("#"))
            return max((float(row[key]) for row in rows), default=None)

    metrics = dict(offsetMs=offset, first=stats(first), replays=stats(replays), extensions=stats(extensions),
                   firstOrExtended=stats(first + extensions), revised=stats(revisions),
                   commit=stats(final), translated=stats(translated), translationCommit=stats(final_tr),
                   rssKiB=peak("samples.csv", "rss_kb"), gpuMiB=peak("gpu.csv", "mem_used_mb"))
    return segments, metrics


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("result", type=Path, help="transcript JSON or live capture directory")
    parser.add_argument("--source", type=Path, help="original 16k mono WAV for live alignment")
    parser.add_argument("--ja", type=Path, help="Japanese reference VTT")
    parser.add_argument("--target", type=Path, help="translated reference VTT")
    args = parser.parse_args()
    if args.result.is_dir():
        if not args.source:
            parser.error("--source is required for live captures")
        segments, metrics = live(args.result, args.source)
    else:
        doc = json.loads(args.result.read_text())
        segments, metrics = doc["segments"], doc["stats"]
    metrics["cues"] = len(segments)
    if args.ja:
        metrics["cerPct"] = cer(norm("".join(s["text"] for s in segments)), reference(args.ja))
    if args.target:
        metrics["chrF"] = chrf(norm("".join(s.get("translation") or "" for s in segments)), reference(args.target))
    print(json.dumps(metrics, ensure_ascii=False))


if __name__ == "__main__":
    main()
