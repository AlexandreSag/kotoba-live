import { useMemo } from "react";
import { useApp } from "../state/AppContext";
import { baseLanguage, languageName } from "../lib/format";
import { Select, type SelectOption } from "./ui";

/** Map the presented Japanese choice + script to the exact TinyASR language code. */
export function effectiveAsrLanguage(language: string, script: "kanji" | "hiragana" | "katakana"): string {
  if (!language || language === "auto") return language || "auto";
  if (baseLanguage(language) === "ja") {
    return script === "hiragana" ? "ja-Hira" : script === "katakana" ? "ja-Kana" : "ja";
  }
  return language;
}

/** All base languages from the catalog (variant codes such as ja-Hira are handled separately). */
export function useBaseLanguages() {
  const { languages, locale } = useApp();
  return useMemo(
    () =>
      languages
        .filter((l) => !/[-_]/.test(l.code))
        .map((l) => ({ code: l.code, label: languageName(l.code, locale, languages) }))
        .sort((a, b) => a.label.localeCompare(b.label, locale === "ja" ? "ja" : locale === "fr" ? "fr" : "en")),
    [languages, locale],
  );
}

export function useSpeechOptions(): SelectOption[] {
  const { t } = useApp();
  const base = useBaseLanguages();
  return useMemo(
    () => [
      { value: "auto", label: t("live.language.auto"), note: "Auto" },
      ...base.map((l) => ({ value: l.code, label: l.label, note: l.code.toUpperCase() })),
    ],
    [base, t],
  );
}

export function useTargetOptions(): SelectOption[] {
  const { t, translationLanguages, languages, locale } = useApp();
  return useMemo(() => {
    const list = translationLanguages.length
      ? translationLanguages
      : ["en", "fr", "ja", "es", "de", "zh", "ru"];
    return [
      { value: "none", label: t("live.target.none") },
      ...list.map((code) => ({
        value: baseLanguage(code),
        label: languageName(code, locale, languages),
        note: code.toUpperCase(),
      })),
    ];
  }, [t, translationLanguages, languages, locale]);
}

export function LanguageSelect({
  value,
  onChange,
  includeAuto = false,
  disabled,
  size,
  ariaLabel,
}: {
  value: string;
  onChange: (value: string) => void;
  includeAuto?: boolean;
  disabled?: boolean;
  size?: "sm";
  ariaLabel?: string;
}) {
  const all = useSpeechOptions();
  const options = includeAuto ? all : all.filter((o) => o.value !== "auto");
  const found = options.some((o) => o.value === value);
  return (
    <Select
      value={found ? value : options[0]?.value || ""}
      options={options}
      onChange={onChange}
      disabled={disabled}
      size={size}
      ariaLabel={ariaLabel}
    />
  );
}

export function TargetLanguageSelect({
  value,
  onChange,
  disabled,
  size,
  ariaLabel,
}: {
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  size?: "sm";
  ariaLabel?: string;
}) {
  const options = useTargetOptions();
  const normalized = !value ? "none" : baseLanguage(value);
  return (
    <Select
      value={normalized}
      options={options}
      onChange={onChange}
      disabled={disabled}
      size={size}
      ariaLabel={ariaLabel}
    />
  );
}
