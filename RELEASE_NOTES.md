Kotoba Live 0.4.1 — what's new

- The overlay keeps full lines visible when TinyASR finalizes a sentence in several pieces. In replayed GPU captures, shorter-prefix and suffix revisions fell from 15 to 5 on video A and stayed at zero on video B, so subtitles flicker and shorten less often.
- New CLI command `kotoba retranslate transcript.json --to <lang>` translates existing cues again without repeating audio recognition or changing history. It prints the updated transcript as JSON, so engines can be compared on identical cues; `--studio`, `--context` and `--device` work only with a Studio model and invalid options are rejected.
- Studio now reviews its translations for copied neighbouring cues. Suspicious lines are translated again, and a replacement is kept only if required names and glossary terms are still present and the text no longer copies another neighbour.
