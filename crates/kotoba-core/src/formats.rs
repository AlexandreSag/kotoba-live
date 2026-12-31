//! Subtitle and transcript exporters (SRT, WebVTT, TXT, JSON) plus ASS generation
//! for burning subtitles into videos with FFmpeg/libass.

use crate::error::{KotobaError, Result};
use crate::settings::{font_choice, SubtitleStyle};
use crate::text::normalize_segments;
use crate::types::{ContentMode, ExportFormat, Segment, Transcript};

/// Format milliseconds as `HH:MM:SS,mmm` (SRT).
pub fn timestamp_srt(ms: u64) -> String {
    let ms = ms as u128;
    let h = ms / 3_600_000;
    let m = (ms / 60_000) % 60;
    let s = (ms / 1000) % 60;
    let millis = ms % 1000;
    format!("{h:02}:{m:02}:{s:02},{millis:03}")
}

/// Format milliseconds as `HH:MM:SS.mmm` (WebVTT / ASS-friendly).
pub fn timestamp_vtt(ms: u64) -> String {
    timestamp_srt(ms).replace(',', ".")
}

/// Format milliseconds as `H:MM:SS.cc` (ASS, centiseconds).
pub fn timestamp_ass(ms: u64) -> String {
    let cs_total = (ms + 5) / 10;
    let h = cs_total / 360_000;
    let m = (cs_total / 6000) % 60;
    let s = (cs_total / 100) % 60;
    let cs = cs_total % 100;
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

/// Human-readable `MM:SS` / `H:MM:SS` for UI-facing strings.
pub fn timestamp_compact(ms: u64) -> String {
    let total = ms / 1000;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn cue_text(seg: &Segment, mode: ContentMode) -> Option<String> {
    let clean = |s: &str| s.trim().replace("\r\n", "\n").replace('\r', "\n");
    match mode {
        ContentMode::Source => {
            let t = clean(&seg.text);
            (!t.is_empty()).then_some(t)
        }
        ContentMode::Translation => {
            let t = clean(seg.translation.as_deref().unwrap_or(""));
            (!t.is_empty()).then_some(t)
        }
        ContentMode::Bilingual => {
            let src = clean(&seg.text);
            let tr = clean(seg.translation.as_deref().unwrap_or(""));
            match (src.is_empty(), tr.is_empty()) {
                (false, false) => Some(format!("{src}\n{tr}")),
                (false, true) => Some(src),
                (true, false) => Some(tr),
                (true, true) => None,
            }
        }
    }
}

/// Render SubRip (`.srt`).
pub fn format_srt(segments: &[Segment], mode: ContentMode) -> String {
    let segs = normalize_segments(segments);
    let mut out = String::new();
    let mut index = 0usize;
    for seg in &segs {
        let Some(text) = cue_text(seg, mode) else {
            continue;
        };
        index += 1;
        out.push_str(&format!("{index}\n"));
        out.push_str(&format!(
            "{} --> {}\n",
            timestamp_srt(seg.start_ms),
            timestamp_srt(seg.end_ms)
        ));
        out.push_str(&text);
        out.push_str("\n\n");
    }
    out
}

/// Render WebVTT (`.vtt`).
pub fn format_vtt(segments: &[Segment], mode: ContentMode) -> String {
    let segs = normalize_segments(segments);
    let mut out = String::from("WEBVTT\n\n");
    for seg in &segs {
        let Some(text) = cue_text(seg, mode) else {
            continue;
        };
        out.push_str(&format!(
            "{} --> {}\n",
            timestamp_vtt(seg.start_ms),
            timestamp_vtt(seg.end_ms)
        ));
        // WebVTT forbids the literal sequence "-->" inside cue payloads.
        out.push_str(&text.replace("-->", "→"));
        out.push_str("\n\n");
    }
    out
}

/// Render plain text (`.txt`).
pub fn format_txt(segments: &[Segment], mode: ContentMode) -> String {
    let segs = normalize_segments(segments);
    let blocks: Vec<String> = segs
        .iter()
        .filter_map(|s| cue_text(s, mode))
        .map(|t| match mode {
            ContentMode::Bilingual => {
                let mut lines = t.lines();
                match (lines.next(), lines.next()) {
                    (Some(a), Some(b)) => format!("{a}\n{b}"),
                    (Some(a), None) => a.to_string(),
                    _ => String::new(),
                }
            }
            _ => t.replace('\n', " "),
        })
        .filter(|t| !t.trim().is_empty())
        .collect();
    if blocks.is_empty() {
        return String::new();
    }
    let mut out = blocks.join("\n\n");
    out.push('\n');
    out
}

/// Render JSON (`.json`), preserving the full transcript document.
pub fn format_json(transcript: &Transcript, _mode: ContentMode) -> Result<String> {
    Ok(serde_json::to_string_pretty(transcript)?)
}

/// Export a transcript in the requested format.
pub fn export_transcript(
    transcript: &Transcript,
    format: ExportFormat,
    mode: ContentMode,
) -> Result<String> {
    match format {
        ExportFormat::Srt => Ok(format_srt(&transcript.segments, mode)),
        ExportFormat::Vtt => Ok(format_vtt(&transcript.segments, mode)),
        ExportFormat::Txt => Ok(format_txt(&transcript.segments, mode)),
        ExportFormat::Json => format_json(transcript, mode),
    }
}

/// Export a transcript to a file, creating parent directories as needed.
pub fn export_to_file(
    transcript: &Transcript,
    format: ExportFormat,
    mode: ContentMode,
    path: &std::path::Path,
) -> Result<()> {
    let content = export_transcript(transcript, format, mode)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, content)?;
    Ok(())
}

fn hex_to_rgb(hex: &str) -> (u8, u8, u8) {
    let h = hex.trim().trim_start_matches('#');
    if h.len() == 3 {
        let r = u8::from_str_radix(&h[0..1].repeat(2), 16).unwrap_or(255);
        let g = u8::from_str_radix(&h[1..2].repeat(2), 16).unwrap_or(255);
        let b = u8::from_str_radix(&h[2..3].repeat(2), 16).unwrap_or(255);
        (r, g, b)
    } else if h.len() == 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(255);
        (r, g, b)
    } else {
        (255, 255, 255)
    }
}

/// ASS color literal `&HAABBGGRR` where AA is transparency (00 opaque, FF transparent).
pub fn ass_color(hex: &str, opacity: f32) -> String {
    let (r, g, b) = hex_to_rgb(hex);
    let alpha = ((1.0 - opacity.clamp(0.0, 1.0)) * 255.0).round() as u8;
    format!("&H{:02X}{:02X}{:02X}{:02X}", alpha, b, g, r)
}

/// Escape text for an ASS dialogue payload.
pub fn ass_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\r' => {}
            '\n' => out.push_str("\\N"),
            _ => out.push(ch),
        }
    }
    out
}

/// Build an ASS document whose styling mirrors the overlay's [`SubtitleStyle`].
/// Virtual canvas is 1920×1080; libass scales it to the output resolution.
pub fn build_ass(transcript: &Transcript, style: &SubtitleStyle, mode: ContentMode) -> String {
    let style = style.clone().sanitized();
    let scale = 1.15f32;
    let orig_size = (style.font_size as f32 * scale).round().max(16.0);
    let trans_size = (orig_size * style.translation_size_ratio).round().max(14.0);
    let font = font_choice(&style.font_family);
    let align = match style.position.as_str() {
        "top" => 8,
        "center" => 5,
        _ => 2,
    };
    let margin_v = match style.position.as_str() {
        "center" => 0,
        _ => 56,
    };
    let side = (((100.0 - style.max_width_pct as f32) / 200.0) * 1920.0).round() as i32 + 32;
    let has_bg = style.background_opacity > 0.02;
    let border_style = if has_bg { 3 } else { 1 };
    let bg_alpha = ((1.0 - style.background_opacity) * 255.0).round() as u8;
    let bg_bgr = {
        let (r, g, b) = hex_to_rgb(&style.background_color);
        format!("&H{:02X}{:02X}{:02X}{:02X}", bg_alpha, b, g, r)
    };
    let primary = ass_color(&style.text_color, 1.0);
    let outline_col = ass_color(&style.outline_color, 1.0);
    let outline = if has_bg {
        // libass draws BorderStyle 3 boxes with a uniform border width: scale the configured
        // padding so the pill breathes like the transparent overlay.
        (style.background_padding as f32 * 1.55).max(0.0)
    } else {
        (style.outline_width * scale).max(0.0)
    };
    let shadow = if !has_bg && style.shadow { 1 } else { 0 };
    let back_col = if has_bg {
        bg_bgr.clone()
    } else {
        ass_color(&style.outline_color, 0.7)
    };
    let border_col = if has_bg { bg_bgr } else { outline_col };

    let mut out = String::new();
    out.push_str("[Script Info]\n");
    out.push_str("ScriptType: v4.00+\n");
    out.push_str("PlayResX: 1920\nPlayResY: 1080\n");
    out.push_str("WrapStyle: 0\n");
    out.push_str("ScaledBorderAndShadow: yes\n");
    out.push_str("YCbCr Matrix: TV.709\n");
    out.push_str("; Generated by Kotoba Live\n\n");
    out.push_str("[V4+ Styles]\n");
    out.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    out.push_str(&format!(
        "Style: Default,{},{},{},&H000000FF,{},{},0,0,0,0,100,100,0,0,{},{},{},{},{},{},{},1\n\n",
        font.ass_family,
        orig_size,
        primary,
        border_col,
        back_col,
        border_style,
        outline,
        shadow,
        align,
        side,
        side,
        margin_v
    ));
    out.push_str("[Events]\n");
    out.push_str(
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );

    let segs = normalize_segments(&transcript.segments);
    let trans_color = {
        let (r, g, b) = hex_to_rgb(&style.translation_color);
        format!("&H00{:02X}{:02X}{:02X}&", b, g, r)
    };
    for seg in segs {
        let src = seg.text.trim();
        let tr = seg.translation.as_deref().unwrap_or("").trim();
        let want_src = style.show_original && !src.is_empty() && mode != ContentMode::Translation;
        let want_tr = style.show_translation
            && !tr.is_empty()
            && mode != ContentMode::Source
            && transcript.translated;
        let payload = match (want_src, want_tr) {
            (true, true) => {
                let s = ass_escape(src);
                let t = format!("{{\\fs{}\\c{}}}{}", trans_size, trans_color, ass_escape(tr));
                if style.translation_first {
                    format!("{t}\\N{{\\r}}{s}")
                } else {
                    format!("{s}\\N{t}")
                }
            }
            (true, false) => ass_escape(src),
            (false, true) => format!("{{\\fs{}\\c{}}}{}", trans_size, trans_color, ass_escape(tr)),
            (false, false) => continue,
        };
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            timestamp_ass(seg.start_ms),
            timestamp_ass(seg.end_ms.max(seg.start_ms + 200)),
            payload
        ));
    }
    out
}

/// Write the ASS file and return its path. Used internally before invoking FFmpeg.
pub fn write_ass(
    transcript: &Transcript,
    style: &SubtitleStyle,
    mode: ContentMode,
    path: &std::path::Path,
) -> Result<()> {
    if !transcript.segments.iter().any(|s| {
        !s.text.trim().is_empty()
            || s.translation
                .as_deref()
                .map(|t| !t.trim().is_empty())
                .unwrap_or(false)
    }) {
        return Err(KotobaError::Export(
            "transcript has no subtitle to burn".into(),
        ));
    }
    std::fs::write(path, build_ass(transcript, style, mode))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_transcript() -> Transcript {
        let mut t = Transcript::new("Exemple", crate::types::SourceKind::File, "fr");
        let mut a = Segment::new(500, 2600, "Bonjour tout le monde.");
        a.translation = Some("Hello everyone.".into());
        let mut b = Segment::new(3000, 5200, "Comment allez-vous ?");
        b.translation = Some("How are you?".into());
        t.segments = vec![a, b];
        t.translated = true;
        t.target_language = Some("en".into());
        t
    }

    #[test]
    fn timestamp_formats() {
        assert_eq!(timestamp_srt(0), "00:00:00,000");
        assert_eq!(timestamp_srt(3_723_456), "01:02:03,456");
        assert_eq!(timestamp_vtt(3_723_456), "01:02:03.456");
        assert_eq!(timestamp_ass(3_723_456), "1:02:03.46");
        assert_eq!(timestamp_compact(65_000), "01:05");
        assert_eq!(timestamp_compact(3_665_000), "1:01:05");
    }

    #[test]
    fn srt_bilingual_and_source() {
        let t = sample_transcript();
        let srt = format_srt(&t.segments, ContentMode::Bilingual);
        assert!(srt.starts_with(
            "1\n00:00:00,500 --> 00:00:02,600\nBonjour tout le monde.\nHello everyone.\n\n2\n"
        ));
        let src = format_srt(&t.segments, ContentMode::Source);
        assert!(!src.contains("Hello everyone."));
        let tr = format_srt(&t.segments, ContentMode::Translation);
        assert!(!tr.contains("Bonjour"));
        assert!(tr.contains("How are you?"));
    }

    #[test]
    fn vtt_has_header_and_dots() {
        let t = sample_transcript();
        let vtt = format_vtt(&t.segments, ContentMode::Bilingual);
        assert!(vtt.starts_with("WEBVTT\n\n00:00:00.500 --> 00:00:02.600\n"));
        assert!(vtt.contains("Comment allez-vous ?\nHow are you?"));
    }

    #[test]
    fn txt_layout() {
        let t = sample_transcript();
        let txt = format_txt(&t.segments, ContentMode::Bilingual);
        assert_eq!(
            txt,
            "Bonjour tout le monde.\nHello everyone.\n\nComment allez-vous ?\nHow are you?\n"
        );
        let src = format_txt(&t.segments, ContentMode::Source);
        assert_eq!(src, "Bonjour tout le monde.\n\nComment allez-vous ?\n");
    }

    #[test]
    fn json_roundtrip() {
        let t = sample_transcript();
        let json = export_transcript(&t, ExportFormat::Json, ContentMode::Bilingual).unwrap();
        let back: Transcript = serde_json::from_str(&json).unwrap();
        assert_eq!(back.segments.len(), 2);
        assert_eq!(
            back.segments[0].translation.as_deref(),
            Some("Hello everyone.")
        );
        assert_eq!(back.id, t.id);
    }

    #[test]
    fn ass_styles_and_dialogues() {
        let mut t = sample_transcript();
        t.segments
            .push(Segment::new(6000, 7000, "Ligne {spéciale}\nsuivante"));
        let style = SubtitleStyle::default();
        let ass = build_ass(&t, &style, ContentMode::Bilingual);
        assert!(ass.contains("[Script Info]"));
        assert!(ass.contains("PlayResX: 1920"));
        assert!(ass.contains("Style: Default,Inter,"));
        assert!(ass.contains("Dialogue: 0,0:00:00.50,0:00:02.60,Default,,0,0,0,,"));
        assert!(ass.contains("Bonjour tout le monde.\\N{\\fs"));
        assert!(ass.contains("Ligne \\{spéciale\\}\\Nsuivante"));
        assert!(ass.contains("&H000000FF")); // secondary color field, valid ASS

        let no_bg = SubtitleStyle {
            background_opacity: 0.0,
            ..SubtitleStyle::default()
        };
        let ass2 = build_ass(&t, &no_bg, ContentMode::Source);
        assert!(ass2.contains(",1,")); // BorderStyle 1 when no background box
        assert!(!ass2.contains("Hello everyone."));
        assert!(!ass2.contains("Hello"));
    }

    #[test]
    fn ass_color_bgr_order() {
        // #FF8000 (orange) → BB=00, GG=80, RR=FF
        assert_eq!(ass_color("#FF8000", 1.0), "&H000080FF");
        assert_eq!(ass_color("#000000", 0.0), "&HFF000000");
    }

    #[test]
    fn ass_drops_translation_when_not_translated() {
        let mut t = sample_transcript();
        t.translated = false;
        let ass = build_ass(&t, &SubtitleStyle::default(), ContentMode::Bilingual);
        assert!(!ass.contains("Hello everyone."));
        assert!(ass.contains("Bonjour tout le monde."));
    }
}
