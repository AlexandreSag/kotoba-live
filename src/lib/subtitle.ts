import type { CSSProperties } from "react";
import { clamp } from "./format";
import type { FontChoice, LiveSnapshot, SubtitleStyle, UiLanguage } from "./types";

const FALLBACK_SANS = `-apple-system, BlinkMacSystemFont, "Segoe UI Variable", "Segoe UI", "Helvetica Neue", Arial, sans-serif`;
const FALLBACK_JP = `"Hiragino Sans", "Hiragino Kaku Gothic ProN", "Yu Gothic UI", "Yu Gothic", "Meiryo", "Noto Sans JP", "Noto Sans CJK JP"`;

/** Convert `#RGB`/`#RRGGBB` to `rgba(r, g, b, a)`. Falls back to white. */
export function hexToRgba(hex: string, alpha: number): string {
  const raw = (hex || "").trim().replace(/^#/, "");
  let r = 255,
    g = 255,
    b = 255;
  if (raw.length === 3 && /^[0-9a-fA-F]{3}$/.test(raw)) {
    r = parseInt(raw[0] + raw[0], 16);
    g = parseInt(raw[1] + raw[1], 16);
    b = parseInt(raw[2] + raw[2], 16);
  } else if (raw.length === 6 && /^[0-9a-fA-F]{6}$/.test(raw)) {
    r = parseInt(raw.slice(0, 2), 16);
    g = parseInt(raw.slice(2, 4), 16);
    b = parseInt(raw.slice(4, 6), 16);
  }
  return `rgba(${r}, ${g}, ${b}, ${clamp(alpha, 0, 1)})`;
}

/** CSS font stack for a curated font key. */
export function fontStack(fontKey: string, fonts: FontChoice[]): string {
  const choice = fonts.find((f) => f.key === fontKey);
  const base = choice ? choice.cssFamily : "Inter Variable, Inter";
  return `${base}, ${FALLBACK_SANS}, ${FALLBACK_JP}`;
}

export interface SubtitleCss {
  stage: CSSProperties;
  box: CSSProperties;
  original: CSSProperties;
  translation: CSSProperties;
}

/**
 * Translate a [`SubtitleStyle`] into CSS for the overlay and the settings preview.
 * Font sizes are logical pixels; `scale` lets the preview zoom without touching the style.
 */
export function buildSubtitleCss(style: SubtitleStyle, fonts: FontChoice[], scale = 1): SubtitleCss {
  const align = style.position === "top" ? "flex-start" : style.position === "center" ? "center" : "flex-end";
  const justify = style.alignment === "left" ? "flex-start" : "center";
  const fontSize = clamp(style.fontSize, 12, 110) * scale;
  const ratio = clamp(style.translationSizeRatio, 0.5, 1);
  const outline = clamp(style.outlineWidth, 0, 8) * scale;
  const padding = clamp(style.backgroundPadding, 0, 40) * scale;
  const radius = clamp(style.backgroundRadius, 0, 40) * scale;
  const withStroke = (color: string): CSSProperties => ({
    color,
    WebkitTextStrokeWidth: outline > 0 ? `${outline}px` : undefined,
    WebkitTextStrokeColor: outline > 0 ? style.outlineColor : undefined,
    paintOrder: "stroke fill",
    textShadow: style.shadow ? `0 ${Math.max(1, 2 * scale)}px ${Math.max(2, 6 * scale)}px rgba(0, 0, 0, 0.55)` : undefined,
  });
  return {
    stage: {
      width: "100%",
      height: "100%",
      display: "flex",
      flexDirection: "column",
      alignItems: "center",
      justifyContent: align,
    },
    box: {
      maxWidth: `${clamp(style.maxWidthPct, 30, 100)}%`,
      width: "fit-content",
      display: "flex",
      flexDirection: "column",
      alignItems: justify === "flex-start" ? "flex-start" : "center",
      justifyContent: "center",
      gap: Math.max(1, 3 * scale),
      padding: `${Math.max(2, padding)}px ${Math.max(4, padding * 1.5)}px`,
      borderRadius: radius,
      background: hexToRgba(style.backgroundColor, clamp(style.backgroundOpacity, 0, 1)),
      textAlign: style.alignment,
    },
    original: {
      fontFamily: fontStack(style.fontFamily, fonts),
      fontSize,
      fontWeight: 650,
      lineHeight: 1.26,
      letterSpacing: "-0.005em",
      ...withStroke(style.textColor),
    },
    translation: {
      fontFamily: fontStack(style.fontFamily, fonts),
      fontSize: fontSize * ratio,
      fontWeight: 560,
      lineHeight: 1.28,
      letterSpacing: "0em",
      ...withStroke(style.translationColor),
    },
  };
}

export interface OverlayCue {
  original: string;
  translation: string | null;
  /** True when real live text is displayed (not the idle preview). */
  active: boolean;
  /** True while the current sentence is still being spoken. */
  partial: boolean;
}

/**
 * Pick what the overlay should display for a live snapshot: the open (partial) sentence if
 * any, otherwise the latest finalized segment. Translations are only exposed when
 * bilingual subtitles are active and a translation is available.
 */
export function resolveOverlayCue(snapshot: LiveSnapshot): OverlayCue {
  const allowTranslation = snapshot.translated && snapshot.bilingual;
  const partial = snapshot.partialText.trim();
  if (partial) {
    return {
      original: partial,
      translation: allowTranslation ? snapshot.partialTranslation?.trim() || null : null,
      active: true,
      partial: true,
    };
  }
  for (let i = snapshot.segments.length - 1; i >= 0; i--) {
    const last = snapshot.segments[i];
    if (!last.text.trim()) continue;
    return {
      original: last.text.trim(),
      translation: allowTranslation ? last.translation?.trim() || null : null,
      active: true,
      partial: false,
    };
  }
  return { original: "", translation: null, active: false, partial: false };
}

const SAMPLE_TRANSLATIONS: Record<string, string> = {
  fr: "Chaque mot compte, ici et maintenant.",
  en: "Every word matters, here and now.",
  ja: "すべての言葉に、意味がある。",
  de: "Jedes Wort zählt, hier und jetzt.",
  es: "Cada palabra cuenta, aquí y ahora.",
  zh: "每一个字，都至关重要。",
  ru: "Каждое слово важно — здесь и сейчас.",
};

/** Sample bilingual cue used by the settings preview and idle overlay. */
export function sampleCue(language: string, uiLanguage: UiLanguage): { original: string; translation: string } {
  const key = language === "none" ? uiLanguage : language;
  return {
    original: "Every word matters, here and now.",
    translation: SAMPLE_TRANSLATIONS[key] || SAMPLE_TRANSLATIONS.en,
  };
}

/** Whether a translation is necessary for a source/target pair. */
export function needsTranslation(source: string | null | undefined, target: string | null | undefined): boolean {
  if (!target || target === "none") return false;
  if (!source || source === "auto") return true;
  const s = source.includes("-") && source.startsWith("ja") ? "ja" : source.includes("-") && source.startsWith("zh") ? "zh" : source.toLowerCase();
  const t = target.includes("-") && target.startsWith("ja") ? "ja" : target.includes("-") && target.startsWith("zh") ? "zh" : target.toLowerCase();
  return s !== t;
}

interface OverlayFrame {
  snapshot: LiveSnapshot;
  cue: OverlayCue;
  splitStart?: number;
}

function spoken(text: string) {
  return text.normalize("NFKC").replace(/[^\p{L}\p{N}]/gu, "");
}

/** TinyASR may freeze a prefix, clear the partial, then emit the same suffix.
 * Keep the whole cue only while the new segments reconstruct what was on screen. */
export function advanceOverlay(previous: OverlayFrame | null, snapshot: LiveSnapshot): OverlayFrame {
  const cue = resolveOverlayCue(snapshot);
  const next = { snapshot, cue };
  if (!previous || !snapshot.sessionId || snapshot.sessionId !== previous.snapshot.sessionId ||
      snapshot.targetLanguage !== previous.snapshot.targetLanguage ||
      (!previous.cue.partial && previous.splitStart === undefined)) return next;

  const old = previous.snapshot.segments;
  const segments = snapshot.segments;
  if (segments.length < old.length || (old.length && segments[old.length - 1].id !== old[old.length - 1].id)) return next;
  const start = previous.splitStart ?? old.length;
  if (start === segments.length) return next;
  const full = spoken(previous.cue.original);
  const parts = segments.slice(start);
  const prefix = spoken(parts.map(s => s.text).join(""));
  if (!prefix || !full.startsWith(prefix)) return next;
  const rest = full.slice(prefix.length);
  if (snapshot.partialText.trim() && (!rest || spoken(snapshot.partialText) !== rest)) return next;

  const bilingual = snapshot.translated && snapshot.bilingual;
  if (!rest && previous.splitStart === undefined) {
    if (parts.length === 1 && bilingual && !cue.translation) cue.translation = previous.cue.translation;
    if (parts.length === 1) return next;
  }
  const translations = parts.map(s => s.translation?.trim());
  if (rest) translations.push(snapshot.partialTranslation?.trim());
  const translation = previous.cue.translation || (translations.every(Boolean) ? translations.join(" ") : null);
  return {
    snapshot, splitStart: start,
    cue: { ...previous.cue, partial: !!rest, translation: bilingual ? translation : null },
  };
}
