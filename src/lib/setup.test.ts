import { describe, expect, it } from "vitest";
import { defaultSetupSelection, packDownloadBytes, planSetup, setupLanguages } from "./setup";
import type { ModelCategory, ModelStatus, ModelPack } from "./types";

function pack(
  id: string,
  category: ModelCategory,
  extra: Partial<ModelPack> = {},
): ModelPack {
  return {
    id,
    category,
    name: id,
    description: "",
    languages: [],
    files: [{ url: "https://example.invalid/file", path: "file", gzip: false, sha256: "00", sizeBytes: 1_000_000 }],
    runtimeFiles: [],
    recommended: false,
    license: "",
    homepage: "",
    approxRamMb: 0,
    tags: [],
    ...extra,
  };
}

function status(p: ModelPack): ModelStatus {
  return { pack: p, installed: false, installedBytes: 0, diskBytes: 0, progress: null };
}

const MODELS: ModelStatus[] = [
  pack("engine-vad", "engine"),
  pack("engine-lid", "engine"),
  pack("engine-para", "engine"),
  pack("asr-fr-de", "asr", { languages: ["fr", "de"] }),
  pack("asr-en-es-it-pt", "asr", { languages: ["en", "es", "it", "pt"] }),
  pack("asr-ja", "asr", { languages: ["ja", "ja-Hira", "ja-Kana"] }),
  pack("tr-fr-en", "translation", { sourceLanguage: "fr", targetLanguage: "en" }),
  pack("tr-en-fr", "translation", { sourceLanguage: "en", targetLanguage: "fr" }),
  pack("tr-ja-en", "translation", { sourceLanguage: "ja", targetLanguage: "en" }),
  pack("tr-en-ja", "translation", { sourceLanguage: "en", targetLanguage: "ja", engine: "m2m100" }),
  pack("tr-en-es", "translation", { sourceLanguage: "en", targetLanguage: "es" }),
  pack("tr-es-en", "translation", { sourceLanguage: "es", targetLanguage: "en" }),
  pack("tr-en-de", "translation", { sourceLanguage: "en", targetLanguage: "de" }),
].map(status);

describe("setupLanguages", () => {
  it("orders known languages first and keeps any extra codes", () => {
    expect(setupLanguages(["ru", "en", "ja", "fr", "de", "es", "zh"])).toEqual([
      "fr",
      "en",
      "ja",
      "es",
      "de",
      "zh",
      "ru",
    ]);
    expect(setupLanguages(["zh", "en", "ko", "fr", "ar"])).toEqual(["fr", "en", "zh", "ar", "ko"]);
  });
});

describe("defaultSetupSelection", () => {
  const available = ["fr", "en", "ja", "es", "de", "zh", "ru"];
  it("picks the interface language plus English", () => {
    expect(defaultSetupSelection("fr", available)).toEqual(["fr", "en"]);
    expect(defaultSetupSelection("ja", available)).toEqual(["ja", "en"]);
    expect(defaultSetupSelection("en", available)).toEqual(["en"]);
  });
  it("falls back to English when the interface language is not offered", () => {
    expect(defaultSetupSelection("ko", available)).toEqual(["en"]);
    expect(defaultSetupSelection("fr", [])).toEqual([]);
  });
});

describe("planSetup", () => {
  it("includes engines, speech packs and direct translation packs for fr + en", () => {
    const plan = planSetup(["fr", "en"], MODELS);
    expect(plan.engine).toEqual(["engine-vad", "engine-lid", "engine-para"]);
    expect(plan.asr).toEqual(["asr-fr-de", "asr-en-es-it-pt"]);
    expect(plan.translation).toEqual(["tr-fr-en", "tr-en-fr"]);
    expect(plan.all).toEqual([
      "engine-vad",
      "engine-lid",
      "engine-para",
      "asr-fr-de",
      "asr-en-es-it-pt",
      "tr-fr-en",
      "tr-en-fr",
    ]);
  });

  it("routes fr <-> ja through the English pivot with four translation packs", () => {
    const plan = planSetup(["fr", "ja"], MODELS);
    expect(plan.asr).toEqual(["asr-fr-de", "asr-ja"]);
    expect(plan.translation).toEqual(["tr-fr-en", "tr-en-ja", "tr-ja-en", "tr-en-fr"]);
  });

  it("deduplicates packs when three languages share direct and pivoted pairs", () => {
    const plan = planSetup(["fr", "en", "ja"], MODELS);
    expect(plan.asr).toEqual(["asr-fr-de", "asr-en-es-it-pt", "asr-ja"]);
    expect(plan.translation).toEqual(["tr-fr-en", "tr-en-ja", "tr-en-fr", "tr-ja-en"]);
    expect(new Set(plan.all).size).toBe(plan.all.length);
  });

  it("maps every selected language to an existing speech pack at most once", () => {
    const plan = planSetup(["es", "fr", "de"], MODELS);
    expect(plan.asr).toEqual(["asr-en-es-it-pt", "asr-fr-de"]);
    // es -> de goes through English: tr-es-en + tr-en-de
    expect(plan.translation).toContain("tr-es-en");
    expect(plan.translation).toContain("tr-en-de");
    expect(plan.translation).toContain("tr-fr-en");
    expect(plan.translation).toContain("tr-en-fr");
  });

  it("returns only engines when no language is selected", () => {
    const plan = planSetup([], MODELS);
    expect(plan.engine).toEqual(["engine-vad", "engine-lid", "engine-para"]);
    expect(plan.asr).toEqual([]);
    expect(plan.translation).toEqual([]);
  });

  it("sums file sizes for download accounting", () => {
    const model = status(
      pack("tr-x", "translation", {
        files: [
          { url: "u", path: "a", gzip: false, sha256: "00", sizeBytes: 1_500_000 },
          { url: "u", path: "b", gzip: false, sha256: "00", sizeBytes: 2_250_000 },
        ],
      }),
    );
    expect(packDownloadBytes(model)).toBe(3_750_000);
  });
});
