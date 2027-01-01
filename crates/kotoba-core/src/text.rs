//! Text processing: word joins, sentence splitting, translation cleanup and segment hygiene.

use crate::types::{Segment, Word};

/// Seconds (float) → integer milliseconds.
pub fn secs_to_ms(secs: f32) -> u64 {
    if !secs.is_finite() || secs <= 0.0 {
        0
    } else {
        (secs as f64 * 1000.0).round() as u64
    }
}

/// Join TinyASR words honoring their `join` flag (no space before joined words).
/// Paragraph and line break markers (words whose text is `\n` / `\n\n`) are preserved.
pub fn join_words(words: &[tinyasr::Word]) -> String {
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        let text = w.text.as_str();
        if text == "\n" || text == "\n\n" || text == "\r\n" {
            // tinypar emits newline pseudo-words with join = true.
            while out.ends_with(' ') {
                out.pop();
            }
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            if text == "\n\n" {
                out.push('\n');
            }
            continue;
        }
        let starts_newline = text.starts_with('\n');
        let trimmed = text.trim_start_matches('\n');
        if trimmed.is_empty() {
            if !out.ends_with('\n') && !out.is_empty() {
                out.push('\n');
            }
            continue;
        }
        if i == 0 || starts_newline {
            while out.ends_with(' ') {
                out.pop();
            }
        } else if !w.join && !out.is_empty() && !out.ends_with('\n') && !out.ends_with(' ') {
            out.push(' ');
        }
        if w.join && out.ends_with(' ') && is_no_space_before(trimmed) {
            out.pop();
        }
        out.push_str(trimmed);
    }
    out.trim().to_string()
}

/// Punctuation that should never be preceded by a space.
fn is_no_space_before(text: &str) -> bool {
    matches!(
        text.chars().next(),
        Some(
            ',' | '.'
                | ';'
                | ':'
                | '!'
                | '?'
                | ')'
                | ']'
                | '}'
                | '、'
                | '。'
                | '，'
                | '．'
                | '！'
                | '？'
                | '：'
                | '；'
                | '」'
                | '』'
                | '）'
        )
    )
}

/// Convert a list of TinyASR words into subtitle segments, splitting on paragraph/line breaks.
pub fn words_to_segments(words: &[tinyasr::Word]) -> Vec<Segment> {
    if words.is_empty() {
        return Vec::new();
    }
    let mut groups: Vec<Vec<&tinyasr::Word>> = vec![Vec::new()];
    for w in words {
        let is_break = w.text == "\n" || w.text == "\n\n" || w.text == "\r\n";
        if is_break {
            if !groups.last().map(|g| g.is_empty()).unwrap_or(true) {
                groups.push(Vec::new());
            }
            continue;
        }
        if w.text.starts_with('\n') && !groups.last().map(|g| g.is_empty()).unwrap_or(true) {
            groups.push(Vec::new());
        }
        if let Some(last) = groups.last_mut() {
            last.push(w);
        }
    }
    groups
        .into_iter()
        .filter_map(|group| {
            if group.is_empty() {
                return None;
            }
            let owned: Vec<tinyasr::Word> = group.iter().map(|w| (*w).clone()).collect();
            let text = clean_punctuation(&join_words(&owned));
            if text.trim().is_empty() {
                return None;
            }
            let start = secs_to_ms(group.iter().map(|w| w.start).fold(f32::INFINITY, f32::min));
            let end = secs_to_ms(group.iter().map(|w| w.end).fold(0.0, f32::max));
            let ws: Vec<Word> = group
                .iter()
                .map(|w| Word {
                    text: w.text.clone(),
                    start_ms: secs_to_ms(w.start),
                    end_ms: secs_to_ms(w.end),
                    join: w.join,
                })
                .collect();
            Some(Segment::with_words(start, end.max(start + 180), text, ws))
        })
        .collect()
}

/// Join an open sentence from TinyASR's `Partial { open, tail }`.
pub fn join_partial(open: &[tinyasr::Word], tail: &[tinyasr::Word]) -> String {
    if open.is_empty() {
        return clean_punctuation(&join_words(tail));
    }
    if tail.is_empty() {
        return clean_punctuation(&join_words(open));
    }
    // Join concatenated so cross-boundary spacing is handled consistently.
    let mut all: Vec<tinyasr::Word> = Vec::with_capacity(open.len() + tail.len());
    all.extend_from_slice(open);
    all.extend_from_slice(tail);
    clean_punctuation(&join_words(&all))
}

/// Tidy punctuation produced by the recognizer.
///
/// The sentence closer can append an ASCII mark to a word that already ends with a CJK mark
/// (`。.`), or repeat the same mark (`。。`); Japanese auto-punctuation also occasionally
/// places a comma right before a full stop (`、。`). Those duplicates hurt both readability
/// and translation quality, so they are removed here.
pub fn clean_punctuation(text: &str) -> String {
    let is_cjk_end = |c: char| matches!(c, '。' | '！' | '？' | '｡');
    let is_ascii_end = |c: char| matches!(c, '.' | '!' | '?');
    let mut out = String::with_capacity(text.len());
    let mut prev: Option<char> = None;
    for c in text.chars() {
        if c == ' ' {
            if prev.is_some_and(|p| is_cjk_end(p) || is_cjk_punct(p)) {
                continue;
            }
            out.push(c);
            prev = Some(c);
            continue;
        }
        if (is_cjk_end(c) || is_cjk_punct(c)) && out.ends_with(' ') {
            out.pop();
            prev = out.chars().last();
        }
        if let Some(p) = prev {
            let duplicate = (is_cjk_end(p) && is_ascii_end(c))
                || (is_ascii_end(p) && is_cjk_end(c))
                || (c == p && is_cjk_end(c))
                || (c == '。' && matches!(p, '、' | '，' | ','));
            if duplicate {
                if c == '。' && matches!(p, '、' | '，' | ',') {
                    out.pop();
                    out.push(c);
                    prev = Some(c);
                }
                continue;
            }
            if c == '.' && p == '.' {
                let dots = out.chars().rev().take_while(|&x| x == '.').count();
                if dots >= 3 {
                    continue;
                }
            }
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

/// A readable subtitle cue cut out of a longer text, with its character span in that text.
#[derive(Debug, Clone, PartialEq)]
pub struct CuePiece {
    pub text: String,
    /// Character offset of the first character of the cue in the source text.
    pub start: usize,
    /// Character offset just past the last character of the cue in the source text.
    pub end: usize,
}

/// Preferred maximum length of a subtitle cue: 30 characters for CJK scripts, 46 for
/// space-delimited scripts (about two lines in the overlay at the default font size).
pub fn subtitle_char_limit(text: &str) -> usize {
    subtitle_char_limit_scaled(text, 1.0)
}

/// [`subtitle_char_limit`] scaled by the translation profile (fast: shorter cues,
/// quality: longer cues). Keeps a readable minimum of 12 characters.
pub fn subtitle_char_limit_scaled(text: &str, scale: f32) -> usize {
    let mut total = 0usize;
    let mut cjk = 0usize;
    for c in text.chars() {
        if c.is_whitespace() {
            continue;
        }
        total += 1;
        if is_cjk(c) {
            cjk += 1;
        }
    }
    let base = if total > 0 && cjk * 3 >= total {
        30
    } else {
        46
    };
    if (scale - 1.0).abs() < f32::EPSILON {
        return base;
    }
    ((base as f32) * scale).round().max(12.0) as usize
}

/// Sentence character ranges `(start, end)` following the same rules as [`split_sentences`].
fn sentence_ranges(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        let is_cjk_end = matches!(c, '。' | '！' | '？' | '｡');
        let is_latin_end = matches!(c, '.' | '!' | '?' | '‼' | '⁉');
        if is_cjk_end || is_latin_end {
            let mut j = i + 1;
            while j < chars.len()
                && matches!(
                    chars[j],
                    '.' | '!'
                        | '?'
                        | '。'
                        | '！'
                        | '？'
                        | '…'
                        | '」'
                        | '』'
                        | '”'
                        | '"'
                        | '\''
                        | ')'
                        | '）'
                        | ']'
                )
            {
                if matches!(chars[j], '」' | '』' | '”' | '"' | '\'' | ')' | '）' | ']')
                    && j > i + 1
                {
                    break;
                }
                j += 1;
            }
            let mut boundary = is_cjk_end;
            if is_latin_end && !is_cjk_end {
                boundary = j >= chars.len() || chars[j].is_whitespace();
                if c == '.' && j == i + 1 {
                    let prev = if i > 0 { chars[i - 1] } else { ' ' };
                    if prev.is_ascii_digit() && j < chars.len() && chars[j].is_ascii_digit() {
                        boundary = false;
                    }
                    if boundary {
                        let before: String =
                            chars[start..i].iter().collect::<String>().to_lowercase();
                        let last_word = before.split_whitespace().last().unwrap_or("");
                        if matches!(
                            last_word,
                            "m" | "mme"
                                | "mlle"
                                | "dr"
                                | "pr"
                                | "mr"
                                | "mrs"
                                | "ms"
                                | "st"
                                | "vs"
                                | "etc"
                                | "no"
                                | "n°"
                                | "fig"
                                | "p"
                                | "pp"
                                | "ex"
                                | "cf"
                                | "env"
                                | "av"
                                | "apr"
                                | "j.-c"
                        ) {
                            boundary = false;
                        }
                    }
                }
            }
            if boundary {
                out.push((start, j));
                let mut k = j;
                while k < chars.len() && chars[k].is_whitespace() {
                    k += 1;
                }
                start = k;
                i = k;
                continue;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    if start < chars.len() {
        out.push((start, chars.len()));
    }
    out
}

/// Cut `text` into readable subtitle cues of at most `max_chars` characters (plus any
/// trailing punctuation), preferring sentence ends, then clause punctuation and spaces.
pub fn split_cues(text: &str, max_chars: usize) -> Vec<CuePiece> {
    let max_chars = max_chars.max(12);
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<CuePiece> = Vec::new();
    let push_trimmed = |out: &mut Vec<CuePiece>, mut s: usize, mut e: usize| {
        while s < e && chars[s].is_whitespace() {
            s += 1;
        }
        while e > s && chars[e - 1].is_whitespace() {
            e -= 1;
        }
        if s < e {
            out.push(CuePiece {
                text: chars[s..e].iter().collect(),
                start: s,
                end: e,
            });
        }
    };
    for (s0, e0) in sentence_ranges(&chars) {
        let mut s = s0;
        let e = e0;
        while s < e && chars[s].is_whitespace() {
            s += 1;
        }
        while s < e && e - s > max_chars {
            let hard = s + max_chars;
            let min_break = s + (max_chars / 3).max(4);
            let mut cut = None;
            let mut i = hard.min(e - 1);
            while i > min_break {
                let prev = chars[i - 1];
                let next = chars[i];
                let clause = matches!(
                    prev,
                    '、' | '，'
                        | ','
                        | ';'
                        | '；'
                        | ':'
                        | '：'
                        | '・'
                        | '—'
                        | '–'
                        | '…'
                        | '」'
                        | '』'
                        | '）'
                        | ')'
                        | '”'
                        | '"'
                );
                if clause || next.is_whitespace() {
                    cut = Some(i);
                    break;
                }
                i -= 1;
            }
            let c = cut.unwrap_or(hard).min(e);
            push_trimmed(&mut out, s, c);
            s = c;
            while s < e && chars[s].is_whitespace() {
                s += 1;
            }
        }
        push_trimmed(&mut out, s, e);
    }
    out
}

/// The active cue of an open sentence: the latest readable piece that fits a subtitle line.
/// Returns the cue's starting character offset in `text` together with the cue text.
pub fn partial_cue(text: &str, max_chars: usize) -> (usize, String) {
    match split_cues(text, max_chars).pop() {
        Some(p) => (p.start, p.text),
        None => (0, String::new()),
    }
}

/// Letters and digits only — the characters counted for timing interpolation.
pub fn normalized_char_count(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

/// Normalized (letters/digits) length of the first `char_idx` characters of `text`.
pub fn normalized_prefix_count(text: &str, char_idx: usize) -> usize {
    text.chars()
        .take(char_idx)
        .filter(|c| c.is_alphanumeric())
        .count()
}

/// Imported audio has final word timings. Keep pauses and word metadata whenever
/// a cue cut lands on a word boundary. Interpolate only inside a single word.
pub fn file_cues(seg: &Segment) -> Vec<Segment> {
    let mut anchors = vec![(0, seg.start_ms)];
    let mut n = 0;
    for word in &seg.words {
        n += normalized_char_count(&word.text);
        anchors.push((n, word.end_ms));
    }
    if n != normalized_char_count(&seg.text) || n == 0 {
        return split_segment_into_cues(seg, &[], 0);
    }
    let mut cues = split_segment_into_cues(seg, &anchors, 0);
    let mut offset = 0;
    for cue in &mut cues {
        let start = anchors.partition_point(|a| a.0 <= offset) - 1;
        offset += normalized_char_count(&cue.text);
        let end = anchors.partition_point(|a| a.0 <= offset) - 1;
        if start < end
            && anchors[start].0 + normalized_char_count(&cue.text) == anchors[end].0
            && anchors[end].0 == offset
        {
            let words = &seg.words[start..end];
            cue.start_ms = words[0].start_ms;
            cue.end_ms = words[words.len() - 1].end_ms.max(cue.start_ms + 120);
            cue.words = words.to_vec();
        }
    }
    cues
}

#[test]
fn file_cues_preserve_pauses_and_word_times() {
    let a = "これは長い映画の台詞です。";
    let b = "次の台詞まで長い沈黙が続きます。";
    let words = vec![
        Word {
            text: a.into(),
            start_ms: 100,
            end_ms: 1800,
            join: false,
        },
        Word {
            text: b.into(),
            start_ms: 7000,
            end_ms: 9800,
            join: true,
        },
    ];
    let seg = Segment::with_words(100, 9800, format!("{a}{b}"), words);
    let cues = file_cues(&seg);
    assert_eq!(cues.len(), 2);
    assert_eq!((cues[0].end_ms, cues[1].start_ms), (1800, 7000));
    assert_eq!(cues[1].words[0], seg.words[1]);
}

/// Interpolate a stream time (ms) for `abs_n` normalized characters using partial-update
/// anchors `(normalized chars, stream time ms)` sorted by length, falling back to a linear
/// distribution over the segment.
fn anchor_time_ms(
    anchors: &[(usize, u64)],
    abs_n: usize,
    norm_offset: usize,
    seg_norm: usize,
    seg_start: u64,
    seg_end: u64,
) -> u64 {
    let linear = || -> u64 {
        let frac =
            (abs_n.saturating_sub(norm_offset) as f64 / seg_norm.max(1) as f64).clamp(0.0, 1.0);
        seg_start + ((seg_end.saturating_sub(seg_start)) as f64 * frac).round() as u64
    };
    if anchors.is_empty() {
        return linear();
    }
    if let Some(lo) = anchors.iter().rev().find(|a| a.0 <= abs_n) {
        if let Some(hi) = anchors.iter().find(|a| a.0 >= abs_n) {
            if hi.0 == lo.0 {
                return lo.1.clamp(seg_start, seg_end);
            }
            let frac = (abs_n - lo.0) as f64 / (hi.0 - lo.0) as f64;
            let t = lo.1 as f64 + (hi.1 as f64 - lo.1 as f64) * frac;
            return (t.round() as u64).clamp(seg_start, seg_end);
        }
        // Beyond the last anchor: run on to the segment end when the anchor is inside it.
        let seg_end_n = norm_offset + seg_norm;
        if lo.0 > norm_offset && lo.0 < seg_end_n && seg_end > lo.1 {
            let frac = (abs_n - lo.0) as f64 / (seg_end_n - lo.0) as f64;
            let t = lo.1 as f64 + (seg_end as f64 - lo.1 as f64) * frac;
            return (t.round() as u64).clamp(seg_start, seg_end);
        }
    }
    linear()
}

/// Split a finalized segment into readable subtitle cues, interpolating each cut time from
/// the partial-update anchors (see [`anchor_time_ms`]). `norm_offset` is the normalized
/// length of text committed earlier in the same batch (when a single TinyASR phrase spans
/// several segments).
pub fn split_segment_into_cues(
    seg: &Segment,
    anchors: &[(usize, u64)],
    norm_offset: usize,
) -> Vec<Segment> {
    split_segment_into_cues_scaled(seg, anchors, norm_offset, 1.0)
}

/// [`split_segment_into_cues`] with a cue-length scale (see [`subtitle_char_limit_scaled`]).
pub fn split_segment_into_cues_scaled(
    seg: &Segment,
    anchors: &[(usize, u64)],
    norm_offset: usize,
    scale: f32,
) -> Vec<Segment> {
    let limit = subtitle_char_limit_scaled(&seg.text, scale);
    let pieces = split_cues(&seg.text, limit);
    if pieces.len() <= 1 {
        let mut whole = seg.clone();
        whole.text = clean_punctuation(&whole.text);
        return vec![whole];
    }
    let seg_norm = normalized_char_count(&seg.text).max(1);
    let seg_start = seg.start_ms;
    let seg_end = seg.end_ms.max(seg_start + pieces.len() as u64 * 100);
    let mut out = Vec::with_capacity(pieces.len());
    let mut cursor = seg_start;
    for (i, piece) in pieces.iter().enumerate() {
        let end_ms = if i + 1 == pieces.len() {
            seg_end
        } else {
            let abs_n = norm_offset + normalized_prefix_count(&seg.text, piece.end);
            let room = seg_end.saturating_sub((pieces.len() - 1 - i) as u64 * 120);
            let t = anchor_time_ms(anchors, abs_n, norm_offset, seg_norm, seg_start, seg_end);
            t.max(cursor.saturating_add(120))
                .min(room.max(cursor + 120))
        };
        let cue_end = end_ms.max(cursor + 120);
        let mut cue = Segment::new(cursor, cue_end, piece.text.clone());
        cue.words = vec![Word {
            text: piece.text.clone(),
            start_ms: cursor,
            end_ms: cue_end,
            join: false,
        }];
        out.push(cue);
        cursor = end_ms;
    }
    out
}

/// Split text into sentences while keeping the terminating punctuation.
/// Handles Latin terminators (`. ! ? …`) and CJK terminators (`。！？`), and avoids
/// breaking decimals, common abbreviations and ellipses.
pub fn split_sentences(text: &str) -> Vec<String> {
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        let is_cjk_end = matches!(c, '。' | '！' | '？' | '｡');
        let is_latin_end = matches!(c, '.' | '!' | '?' | '‼' | '⁉');
        if is_cjk_end || is_latin_end {
            // Consume repeated terminators and closing quotes/brackets.
            let mut j = i + 1;
            while j < chars.len()
                && matches!(
                    chars[j],
                    '.' | '!'
                        | '?'
                        | '。'
                        | '！'
                        | '？'
                        | '…'
                        | '」'
                        | '』'
                        | '”'
                        | '"'
                        | '\''
                        | ')'
                        | '）'
                        | ']'
                )
            {
                if matches!(chars[j], '」' | '』' | '”' | '"' | '\'' | ')' | '）' | ']')
                    && j > i + 1
                {
                    break;
                }
                j += 1;
            }
            let mut boundary = is_cjk_end;
            if is_latin_end && !is_cjk_end {
                // A boundary requires whitespace or end-of-text after the terminator.
                boundary = j >= chars.len() || chars[j].is_whitespace();
                if c == '.' && j == i + 1 {
                    // Avoid decimals (3.14) and abbreviations (M. Dupont, Dr., etc.).
                    let prev = if i > 0 { chars[i - 1] } else { ' ' };
                    if prev.is_ascii_digit() && j < chars.len() && chars[j].is_ascii_digit() {
                        boundary = false;
                    }
                    if boundary {
                        let before: String =
                            chars[start..i].iter().collect::<String>().to_lowercase();
                        let last_word = before.split_whitespace().last().unwrap_or("");
                        if matches!(
                            last_word,
                            "m" | "mme"
                                | "mlle"
                                | "dr"
                                | "pr"
                                | "mr"
                                | "mrs"
                                | "ms"
                                | "st"
                                | "vs"
                                | "etc"
                                | "no"
                                | "n°"
                                | "fig"
                                | "p"
                                | "pp"
                                | "ex"
                                | "cf"
                                | "env"
                                | "av"
                                | "apr"
                                | "j.-c"
                        ) {
                            boundary = false;
                        }
                    }
                }
            }
            if boundary {
                // Skip whitespace after the terminator.
                let mut k = j;
                while k < chars.len() && chars[k].is_whitespace() {
                    k += 1;
                }
                let piece: String = chars[start..j].iter().collect();
                let piece = piece.trim();
                if !piece.is_empty() {
                    out.push(piece.to_string());
                }
                start = k;
                i = k;
                continue;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    if start < chars.len() {
        let piece: String = chars[start..].iter().collect();
        let piece = piece.trim();
        if !piece.is_empty() {
            out.push(piece.to_string());
        }
    }
    out
}

/// Split a long text into chunks of at most `max_chars` characters, preferring sentence
/// boundaries, then commas, then whitespace.
pub fn chunk_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(40);
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    if text.chars().count() <= max_chars {
        return vec![text.to_string()];
    }
    let sentences = split_sentences(text);
    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    let push_current = |current: &mut String, chunks: &mut Vec<String>| {
        let t = current.trim();
        if !t.is_empty() {
            chunks.push(t.to_string());
        }
        current.clear();
    };
    for sentence in sentences {
        let len = sentence.chars().count();
        if len > max_chars {
            push_current(&mut current, &mut chunks);
            let mut piece = String::new();
            for part in split_soft(&sentence, max_chars) {
                let plen = part.chars().count();
                let clen = piece.chars().count();
                if clen > 0 && clen + 1 + plen > max_chars {
                    chunks.push(piece.trim().to_string());
                    piece.clear();
                }
                if !piece.is_empty() {
                    piece.push(' ');
                }
                piece.push_str(&part);
            }
            if !piece.trim().is_empty() {
                chunks.push(piece.trim().to_string());
            }
            continue;
        }
        let clen = current.chars().count();
        if clen > 0 && clen + 1 + len > max_chars {
            push_current(&mut current, &mut chunks);
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(&sentence);
    }
    push_current(&mut current, &mut chunks);
    chunks
}

fn split_soft(text: &str, max_chars: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let hard_end = (start + max_chars).min(chars.len());
        if hard_end == chars.len() {
            out.push(chars[start..].iter().collect());
            break;
        }
        let window = &chars[start..hard_end];
        let split_at = window
            .iter()
            .rposition(|c| matches!(c, ',' | ';' | ':' | '、' | '，' | ' ' | '\t'))
            .filter(|&p| p > max_chars / 3)
            .unwrap_or(max_chars - 1);
        out.push(chars[start..start + split_at + 1].iter().collect());
        start += split_at + 1;
        while start < chars.len() && chars[start].is_whitespace() {
            start += 1;
        }
    }
    out
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF   // Hiragana + Katakana
        | 0x3400..=0x4DBF // CJK Extension A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xF900..=0xFAFF // Compatibility Ideographs
        | 0xFF66..=0xFF9F // Halfwidth Katakana
        | 0x20000..=0x2FA1F
    )
}

fn is_cjk_punct(c: char) -> bool {
    matches!(
        c,
        '、' | '。'
            | '，'
            | '．'
            | '！'
            | '？'
            | '：'
            | '；'
            | '「'
            | '」'
            | '『'
            | '』'
            | '（'
            | '）'
            | '…'
            | '・'
            | '〜'
    )
}

/// Normalize whitespace and punctuation of machine-translated text.
///
/// * collapses runs of spaces and trims,
/// * removes spaces before `, . ! ? ; :` in non-French targets,
/// * removes spaces between CJK characters and around CJK punctuation (Marian ja/zh outputs
///   often separate sub-word pieces with spaces).
pub fn polish_translation(text: &str, target_lang: &str) -> String {
    let mut s = text
        .replace(['\u{00a0}', '\u{2009}', '\u{202f}'], " ")
        .replace(['\r', '\n', '\t'], " ");
    while s.contains("  ") {
        s = s.replace("  ", " ");
    }
    s = s.trim().to_string();
    let base = crate::languages::base_language(target_lang);
    let cjk_target = matches!(base.as_str(), "ja" | "zh" | "yue");
    if cjk_target {
        let chars: Vec<char> = s.chars().collect();
        let mut out = String::with_capacity(s.len());
        for (i, &c) in chars.iter().enumerate() {
            if c == ' ' {
                let prev = i.checked_sub(1).and_then(|k| chars.get(k)).copied();
                let next = chars.get(i + 1).copied();
                let prev_cjk = prev.map(|p| is_cjk(p) || is_cjk_punct(p)).unwrap_or(false);
                let next_cjk = next.map(|n| is_cjk(n) || is_cjk_punct(n)).unwrap_or(false);
                // Keep the space only when it separates two non-CJK tokens.
                if prev_cjk || next_cjk {
                    continue;
                }
            }
            out.push(c);
        }
        s = out.trim().to_string();
        // Tidy double CJK punctuation & stray ASCII punctuation spacing.
        s = s
            .replace(" 。", "。")
            .replace(" 、", "、")
            .replace(" ，", "，");
    } else if base != "fr" {
        // Remove spaces before punctuation, but keep ellipses readable.
        for pat in [" ,", " .", " !", " ?", " ;", " :", " %"] {
            s = s.replace(pat, &pat[1..]);
        }
        // Opening brackets/punctuation should not be followed by a space.
        s = s.replace("( ", "(").replace("[ ", "[");
        s = s.trim().to_string();
    } else {
        // French typography: keep a single space before ? ! ; : and inside « », remove before comma/period.
        s = s.replace(" ,", ",").replace(" .", ".");
        s = s.replace("  ", " ");
        s = s.trim().to_string();
    }
    s
}

/// Collapse whitespace while preserving line breaks.
pub fn normalize_multiline(text: &str) -> String {
    text.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Clamp and sort segments: non-negative, non-overlapping, strictly increasing starts,
/// minimum 120 ms duration where possible. Used before export/burn-in.
pub fn normalize_segments(segments: &[Segment]) -> Vec<Segment> {
    let mut segs: Vec<Segment> = segments
        .iter()
        .filter(|s| {
            !s.text.trim().is_empty()
                || s.translation
                    .as_deref()
                    .map(|t| !t.trim().is_empty())
                    .unwrap_or(false)
        })
        .cloned()
        .collect();
    segs.sort_by_key(|s| (s.start_ms, s.end_ms));
    for seg in &mut segs {
        if seg.end_ms <= seg.start_ms {
            seg.end_ms = seg.start_ms + 300;
        }
    }
    // Resolve overlaps in favor of the earlier segment keeping its start: trim the
    // previous end to the next start when at least 120 ms remain, otherwise push the
    // next segment to the previous end so timestamps stay monotonic.
    for i in 1..segs.len() {
        let prev_start = segs[i - 1].start_ms;
        let prev_end = segs[i - 1].end_ms;
        if segs[i].start_ms < prev_end {
            let cut = segs[i].start_ms;
            if cut >= prev_start + 120 {
                segs[i - 1].end_ms = cut;
            } else {
                segs[i].start_ms = prev_end;
                if segs[i].end_ms <= segs[i].start_ms {
                    segs[i].end_ms = segs[i].start_ms + 300;
                }
            }
        }
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f32, end: f32, join: bool) -> tinyasr::Word {
        tinyasr::Word {
            text: text.into(),
            start,
            end,
            join,
        }
    }

    #[test]
    fn joins_words_with_spacing_and_cjk() {
        let words = vec![
            w("Hello", 0.0, 0.4, false),
            w(",", 0.4, 0.45, true),
            w("world", 0.5, 0.9, false),
            w("!", 0.9, 1.0, true),
        ];
        assert_eq!(join_words(&words), "Hello, world!");
        let cjk = vec![
            w("こん", 0.0, 0.2, false),
            w("にち", 0.2, 0.4, true),
            w("は", 0.4, 0.5, true),
        ];
        assert_eq!(join_words(&cjk), "こんにちは");
    }

    #[test]
    fn splits_paragraphs_into_segments() {
        let words = vec![
            w("First", 0.0, 0.5, false),
            w("sentence.", 0.5, 1.0, false),
            w("\n\n", 1.0, 1.0, true),
            w("Second", 1.1, 1.5, false),
            w("one.", 1.5, 2.0, false),
        ];
        let segs = words_to_segments(&words);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].text, "First sentence.");
        assert_eq!(segs[1].text, "Second one.");
        assert_eq!(segs[0].start_ms, 0);
        assert_eq!(segs[1].end_ms, 2000);
        assert!(segs[0].words.len() == 2);
    }

    #[test]
    fn split_sentences_handles_french_and_japanese() {
        assert_eq!(
            split_sentences("Bonjour ! Comment allez-vous ? Très bien, merci."),
            vec!["Bonjour !", "Comment allez-vous ?", "Très bien, merci."]
        );
        assert_eq!(
            split_sentences("こんにちは。お元気ですか？はい、元気です！"),
            vec!["こんにちは。", "お元気ですか？", "はい、元気です！"]
        );
        assert_eq!(
            split_sentences("The value is 3.14 today. Dr. Martin agrees."),
            vec!["The value is 3.14 today.", "Dr. Martin agrees."]
        );
    }

    #[test]
    fn chunks_long_text() {
        let text = "One two three four five. Six seven eight nine ten. Eleven twelve thirteen fourteen fifteen.";
        let chunks = chunk_text(text, 45);
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().all(|c| c.chars().count() <= 45));
        assert_eq!(chunks.join(" "), text);
    }

    #[test]
    fn polishes_japanese_spacing() {
        assert_eq!(
            polish_translation("あなた の 日 は どこ に あ る か .", "ja"),
            "あなたの日はどこにあるか."
        );
        assert_eq!(polish_translation("Hello , world !", "en"), "Hello, world!");
        assert_eq!(
            polish_translation("Bonjour , le monde !", "fr"),
            "Bonjour, le monde !"
        );
        assert_eq!(
            polish_translation("東京 は 日本 の 首都 です 。", "ja"),
            "東京は日本の首都です。"
        );
    }

    #[test]
    fn cleans_duplicate_punctuation() {
        assert_eq!(clean_punctuation("ヤコブのはしご。."), "ヤコブのはしご。");
        assert_eq!(clean_punctuation("俺をよ!"), "俺をよ!");
        assert_eq!(clean_punctuation("本当に、。すごい"), "本当に。すごい");
        assert_eq!(clean_punctuation("ええ 。"), "ええ。");
        assert_eq!(clean_punctuation("待って..."), "待って...");
        assert_eq!(clean_punctuation("。。"), "。");
    }

    #[test]
    fn splits_long_japanese_into_readable_cues() {
        let text = "板取裕二は始まりののろしなんだ。あれが少ないと生き続ける限り呪いの連鎖は止まらない、俺はお前らを信用してない。";
        assert_eq!(subtitle_char_limit(text), 30);
        let cues = split_cues(text, 30);
        assert!(cues.len() >= 3, "cues: {cues:?}");
        assert!(
            cues.iter().all(|c| c.text.chars().count() <= 31),
            "cues: {cues:?}"
        );
        // Cues cover the text in order without gaps.
        let chars: Vec<char> = text.chars().collect();
        let mut pos = 0usize;
        for cue in &cues {
            assert!(cue.start >= pos);
            let piece: String = chars[cue.start..cue.end].iter().collect();
            assert_eq!(piece, cue.text);
            pos = cue.end;
        }
        assert_eq!(cues.last().unwrap().end, chars.len());
        assert!(cues.iter().any(|c| c.text.ends_with('、')));
    }

    #[test]
    fn scaled_cue_limits_follow_profile() {
        let ja = "あいうえおかきくけこさしすせそたちつてとなにぬねの";
        assert_eq!(subtitle_char_limit(ja), 30);
        assert_eq!(subtitle_char_limit_scaled(ja, 1.0), 30);
        assert_eq!(subtitle_char_limit_scaled(ja, 0.8), 24);
        let quality = subtitle_char_limit_scaled(ja, 1.15);
        assert!((34..=35).contains(&quality), "{quality}");
        let latin = "This is a fairly long English sentence used to test cue scaling.";
        assert_eq!(subtitle_char_limit(latin), 46);
        assert!(subtitle_char_limit_scaled(latin, 0.8) < 46);
        assert!(subtitle_char_limit_scaled(latin, 1.15) > 46);
    }

    #[test]
    fn partial_cue_keeps_the_tail() {
        let text = "術式が剥奪されて死ぬかもしれない、こいつらはどこまで行っても呪いなんだ。";
        let (start, cue) = partial_cue(text, 30);
        assert!(start > 0 || text.chars().count() <= 30);
        assert!(text.chars().skip(start).collect::<String>() == cue);
        assert!(cue.chars().count() <= 30);
        assert!(cue.ends_with('。'));
        // Short text stays whole.
        let (s0, whole) = partial_cue("痛み。", 30);
        assert_eq!((s0, whole.as_str()), (0, "痛み。"));
    }

    #[test]
    fn splits_segments_with_anchor_timing() {
        let text = "最初の文です。二番目の、少し長い文がここにあります。最後の文です。";
        let seg = Segment::new(1_000, 10_000, text);
        // Anchors place the first sentence end at 3 s and the rest at 9 s.
        let anchors = vec![(6usize, 3_000u64), (30, 9_000)];
        let cues = split_segment_into_cues(&seg, &anchors, 0);
        assert!(cues.len() >= 2, "cues: {cues:?}");
        assert_eq!(cues[0].start_ms, 1_000);
        assert!(cues[0].end_ms <= 3_500, "first cue: {:?}", cues[0]);
        assert!(cues.windows(2).all(|w| w[0].end_ms <= w[1].start_ms));
        assert_eq!(cues.last().unwrap().end_ms, 10_000);
        assert_eq!(
            cues.iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>()
                .join(""),
            text
        );
    }

    #[test]
    fn normalizes_overlapping_segments() {
        let mut a = Segment::new(1000, 2500, "A");
        a.translation = Some("A'".into());
        let b = Segment::new(2000, 3000, "B");
        let segs = normalize_segments(&[b, a]);
        assert_eq!(segs[0].start_ms, 1000);
        assert_eq!(segs[0].end_ms, 2000);
        assert_eq!(segs[1].start_ms, 2000);
    }
}
