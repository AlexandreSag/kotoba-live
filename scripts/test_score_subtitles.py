"""Run with python3 -m unittest discover -s scripts."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import score_subtitles as score


class Metrics(unittest.TestCase):
    def test_reference_and_distances(self):
        with tempfile.TemporaryDirectory() as d:
            vtt = Path(d) / "rolling.vtt"
            vtt.write_text("WEBVTT\n\n00:00:00.000 --> 00:00:01.000\nあ<00:00:00.500>い\n\n"
                           "00:00:01.000 --> 00:00:02.000\nあい\nう\n", encoding="utf-8")
            self.assertEqual(score.reference(vtt), "あいう")
        self.assertEqual(score.cer("ab", "abcd"), 50)
        self.assertEqual(score.chrf("abcdef", "abcdef"), 100)
        self.assertEqual(score.chrf("x", "abcdef"), 0)

    @patch("score_subtitles.alignment", return_value=100)
    def test_repeated_snapshots_and_final_reformat_do_not_count_twice(self, _align):
        events = [dict(type="live_start", sessionId="a")]
        for text, t in [("a", 1600), ("ab", 1700), ("ac", 1800), ("ac", 1900)]:
            events += [dict(type="partial_meta", text=text, fullText=text, lastEndMs=200),
                       dict(type="snapshot", t=t, partialText=text, partialTranslation=None, segments=[])]
        seg = dict(id="1", text="ac", endMs=200, translation="xy")
        events.append(dict(type="snapshot", t=2000, partialText="", partialTranslation=None, segments=[seg]))
        events.append(dict(type="snapshot", t=2100, partialText="ac", partialTranslation=None, segments=[seg]))
        events.append(dict(type="replace"))
        events.append(dict(type="snapshot", t=2500, segments=[dict(seg, id="2")]))
        with tempfile.TemporaryDirectory() as d:
            trace = Path(d) / "trace"
            trace.mkdir()
            (trace / "live.jsonl").write_text("\n".join(map(json.dumps, events)))
            (trace / "play_start.txt").write_text("1000")
            segments, metrics = score.live(Path(d), None)
        self.assertEqual(segments[0]["id"], "2")
        for key, lag in [("first", 500), ("extensions", 600), ("revised", 700), ("commit", 900), ("replays", 1000)]:
            self.assertEqual(metrics[key], [1, lag, lag])


if __name__ == "__main__":
    unittest.main()
