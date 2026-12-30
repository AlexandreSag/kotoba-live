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
            let text = join_words(&owned);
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
        return join_words(tail);
    }
    if tail.is_empty() {
        return join_words(open);
    }
    // Join concatenated so cross-boundary spacing is handled consistently.
    let mut all: Vec<tinyasr::Word> = Vec::with_capacity(open.len() + tail.len());
    all.extend_from_slice(open);
    all.extend_from_slice(tail);
    join_words(&all)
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
