import { describe, expect, it } from "vitest";
import { translate } from "../i18n";
import { describeError, normalizeError, requiredAsrPacks, requiredTranslationPacks } from "./errors";

const t = (key: string, vars?: Record<string, string | number>) => translate("en", key, vars);

describe("normalizeError", () => {
  it("keeps structured errors", () => {
    const err = normalizeError({ code: "no_speech", message: "nothing here", detail: { a: 1 } });
    expect(err).toEqual({ code: "no_speech", message: "nothing here", detail: { a: 1 } });
  });

  it("parses stringified JSON errors", () => {
    const err = normalizeError('{"code":"no_media","message":"no audio"}');
    expect(err.code).toBe("no_media");
    expect(err.message).toBe("no audio");
  });

  it("wraps plain errors and strings", () => {
    expect(normalizeError(new Error("boom"))).toMatchObject({ code: "internal", message: "boom" });
    expect(normalizeError("weird")).toMatchObject({ code: "internal", message: "weird" });
    expect(normalizeError(42).code).toBe("internal");
  });
});

describe("describeError", () => {
  it("localizes known codes", () => {
    const d = describeError({ code: "ffmpeg_missing", message: "missing" }, t);
    expect(d.title).toBe("FFmpeg not found");
    expect(d.message).toContain("FFmpeg");
  });

  it("formats missing translation packs", () => {
    const d = describeError(
      { code: "no_translation_route", message: "x", detail: { src: "de", tgt: "ja", missing: ["tr-de-en", "tr-en-ja"] } },
      t,
    );
    expect(d.missingPacks).toEqual(["tr-de-en", "tr-en-ja"]);
    expect(d.message).toContain("tr-de-en, tr-en-ja");
  });

  it("formats missing pack and language details", () => {
    const a = describeError({ code: "model_not_installed", message: "x", detail: { packId: "engine-vad" } }, t);
    expect(a.message).toContain("engine-vad");
    expect(a.packId).toBe("engine-vad");
    const b = describeError({ code: "no_asr_model", message: "x", detail: { language: "fr" } }, t);
    expect(b.message).toContain("fr");
    expect(b.language).toBe("fr");
  });

  it("falls back to the engine message for unknown codes", () => {
    const d = describeError({ code: "brand_new_code", message: "unexpected thing" }, t);
    expect(d.title).toBe("Unexpected error");
    expect(d.message).toBe("unexpected thing");
  });
});

describe("requiredAsrPacks", () => {
  const packs = [
    { id: "engine-vad", category: "engine", languages: [] as string[] },
    { id: "engine-lid", category: "engine", languages: [] as string[] },
    { id: "asr-fr-de", category: "asr", languages: ["fr", "de"] },
    { id: "asr-en-es-it-pt", category: "asr", languages: ["en", "es", "it", "pt"] },
    { id: "asr-ja", category: "asr", languages: ["ja", "ja-Hira", "ja-Kana"] },
  ];

  it("requires VAD plus LID for automatic detection", () => {
    expect(requiredAsrPacks("auto", packs)).toEqual(["engine-vad", "engine-lid"]);
  });

  it("resolves exact variants and base fallbacks", () => {
    expect(requiredAsrPacks("fr", packs)).toEqual(["engine-vad", "asr-fr-de"]);
    expect(requiredAsrPacks("ja-Hira", packs)).toEqual(["engine-vad", "asr-ja"]);
    expect(requiredAsrPacks("es", packs)).toEqual(["engine-vad", "asr-en-es-it-pt"]);
    expect(requiredAsrPacks("de", packs)).toEqual(["engine-vad", "asr-fr-de"]);
  });

  it("returns only the engine when no pack matches", () => {
    expect(requiredAsrPacks("ko", packs)).toEqual(["engine-vad"]);
  });
});

describe("requiredTranslationPacks", () => {
  const packs = [
    { id: "tr-fr-en", category: "translation", sourceLanguage: "fr", targetLanguage: "en" },
    { id: "tr-en-fr", category: "translation", sourceLanguage: "en", targetLanguage: "fr" },
    { id: "tr-en-ja", category: "translation", sourceLanguage: "en", targetLanguage: "ja" },
    { id: "tr-ja-en", category: "translation", sourceLanguage: "ja", targetLanguage: "en" },
    { id: "tr-en-de", category: "translation", sourceLanguage: "en", targetLanguage: "de" },
  ];

  it("returns nothing for disabled or identical targets", () => {
    expect(requiredTranslationPacks("fr", "none", packs)).toEqual([]);
    expect(requiredTranslationPacks("fr", "fr", packs)).toEqual([]);
    expect(requiredTranslationPacks("auto", "en", packs)).toEqual([]);
  });

  it("picks direct packs", () => {
    expect(requiredTranslationPacks("fr", "en", packs)).toEqual(["tr-fr-en"]);
    expect(requiredTranslationPacks("ja-Hira", "en", packs)).toEqual(["tr-ja-en"]);
  });

  it("uses the English pivot when no direct pair exists", () => {
    expect(requiredTranslationPacks("fr", "ja", packs)).toEqual(["tr-fr-en", "tr-en-ja"]);
    expect(requiredTranslationPacks("ja", "de", packs)).toEqual(["tr-ja-en", "tr-en-de"]);
  });

  it("returns an empty list when a pivot leg is missing", () => {
    expect(requiredTranslationPacks("de", "ja", packs)).toEqual([]);
  });
});
