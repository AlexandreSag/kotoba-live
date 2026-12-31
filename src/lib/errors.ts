import type { ApiError } from "./types";

export type TranslateFn = (key: string, vars?: Record<string, string | number>) => string;

const KNOWN_CODES = new Set([
  "io",
  "serialization",
  "database",
  "ffmpeg_missing",
  "ffmpeg_failed",
  "no_media",
  "model_not_installed",
  "no_asr_model",
  "no_translation_route",
  "download_failed",
  "checksum_mismatch",
  "cancelled",
  "no_speech",
  "asr_failed",
  "translation_failed",
  "audio_failed",
  "invalid_input",
  "not_found",
  "export_failed",
  "update_unreachable",
  "update_signature",
  "update_failed",
  "update_none",
  "update_busy",
  "internal",
]);

/** Normalize any thrown value (Tauri rejection object, Error, string) into an ApiError. */
export function normalizeError(error: unknown): ApiError {
  if (error && typeof error === "object") {
    const e = error as Partial<ApiError> & { message?: string };
    if (typeof e.code === "string" && typeof e.message === "string") {
      return { code: e.code, message: e.message, detail: (e.detail as Record<string, unknown> | null) ?? null };
    }
    if (typeof e.message === "string") {
      // Tauri may reject with a plain stringified object or Error.
      const parsed = tryParseJson(e.message);
      if (parsed && typeof parsed === "object" && "code" in parsed) return normalizeError(parsed);
      return { code: "internal", message: e.message };
    }
  }
  if (typeof error === "string") {
    const parsed = tryParseJson(error);
    if (parsed && typeof parsed === "object" && "code" in parsed) return normalizeError(parsed);
    return { code: "internal", message: error };
  }
  return { code: "internal", message: String(error) };
}

function tryParseJson(text: string): unknown {
  const trimmed = text.trim();
  if (!trimmed.startsWith("{")) return null;
  try {
    return JSON.parse(trimmed);
  } catch {
    return null;
  }
}

export interface DescribedError {
  code: string;
  title: string;
  message: string;
  missingPacks: string[];
  packId: string | null;
  language: string | null;
}

/** Localize an ApiError using the active dictionary. */
export function describeError(error: unknown, t: TranslateFn): DescribedError {
  const err = normalizeError(error);
  const detail = (err.detail || {}) as Record<string, unknown>;
  const missingPacks = Array.isArray(detail.missing) ? (detail.missing as unknown[]).map(String) : [];
  const packId = typeof detail.packId === "string" ? detail.packId : null;
  const language = typeof detail.language === "string" ? detail.language : null;
  const known = KNOWN_CODES.has(err.code);
  const key = `errors.${known ? err.code : "internal"}`;
  const title = t(`${key}.title`);
  let message: string;
  if (err.code === "no_translation_route") {
    message = missingPacks.length
      ? t("errors.no_translation_route.messagePacks", { packs: missingPacks.join(", ") })
      : t(`${key}.message`);
  } else if (err.code === "model_not_installed" && packId) {
    message = t("errors.model_not_installed.messagePack", { pack: packId });
  } else if (err.code === "no_asr_model" && language) {
    message = t("errors.no_asr_model.messageLanguage", { language });
  } else {
    const localized = t(`${key}.message`);
    // Unknown codes keep the engine's own message; known codes use the localized copy.
    message = known ? (localized === `${key}.message` ? err.message : localized) : err.message || localized;
  }
  if (message === title) message = err.message;
  return { code: err.code, title, message, missingPacks, packId, language };
}

/** All model packs required to transcribe `language` (null/auto = only generic requirements). */
export function requiredAsrPacks(
  language: string,
  packs: { id: string; category: string; languages: string[] }[],
): string[] {
  const base = ["engine-vad"];
  const auto = !language || language === "auto";
  if (auto) {
    base.push("engine-lid");
    return base;
  }
  const key = (s: string) => s.replace(/_/g, "-").toLowerCase();
  const want = key(language);
  const exact = packs.find((p) => p.category === "asr" && p.languages.some((l) => key(l) === want));
  let pack = exact;
  if (!pack && !want.includes("-")) {
    pack = packs.find((p) => p.category === "asr" && p.languages.some((l) => l.split(/[-_]/)[0].toLowerCase() === want));
  }
  if (pack) base.push(pack.id);
  return base;
}

/** Required translation packs for a source → target pair, if the source is known. */
export function requiredTranslationPacks(
  source: string,
  target: string,
  packs: { id: string; category: string; sourceLanguage?: string; targetLanguage?: string }[],
): string[] {
  if (!target || target === "none") return [];
  const auto = !source || source === "auto";
  if (auto) return [];
  const norm = (s: string) => {
    const base = s.split(/[-_]/)[0].toLowerCase();
    return base;
  };
  const src = norm(source);
  const tgt = norm(target);
  if (src === tgt) return [];
  const ids = new Set(packs.filter((p) => p.category === "translation").map((p) => p.id));
  const direct = `tr-${src}-${tgt}`;
  if (ids.has(direct)) return [direct];
  if (src !== "en" && tgt !== "en") {
    const first = `tr-${src}-en`;
    const second = `tr-en-${tgt}`;
    if (ids.has(first) && ids.has(second)) return [first, second];
  }
  return [];
}
