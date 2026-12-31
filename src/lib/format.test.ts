import { describe, expect, it } from "vitest";
import {
  acceleratorFromEvent,
  baseLanguage,
  clamp,
  fileName,
  fileStem,
  formatBytes,
  formatClock,
  formatPercent,
  formatShortcut,
  formatTimecode,
  languageName,
  parseTimestamp,
} from "./format";
import type { LanguageEntry } from "./types";

const LANGS: LanguageEntry[] = [
  { code: "fr", en: "French", fr: "Français", ja: "フランス語", native: "Français", rtl: false },
  { code: "ja", en: "Japanese", fr: "Japonais", ja: "日本語", native: "日本語", rtl: false },
  { code: "ja-Hira", en: "Japanese (Hiragana)", fr: "Japonais (hiragana)", ja: "日本語（ひらがな）", native: "日本語", rtl: false },
  { code: "zh-Hant", en: "Chinese (Traditional)", fr: "Chinois (traditionnel)", ja: "中国語（繁体字）", native: "中文", rtl: false },
];

describe("baseLanguage", () => {
  it("extracts the base code from variants", () => {
    expect(baseLanguage("ja-Hira")).toBe("ja");
    expect(baseLanguage("zh-Hant")).toBe("zh");
    expect(baseLanguage("sr_latn")).toBe("sr");
    expect(baseLanguage("ar-EG")).toBe("ar");
    expect(baseLanguage("FR")).toBe("fr");
  });

  it("handles empty and nullish values", () => {
    expect(baseLanguage("")).toBe("");
    expect(baseLanguage(null)).toBe("");
    expect(baseLanguage(undefined)).toBe("");
    expect(baseLanguage("  en  ")).toBe("en");
  });
});

describe("formatClock / formatTimecode", () => {
  it("formats clocks and rolls hours", () => {
    expect(formatClock(0)).toBe("00:00");
    expect(formatClock(65_000)).toBe("01:05");
    expect(formatClock(3_600_000 + 61_000)).toBe("1:01:01");
    expect(formatClock(-500)).toBe("00:00");
  });

  it("formats timecodes with milliseconds", () => {
    expect(formatTimecode(0)).toBe("00:00.000");
    expect(formatTimecode(61_234)).toBe("01:01.234");
    expect(formatTimecode(5_999.6)).toBe("00:06.000");
  });
});

describe("parseTimestamp", () => {
  it("parses MM:SS.mmm and related shapes", () => {
    expect(parseTimestamp("00:01.250")).toBe(1250);
    expect(parseTimestamp("01:02")).toBe(62_000);
    expect(parseTimestamp("1:02:03.5")).toBe(3_723_500);
    expect(parseTimestamp("12,5")).toBe(12_500);
    expect(parseTimestamp(" 90 ")).toBe(90_000);
  });

  it("rejects invalid inputs", () => {
    expect(parseTimestamp("")).toBeNull();
    expect(parseTimestamp("abc")).toBeNull();
    expect(parseTimestamp("01:60")).toBeNull();
    expect(parseTimestamp("1:2:3:4")).toBeNull();
    expect(parseTimestamp("-1:00")).toBeNull();
  });
});

describe("sizes, percentages and display names", () => {
  it("formats bytes using locale units", () => {
    expect(formatBytes(0, "en")).toBe("0 B");
    expect(formatBytes(999, "en")).toBe("999 B");
    expect(formatBytes(1500, "en")).toBe("1.50 kB");
    expect(formatBytes(1_500_000, "fr")).toContain("Mo");
    expect(formatBytes(2_500_000_000, "ja")).toContain("GB");
  });

  it("formats percents", () => {
    expect(formatPercent(0.5, "en")).toBe("50%");
    expect(formatPercent(1.5, "en")).toBe("100%");
    expect(formatPercent(-1, "en")).toBe("0%");
  });

  it("resolves localized language names with variant fallback", () => {
    expect(languageName("fr", "ja", LANGS)).toBe("フランス語");
    expect(languageName("ja-Kana", "en", LANGS)).toBe("Japanese");
    expect(languageName("zh-Hant", "fr", LANGS)).toBe("Chinois (traditionnel)");
    expect(languageName("xx", "en", LANGS)).toBe("XX");
    expect(languageName(null, "en", LANGS)).toBe("—");
  });

  it("extracts file stems and names", () => {
    expect(fileStem("/tmp/video.demo.mp4")).toBe("video.demo");
    expect(fileName("C:\\media\\clip.wav")).toBe("clip.wav");
    expect(fileStem("noext")).toBe("noext");
    expect(clamp(5, 0, 3)).toBe(3);
  });
});

describe("shortcut formatting", () => {
  it("renders accelerators for Windows and macOS", () => {
    expect(formatShortcut("CommandOrControl+Shift+L", false)).toBe("Ctrl+Shift+L");
    expect(formatShortcut("CommandOrControl+Shift+L", true)).toBe("⌘⇧L");
    expect(formatShortcut("Alt+Space", false)).toBe("Alt+Espace");
  });

  it("builds accelerators from keyboard events", () => {
    const ev = (init: Partial<KeyboardEvent>) => init as KeyboardEvent;
    expect(acceleratorFromEvent(ev({ key: "l", ctrlKey: true, shiftKey: true }))).toBe("CommandOrControl+Shift+L");
    expect(acceleratorFromEvent(ev({ key: "k", metaKey: true, altKey: true }))).toBe("CommandOrControl+Alt+K");
    expect(acceleratorFromEvent(ev({ key: "F9", ctrlKey: true }))).toBe("CommandOrControl+F9");
    expect(acceleratorFromEvent(ev({ key: " ", altKey: true }))).toBe("Alt+Space");
    expect(acceleratorFromEvent(ev({ key: "Shift", shiftKey: true }))).toBeNull();
    expect(acceleratorFromEvent(ev({ key: "l" }))).toBeNull();
    expect(acceleratorFromEvent(ev({ key: "Escape", ctrlKey: true }))).toBeNull();
  });
});
