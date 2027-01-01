//! Persistent user settings with forward-compatible defaults.
//!
//! Settings live in `<app data>/settings.json`. Missing fields are filled from
//! [`AppSettings::default`] thanks to `#[serde(default)]`, so upgrading the app never
//! invalidates an existing profile.

use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::error::Result;

fn default_ui_language() -> String {
    "fr".into()
}
fn default_theme() -> String {
    "system".into()
}
fn default_font() -> String {
    "inter".into()
}
fn default_font_size() -> u32 {
    34
}
fn default_text_color() -> String {
    "#FFFFFF".into()
}
fn default_outline_color() -> String {
    "#0B0B0F".into()
}
fn default_outline_width() -> f32 {
    2.0
}
fn default_bg_color() -> String {
    "#08080B".into()
}
fn default_bg_opacity() -> f32 {
    0.58
}
fn default_bg_padding() -> u32 {
    12
}
fn default_bg_radius() -> u32 {
    14
}
fn default_position() -> String {
    "bottom".into()
}
fn default_alignment() -> String {
    "center".into()
}
fn default_max_width() -> u32 {
    88
}
fn default_true() -> bool {
    true
}
fn default_translation_ratio() -> f32 {
    0.82
}
fn default_translation_color() -> String {
    "#FFD9D2".into()
}
fn default_japanese_script() -> String {
    "kanji".into()
}
fn default_source() -> String {
    "microphone".into()
}
fn default_language() -> String {
    "auto".into()
}
fn default_target_language() -> String {
    "fr".into()
}
fn default_auto_detect_seconds() -> u32 {
    4
}
fn default_beam() -> u32 {
    4
}
fn default_device() -> String {
    "auto".into()
}
fn default_max_chars() -> u32 {
    180
}

/// Visual style shared between the transparent overlay and burned-in subtitles.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleStyle {
    /// Font key from the curated list (see [`FONT_CHOICES`]).
    pub font_family: String,
    /// Primary text size in logical pixels (overlay at 1× scaling; burned-in at 1080p).
    pub font_size: u32,
    pub text_color: String,
    pub outline_color: String,
    /// Text outline width in logical pixels (0 disables the stroke).
    pub outline_width: f32,
    pub background_color: String,
    /// 0.0 (transparent) ..= 1.0 (opaque).
    pub background_opacity: f32,
    pub background_padding: u32,
    pub background_radius: u32,
    /// Vertical placement inside the overlay: `top`, `center` or `bottom`.
    pub position: String,
    /// Horizontal alignment of the text inside its box: `center` or `left`.
    pub alignment: String,
    /// Maximum width of the subtitle box, in percent of the overlay width.
    pub max_width_pct: u32,
    pub show_original: bool,
    pub show_translation: bool,
    /// Translation font size relative to the original (0.6 ..= 1.0).
    pub translation_size_ratio: f32,
    pub translation_color: String,
    /// When true, the translation is displayed above the original text.
    pub translation_first: bool,
    pub shadow: bool,
    /// Japanese recognition script: `kanji` (kanji + kana), `hiragana` or `katakana`.
    pub japanese_script: String,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            font_family: default_font(),
            font_size: default_font_size(),
            text_color: default_text_color(),
            outline_color: default_outline_color(),
            outline_width: default_outline_width(),
            background_color: default_bg_color(),
            background_opacity: default_bg_opacity(),
            background_padding: default_bg_padding(),
            background_radius: default_bg_radius(),
            position: default_position(),
            alignment: default_alignment(),
            max_width_pct: default_max_width(),
            show_original: default_true(),
            show_translation: default_true(),
            translation_size_ratio: default_translation_ratio(),
            translation_color: default_translation_color(),
            translation_first: false,
            shadow: default_true(),
            japanese_script: default_japanese_script(),
        }
    }
}

impl SubtitleStyle {
    /// Clamp every numeric field to its supported range and validate colors.
    pub fn sanitized(mut self) -> Self {
        self.font_size = self.font_size.clamp(14, 96);
        self.outline_width = self.outline_width.clamp(0.0, 8.0);
        self.background_opacity = self.background_opacity.clamp(0.0, 1.0);
        self.background_padding = self.background_padding.clamp(0, 40);
        self.background_radius = self.background_radius.clamp(0, 40);
        self.max_width_pct = self.max_width_pct.clamp(40, 100);
        self.translation_size_ratio = self.translation_size_ratio.clamp(0.55, 1.0);
        if !matches!(self.position.as_str(), "top" | "center" | "bottom") {
            self.position = "bottom".into();
        }
        if !matches!(self.alignment.as_str(), "left" | "center") {
            self.alignment = "center".into();
        }
        if !matches!(
            self.japanese_script.as_str(),
            "kanji" | "hiragana" | "katakana"
        ) {
            self.japanese_script = "kanji".into();
        }
        for color in [
            &mut self.text_color,
            &mut self.outline_color,
            &mut self.background_color,
            &mut self.translation_color,
        ] {
            if !is_hex_color(color) {
                *color = "#FFFFFF".into();
            } else {
                *color = color.to_uppercase();
            }
        }
        self
    }

    /// ASR code for a Japanese source: maps the script preference to TinyASR's language variants.
    pub fn japanese_asr_code(&self) -> &'static str {
        match self.japanese_script.as_str() {
            "hiragana" => "ja-Hira",
            "katakana" => "ja-Kana",
            _ => "ja",
        }
    }
}

/// Accept `#RGB` or `#RRGGBB`.
pub fn is_hex_color(value: &str) -> bool {
    let v = value.trim();
    let hex = v.strip_prefix('#').unwrap_or("");
    (hex.len() == 6 || hex.len() == 3) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

/// Curated font keys and their CSS/ASS family names.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontChoice {
    pub key: &'static str,
    pub label: &'static str,
    /// Primary family used for the overlay (CSS font stack fallback is appended client-side).
    pub css_family: &'static str,
    /// Family handed to libass for burned-in subtitles.
    pub ass_family: &'static str,
}

pub const FONT_CHOICES: &[FontChoice] = &[
    FontChoice {
        key: "inter",
        label: "Inter",
        css_family: "Inter Variable, Inter",
        ass_family: "Inter",
    },
    FontChoice {
        key: "system",
        label: "System",
        css_family: "system-ui, -apple-system, Segoe UI",
        ass_family: "Segoe UI",
    },
    FontChoice {
        key: "sf",
        label: "SF Pro",
        css_family: "-apple-system, SF Pro Display, Helvetica Neue",
        ass_family: "Helvetica Neue",
    },
    FontChoice {
        key: "segoe",
        label: "Segoe UI",
        css_family: "Segoe UI Variable, Segoe UI",
        ass_family: "Segoe UI",
    },
    FontChoice {
        key: "helvetica",
        label: "Helvetica Neue",
        css_family: "Helvetica Neue, Helvetica, Arial",
        ass_family: "Helvetica Neue",
    },
    FontChoice {
        key: "arial",
        label: "Arial",
        css_family: "Arial, Helvetica",
        ass_family: "Arial",
    },
    FontChoice {
        key: "noto",
        label: "Noto Sans",
        css_family: "Noto Sans, Noto Sans JP",
        ass_family: "Noto Sans",
    },
    FontChoice {
        key: "yu-gothic",
        label: "Yu Gothic",
        css_family: "Yu Gothic UI, Yu Gothic, Meiryo, Noto Sans JP",
        ass_family: "Yu Gothic",
    },
    FontChoice {
        key: "hiragino",
        label: "Hiragino Sans",
        css_family: "Hiragino Sans, Hiragino Kaku Gothic ProN, Noto Sans JP",
        ass_family: "Hiragino Sans",
    },
    FontChoice {
        key: "meiryo",
        label: "Meiryo",
        css_family: "Meiryo, Yu Gothic, Noto Sans JP",
        ass_family: "Meiryo",
    },
    FontChoice {
        key: "georgia",
        label: "Georgia",
        css_family: "Georgia, Times New Roman, serif",
        ass_family: "Georgia",
    },
];

pub fn font_choice(key: &str) -> FontChoice {
    FONT_CHOICES
        .iter()
        .find(|f| f.key == key)
        .copied()
        .unwrap_or(FONT_CHOICES[0])
}

/// Real-time transcription defaults.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveSettings {
    pub hotwords: String,
    pub learn_terms: bool,
    /// `microphone` or `system`.
    pub source: String,
    /// Input device name; `None` means the system default microphone.
    pub input_device: Option<String>,
    /// `auto` or an exact ASR language code.
    pub language: String,
    /// Target translation language, or `none`.
    pub target_language: String,
    pub bilingual: bool,
    /// Seconds of audio buffered before automatic language identification.
    pub auto_detect_seconds: u32,
    /// Translate the open sentence while the speaker is still talking.
    pub partial_translation: bool,
    /// Threads for TinyASR (0 = automatic).
    pub threads: u32,
    /// Beam width of live re-decodes (1..=5).
    pub beam: u32,
}

impl Default for LiveSettings {
    fn default() -> Self {
        Self {
            hotwords: String::new(),
            learn_terms: false,
            source: default_source(),
            input_device: None,
            language: default_language(),
            target_language: default_target_language(),
            bilingual: true,
            auto_detect_seconds: default_auto_detect_seconds(),
            partial_translation: true,
            threads: 0,
            beam: default_beam(),
        }
    }
}

impl LiveSettings {
    pub fn sanitized(mut self) -> Self {
        if !matches!(self.source.as_str(), "microphone" | "system") {
            self.source = "microphone".into();
        }
        self.hotwords = self.hotwords.chars().take(2048).collect();
        self.auto_detect_seconds = self.auto_detect_seconds.clamp(2, 15);
        self.threads = self.threads.min(64);
        self.beam = self.beam.clamp(1, 5);
        if self.target_language.is_empty() {
            self.target_language = "none".into();
        }
        self
    }
}

/// Local translation engine preferences.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TranslationSettings {
    /// `fast`, `balanced` or `quality` (latency / quality trade-off).
    pub profile: String,
    /// `auto`, `cpu` or `gpu` (GPU is used when the build and hardware support it).
    pub device: String,
    /// CPU threads for ONNX Runtime (0 = automatic).
    pub threads: u32,
    /// Segments longer than this many characters are split before translation.
    pub max_chars_per_chunk: u32,
    pub cache_enabled: bool,
}

impl Default for TranslationSettings {
    fn default() -> Self {
        Self {
            profile: "balanced".into(),
            device: default_device(),
            threads: 0,
            max_chars_per_chunk: default_max_chars(),
            cache_enabled: true,
        }
    }
}

impl TranslationSettings {
    pub fn sanitized(mut self) -> Self {
        if !matches!(self.profile.as_str(), "fast" | "balanced" | "quality") {
            self.profile = "balanced".into();
        }
        if !matches!(self.device.as_str(), "auto" | "cpu" | "gpu") {
            self.device = "auto".into();
        }
        self.threads = self.threads.min(64);
        self.max_chars_per_chunk = self.max_chars_per_chunk.clamp(60, 480);
        self
    }
}

/// Configurable global shortcuts (Tauri accelerator syntax).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Shortcuts {
    pub toggle_live: String,
    pub toggle_overlay: String,
    pub toggle_click_through: String,
    pub toggle_main: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            toggle_live: "CommandOrControl+Shift+L".into(),
            toggle_overlay: "CommandOrControl+Shift+O".into(),
            toggle_click_through: "CommandOrControl+Shift+T".into(),
            toggle_main: "CommandOrControl+Shift+K".into(),
        }
    }
}

/// Root settings document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub ui_language: String,
    /// `system`, `light` or `dark`.
    pub theme: String,
    pub subtitle_style: SubtitleStyle,
    pub live: LiveSettings,
    pub translation: TranslationSettings,
    pub shortcuts: Shortcuts,
    /// When true, mouse clicks pass through the overlay to the app underneath.
    pub overlay_click_through: bool,
    /// Overlay is shown when live transcription starts.
    pub overlay_auto_show: bool,
    /// Show latency / RTF diagnostics in the live view.
    pub show_diagnostics: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ui_language: default_ui_language(),
            theme: default_theme(),
            subtitle_style: SubtitleStyle::default(),
            live: LiveSettings::default(),
            translation: TranslationSettings::default(),
            shortcuts: Shortcuts::default(),
            overlay_click_through: false,
            overlay_auto_show: true,
            show_diagnostics: true,
        }
    }
}

impl AppSettings {
    pub fn sanitized(mut self) -> Self {
        if !matches!(self.ui_language.as_str(), "fr" | "en" | "ja") {
            self.ui_language = "fr".into();
        }
        if !matches!(self.theme.as_str(), "system" | "light" | "dark") {
            self.theme = "system".into();
        }
        self.subtitle_style = self.subtitle_style.sanitized();
        self.live = self.live.sanitized();
        self.translation = self.translation.sanitized();
        self
    }

    /// Load settings from disk, returning defaults when the file is missing or unreadable.
    /// A corrupt file is backed up next to the original (`settings.json.bak`) before defaulting.
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<AppSettings>(&text) {
                Ok(s) => s.sanitized(),
                Err(_) => {
                    let _ = std::fs::copy(path, path.with_extension("json.bak"));
                    AppSettings::default()
                }
            },
            Err(_) => AppSettings::default(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let s = AppSettings::default();
        assert_eq!(s.ui_language, "fr");
        assert_eq!(s.subtitle_style.font_family, "inter");
        assert_eq!(s.live.language, "auto");
        assert_eq!(s.live.target_language, "fr");
        assert!(s.live.bilingual);
    }

    #[test]
    fn sanitizes_style() {
        let style = SubtitleStyle {
            font_size: 500,
            background_opacity: 3.0,
            text_color: "red".into(),
            position: "diagonal".into(),
            japanese_script: "kana".into(),
            ..Default::default()
        };
        let s = style.sanitized();
        assert_eq!(s.font_size, 96);
        assert_eq!(s.background_opacity, 1.0);
        assert_eq!(s.text_color, "#FFFFFF");
        assert_eq!(s.position, "bottom");
        assert_eq!(s.japanese_script, "kanji");
        assert_eq!(s.japanese_asr_code(), "ja");
    }

    #[test]
    fn roundtrips_forward_compatible() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut s = AppSettings {
            ui_language: "ja".into(),
            theme: "dark".into(),
            ..Default::default()
        };
        s.subtitle_style.japanese_script = "hiragana".into();
        s.save(&path).unwrap();
        let loaded = AppSettings::load(&path);
        assert_eq!(loaded, s);
        // Older file with only one field loads with defaults for the rest.
        std::fs::write(&path, r#"{"uiLanguage":"en"}"#).unwrap();
        let partial = AppSettings::load(&path);
        assert_eq!(partial.ui_language, "en");
        assert_eq!(partial.live.target_language, "fr");
    }

    #[test]
    fn translation_profile_defaults_and_fallback() {
        let s = TranslationSettings::default();
        assert_eq!(s.profile, "balanced");
        let fast = TranslationSettings {
            profile: "fast".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(fast.profile, "fast");
        let unknown = TranslationSettings {
            profile: "turbo".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(unknown.profile, "balanced");
    }

    #[test]
    fn japanese_script_codes() {
        let mut s = SubtitleStyle::default();
        assert_eq!(s.japanese_asr_code(), "ja");
        s.japanese_script = "hiragana".into();
        assert_eq!(s.japanese_asr_code(), "ja-Hira");
        s.japanese_script = "katakana".into();
        assert_eq!(s.japanese_asr_code(), "ja-Kana");
    }
}
