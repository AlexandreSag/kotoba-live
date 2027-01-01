import { describe, expect, it } from "vitest";
import { advanceOverlay, buildSubtitleCss, hexToRgba, needsTranslation, resolveOverlayCue, sampleCue } from "./subtitle";
import type { FontChoice, LiveSnapshot, SubtitleStyle } from "./types";

const FONTS: FontChoice[] = [
  { key: "inter", label: "Inter", cssFamily: "Inter Variable, Inter", assFamily: "Inter" },
  { key: "noto", label: "Noto Sans", cssFamily: "Noto Sans, Noto Sans JP", assFamily: "Noto Sans" },
];

const STYLE: SubtitleStyle = {
  fontFamily: "inter",
  fontSize: 34,
  textColor: "#FFFFFF",
  outlineColor: "#0B0B0F",
  outlineWidth: 2,
  backgroundColor: "#08080B",
  backgroundOpacity: 0.58,
  backgroundPadding: 12,
  backgroundRadius: 14,
  position: "bottom",
  alignment: "center",
  maxWidthPct: 88,
  showOriginal: true,
  showTranslation: true,
  translationSizeRatio: 0.82,
  translationColor: "#FFD9D2",
  translationFirst: false,
  shadow: true,
  japaneseScript: "kanji",
};

function snapshot(patch: Partial<LiveSnapshot> = {}): LiveSnapshot {
  return {
    status: "listening",
    source: "microphone",
    sessionId: "s1",
    language: "en",
    detectedLanguage: null,
    languageConfidence: null,
    targetLanguage: "fr",
    translated: true,
    bilingual: true,
    segments: [],
    partialText: "",
    partialTranslation: null,
    startedAtMs: 0,
    elapsedMs: 0,
    audioSeconds: 0,
    level: 0,
    modelLoading: false,
    pendingTranslations: 0,
    translationError: null,
    rtf: null,
    latencyMs: null,
    error: null,
    ...patch,
  };
}

describe("hexToRgba", () => {
  it("converts 3 and 6 digit hex colors", () => {
    expect(hexToRgba("#fff", 0.5)).toBe("rgba(255, 255, 255, 0.5)");
    expect(hexToRgba("#0B0B0F", 0.58)).toBe("rgba(11, 11, 15, 0.58)");
    expect(hexToRgba("cf4528", 1)).toBe("rgba(207, 69, 40, 1)");
  });

  it("clamps alpha and falls back to white on invalid input", () => {
    expect(hexToRgba("#000000", -2)).toBe("rgba(0, 0, 0, 0)");
    expect(hexToRgba("nope", 0.4)).toBe("rgba(255, 255, 255, 0.4)");
  });
});

describe("buildSubtitleCss", () => {
  it("anchors the stage according to position", () => {
    expect(buildSubtitleCss({ ...STYLE, position: "top" }, FONTS).stage.justifyContent).toBe("flex-start");
    expect(buildSubtitleCss({ ...STYLE, position: "center" }, FONTS).stage.justifyContent).toBe("center");
    expect(buildSubtitleCss({ ...STYLE, position: "bottom" }, FONTS).stage.justifyContent).toBe("flex-end");
  });

  it("applies scale to sizes, padding, radius and outline", () => {
    const scaled = buildSubtitleCss(STYLE, FONTS, 0.5);
    expect(scaled.original.fontSize).toBe(17);
    expect(scaled.translation.fontSize).toBeCloseTo(17 * 0.82);
    expect(scaled.box.padding).toBe("6px 9px");
    expect(scaled.box.borderRadius).toBe(7);
    expect(scaled.original.WebkitTextStrokeWidth).toBe("1px");
  });

  it("aligns the box and resolves fonts", () => {
    const left = buildSubtitleCss({ ...STYLE, alignment: "left", fontFamily: "noto" }, FONTS);
    expect(left.box.alignItems).toBe("flex-start");
    expect(String(left.original.fontFamily)).toContain("Noto Sans");
    expect(left.box.background).toBe("rgba(8, 8, 11, 0.58)");
    expect(left.box.maxWidth).toBe("88%");
  });

  it("disables the text stroke when outline width is zero", () => {
    const css = buildSubtitleCss({ ...STYLE, outlineWidth: 0, shadow: false }, FONTS);
    expect(css.original.WebkitTextStrokeWidth).toBeUndefined();
    expect(css.original.textShadow).toBeUndefined();
  });

  it("clamps out-of-range values safely", () => {
    const css = buildSubtitleCss({ ...STYLE, fontSize: 500, maxWidthPct: 10, translationSizeRatio: 4, backgroundOpacity: 3 }, FONTS);
    expect(css.original.fontSize).toBe(110);
    expect(css.box.maxWidth).toBe("30%");
    expect(css.translation.fontSize).toBe(110);
    expect(css.box.background).toBe("rgba(8, 8, 11, 1)");
  });
});

describe("resolveOverlayCue", () => {
  it("prefers the live partial sentence", () => {
    const cue = resolveOverlayCue(
      snapshot({
        partialText: "Hello wor",
        partialTranslation: "Bonjour le mo",
        segments: [{ id: "a", startMs: 0, endMs: 1000, text: "Previous", translation: "Précédent" }],
      }),
    );
    expect(cue).toEqual({ original: "Hello wor", translation: "Bonjour le mo", active: true, partial: true });
  });

  it("drops partial translations when partialTranslation is missing", () => {
    const cue = resolveOverlayCue(snapshot({ partialText: "Hello", partialTranslation: null }));
    expect(cue.translation).toBeNull();
    expect(cue.active).toBe(true);
  });

  it("falls back to the latest finalized segment", () => {
    const cue = resolveOverlayCue(
      snapshot({
        segments: [
          { id: "a", startMs: 0, endMs: 1000, text: "First", translation: "Premier" },
          { id: "b", startMs: 1000, endMs: 2000, text: "Second", translation: "Deuxième" },
        ],
      }),
    );
    expect(cue).toEqual({ original: "Second", translation: "Deuxième", active: true, partial: false });
  });

  it("hides translations unless bilingual and translated are both enabled", () => {
    const seg = [{ id: "a", startMs: 0, endMs: 1000, text: "Hello", translation: "Bonjour" }];
    expect(resolveOverlayCue(snapshot({ segments: seg, bilingual: false })).translation).toBeNull();
    expect(resolveOverlayCue(snapshot({ segments: seg, translated: false })).translation).toBeNull();
    expect(resolveOverlayCue(snapshot({ segments: seg, bilingual: true, translated: true })).translation).toBe("Bonjour");
  });

  it("returns an inactive cue when nothing has been said", () => {
    const cue = resolveOverlayCue(snapshot());
    expect(cue.active).toBe(false);
    expect(cue.original).toBe("");
  });
});

describe("sampleCue and needsTranslation", () => {
  it("localizes sample translations", () => {
    expect(sampleCue("fr", "en").translation).toBe("Chaque mot compte, ici et maintenant.");
    expect(sampleCue("ja", "en").translation).toBe("すべての言葉に、意味がある。");
    expect(sampleCue("none", "en").translation).toBe("Every word matters, here and now.");
  });

  it("detects when translation is required", () => {
    expect(needsTranslation("fr", "en")).toBe(true);
    expect(needsTranslation("fr", "fr")).toBe(false);
    expect(needsTranslation("ja-Hira", "ja")).toBe(false);
    expect(needsTranslation("auto", "en")).toBe(true);
    expect(needsTranslation("en", "none")).toBe(false);
    expect(needsTranslation("en", "")).toBe(false);
    expect(needsTranslation("zh-Hant", "zh")).toBe(false);
  });
});

describe("overlay prefix commits", () => {
  const initial = advanceOverlay(null, snapshot({ partialText: "もっとめちゃくちゃにする。", partialTranslation: "Encore pire." }));
  const segments = ["もっと", "めちゃくちゃに", "する。"].map((text, i) => ({
    id: String(i), text, startMs: i * 500, endMs: i * 500 + 500, translation: null,
  }));
  const split = advanceOverlay(initial, snapshot({ segments: segments.slice(0, 1) }));

  it("holds the complete bilingual line across clears, suffixes and late fragment translations", () => {
    expect(split.cue).toEqual(initial.cue);
    const suffix = advanceOverlay(split, snapshot({ segments: segments.slice(0, 1), partialText: "めちゃくちゃにする。" }));
    expect(suffix.cue).toEqual(initial.cue);
    const end = advanceOverlay(suffix, snapshot({ segments }));
    expect(end.cue).toEqual({ ...initial.cue, partial: false });
    expect(advanceOverlay(end, snapshot({ segments: segments.map(s => ({ ...s, translation: "fragment" })) })).cue).toEqual(end.cue);
    expect(advanceOverlay(end, snapshot({ segments, partialText: "する。" })).cue.original).toBe("する。");
  });

  it("immediately accepts revisions, a new session or a replacement transcript", () => {
    expect(advanceOverlay(split, snapshot({ ...split.snapshot, partialText: "助けて" })).cue.original).toBe("助けて");
    expect(advanceOverlay(split, snapshot({ ...split.snapshot, sessionId: "new" })).cue.original).toBe("もっと");
    expect(advanceOverlay(split, snapshot({ segments: [segments[1]] })).cue.original).toBe("めちゃくちゃに");
    expect(advanceOverlay(split, snapshot({ ...split.snapshot, bilingual: false })).cue.translation).toBeNull();
  });
});
