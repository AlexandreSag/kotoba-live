import { baseLanguage } from "./format";
import type { ModelStatus } from "./types";

/** Preferred display order for the quick setup language picker. */
const LANGUAGE_ORDER = ["fr", "en", "ja", "es", "de", "zh", "ru"];

/** Pivot language used when no direct translation pack exists for a pair. */
const PIVOT = "en";

export interface SetupPlan {
  engine: string[];
  asr: string[];
  translation: string[];
  /** Every required pack id, in installation order (engines, speech, translation). */
  all: string[];
}

/** Languages offered by the quick setup, derived from the translation catalogue. */
export function setupLanguages(translationLanguages: string[]): string[] {
  const codes = Array.from(new Set(translationLanguages.map((code) => baseLanguage(code)).filter(Boolean)));
  const ordered = LANGUAGE_ORDER.filter((code) => codes.includes(code));
  const rest = codes.filter((code) => !LANGUAGE_ORDER.includes(code)).sort();
  return [...ordered, ...rest];
}

/** Default language selection: the interface language (when supported) plus English. */
export function defaultSetupSelection(uiLanguage: string, available: string[]): string[] {
  const selected: string[] = [];
  const own = baseLanguage(uiLanguage);
  if (available.includes(own)) selected.push(own);
  if (available.includes(PIVOT) && !selected.includes(PIVOT)) selected.push(PIVOT);
  if (!selected.length && available.length) selected.push(available[0]);
  return selected;
}

/**
 * Compute the packs required for a set of languages:
 * - engine packs (VAD, LID, punctuation),
 * - one speech-recognition pack per language,
 * - direct translation packs for every ordered pair, or both English-pivot legs
 *   (`src → en` and `en → tgt`) when no direct pack exists.
 */
export function planSetup(languages: string[], models: ModelStatus[]): SetupPlan {
  const packs = models.map((model) => model.pack);
  const engine = packs.filter((pack) => pack.category === "engine").map((pack) => pack.id);
  const languagesInScope = Array.from(new Set(languages.map((code) => baseLanguage(code)).filter(Boolean)));

  const add = (list: string[], id: string | undefined) => {
    if (id && !list.includes(id)) list.push(id);
  };

  const asr: string[] = [];
  for (const lang of languagesInScope) {
    const pack = packs.find(
      (candidate) =>
        candidate.category === "asr" &&
        candidate.languages.some((code) => baseLanguage(code) === lang),
    );
    add(asr, pack?.id);
  }

  const direct = (src: string, tgt: string) =>
    packs.find(
      (pack) =>
        pack.category === "translation" &&
        baseLanguage(pack.sourceLanguage) === src &&
        baseLanguage(pack.targetLanguage) === tgt,
    )?.id;

  const translation: string[] = [];
  for (const src of languagesInScope) {
    for (const tgt of languagesInScope) {
      if (src === tgt) continue;
      const pack = direct(src, tgt);
      if (pack) {
        add(translation, pack);
      } else {
        add(translation, direct(src, PIVOT));
        add(translation, direct(PIVOT, tgt));
      }
    }
  }

  return { engine, asr, translation, all: [...engine, ...asr, ...translation] };
}

/** Total download size of a pack in bytes. */
export function packDownloadBytes(model: ModelStatus): number {
  return model.pack.files.reduce((acc, file) => acc + file.sizeBytes, 0);
}
