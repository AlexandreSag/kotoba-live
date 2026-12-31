import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { en, fr, ja, translate } from "./index";

const FR_KEYS = Object.keys(fr).sort();

describe("i18n dictionaries", () => {
  it("has identical key sets in French, English and Japanese", () => {
    expect(Object.keys(en).sort()).toEqual(FR_KEYS);
    expect(Object.keys(ja).sort()).toEqual(FR_KEYS);
  });

  it("has no empty translation", () => {
    for (const [key, value] of [...Object.entries(fr), ...Object.entries(en), ...Object.entries(ja)]) {
      expect(value.trim().length, key).toBeGreaterThan(0);
    }
  });

  it("keeps interpolation placeholders consistent across languages", () => {
    const vars = (text: string) => Array.from(new Set(Array.from(text.matchAll(/\{(\w+)\}/g)).map((m) => m[1]))).sort();
    for (const key of FR_KEYS) {
      const expected = vars((fr as Record<string, string>)[key]);
      expect(vars((en as Record<string, string>)[key]), `en:${key}`).toEqual(expected);
      expect(vars((ja as Record<string, string>)[key]), `ja:${key}`).toEqual(expected);
    }
  });

  it("interpolates variables and falls back to the key when missing", () => {
    expect(translate("en", "live.modelsInstalled", { count: 3 })).toBe("live.modelsInstalled");
    expect(translate("en", "nav.modelsInstalled", { count: 3 })).toBe("3 models installed");
    expect(translate("fr", "live.detected", { language: "Français", confidence: 95 })).toBe("Détecté : Français (95 %)");
    expect(translate("ja", "live.detected", { language: "日本語", confidence: 90 })).toBe("検出：日本語（90%）");
    expect(translate("en", "does.not.exist")).toBe("does.not.exist");
  });

  it("contains every literal key used with t() or translate() in the source", () => {
    const srcRoot = resolve(__dirname, "..");
    const files: string[] = [];
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir)) {
        const full = join(dir, entry);
        if (statSync(full).isDirectory()) walk(full);
        else if (/\.(tsx?|ts)$/.test(entry) && !/\.test\.tsx?$/.test(entry)) files.push(full);
      }
    };
    walk(srcRoot);
    const dict = fr as Record<string, string>;
    const missing: string[] = [];
    for (const file of files) {
      if (file.endsWith("i18n/index.tsx")) continue;
      const text = readFileSync(file, "utf8");
      const patterns = [/\bt\(\s*["']([a-zA-Z0-9_.]+)["']/g, /\btranslate\(\s*["'][a-z]{2}["']\s*,\s*["']([a-zA-Z0-9_.]+)["']/g];
      for (const re of patterns) {
        let m: RegExpExecArray | null;
        while ((m = re.exec(text))) {
          if (!(m[1] in dict)) missing.push(`${m[1]} (${file.slice(srcRoot.length + 1)})`);
        }
      }
    }
    expect(Array.from(new Set(missing))).toEqual([]);
  });

  it("uses singular forms when count is one", () => {
    expect(translate("fr", "editor.segments.count", { count: 1 })).toBe("1 segment");
    expect(translate("en", "editor.segments.count", { count: 1 })).toBe("1 segment");
    expect(translate("ja", "editor.segments.count", { count: 1 })).toBe("1 セグメント");
    expect(translate("fr", "editor.segments.count", { count: 3 })).toBe("3 segments");
    expect(translate("en", "models.card.asrDescription", { count: 1 })).toContain("1 language");
    expect(translate("en", "models.card.asrDescription", { count: 4 })).toContain("4 languages");
  });

  it("uses the same Japanese label for listening states", () => {
    expect(ja["live.listening"]).toBe("聞き取り中");
    expect(ja["overlay.listening"]).toContain("聞き取り中");
  });
});
