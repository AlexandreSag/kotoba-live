import type { LanguageEntry, UiLanguage } from "./types";

/** Base language of a code: `ja-Hira` → `ja`, `zh-Hant` → `zh`, `sr_latn` → `sr`. */
export function baseLanguage(code: string | null | undefined): string {
  if (!code) return "";
  return code.trim().replace(/_/g, "-").split("-")[0].toLowerCase();
}

export function isJapanese(code: string | null | undefined): boolean {
  return baseLanguage(code) === "ja";
}

/** Localized display name of a language code. */
export function languageName(code: string | null | undefined, locale: UiLanguage, languages: LanguageEntry[]): string {
  if (!code) return "—";
  const key = code.trim().replace(/_/g, "-").toLowerCase();
  const direct = languages.find((l) => l.code.replace(/_/g, "-").toLowerCase() === key);
  if (direct) return direct[locale];
  const base = baseLanguage(code);
  const parent = languages.find((l) => l.code.toLowerCase() === base);
  if (parent) return parent[locale];
  return code.toUpperCase();
}

/** `01:23` or `1:01:23` — compact clock used for timers and durations. */
export function formatClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

/** `00:01.250` — editor timecode with milliseconds. */
export function formatTimecode(ms: number): string {
  const total = Math.max(0, Math.round(ms));
  const m = Math.floor(total / 60000);
  const s = Math.floor((total % 60000) / 1000);
  const milli = total % 1000;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}.${String(milli).padStart(3, "0")}`;
}

/** `01:23.4` — short timecode for lists and active cues. */
export function formatShortTime(ms: number): string {
  const total = Math.max(0, Math.round(ms));
  const m = Math.floor(total / 60000);
  const s = Math.floor((total % 60000) / 1000);
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

/**
 * Parse a user-entered timestamp into milliseconds.
 * Accepts `SS`, `SS.mmm`, `MM:SS`, `MM:SS.mmm`, `HH:MM:SS.mmm` (comma or dot decimals).
 */
export function parseTimestamp(input: string): number | null {
  const raw = input.trim().replace(",", ".");
  if (!raw) return null;
  const parts = raw.split(":");
  if (parts.length > 3) return null;
  const nums = parts.map((p) => Number(p));
  if (nums.some((n) => !Number.isFinite(n) || n < 0)) return null;
  if (parts.length > 1 && parts.slice(1).some((p) => Number(p) >= 60)) return null;
  let seconds = 0;
  for (const n of nums) seconds = seconds * 60 + n;
  return Math.round(seconds * 1000);
}

/** Localized byte size (`12,4 Mo`, `12.4 MB`). */
export function formatBytes(bytes: number, locale: UiLanguage): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 " + (locale === "fr" ? "o" : "B");
  const units =
    locale === "fr"
      ? ["o", "ko", "Mo", "Go", "To"]
      : ["B", "kB", "MB", "GB", "TB"];
  const i = Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1000)));
  const value = bytes / Math.pow(1000, i);
  const digits = value >= 100 || i === 0 ? 0 : value >= 10 ? 1 : 2;
  return `${new Intl.NumberFormat(locale === "ja" ? "ja-JP" : locale === "fr" ? "fr-FR" : "en-US", {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  }).format(value)} ${units[i]}`;
}

export function formatPercent(ratio: number, locale: UiLanguage): string {
  const v = Math.max(0, Math.min(1, ratio));
  return new Intl.NumberFormat(locale === "ja" ? "ja-JP" : locale === "fr" ? "fr-FR" : "en-US", {
    style: "percent",
    maximumFractionDigits: 0,
  }).format(v);
}

export function formatDate(iso: string, locale: UiLanguage): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const tag = locale === "ja" ? "ja-JP" : locale === "fr" ? "fr-FR" : "en-US";
  return new Intl.DateTimeFormat(tag, { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" }).format(date);
}

export function formatRelative(iso: string, locale: UiLanguage): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const diff = date.getTime() - Date.now();
  const abs = Math.abs(diff);
  const tag = locale === "ja" ? "ja-JP" : locale === "fr" ? "fr-FR" : "en-US";
  const rtf = new Intl.RelativeTimeFormat(tag, { numeric: "auto" });
  if (abs < 60_000) return rtf.format(Math.round(diff / 1000), "second");
  if (abs < 3_600_000) return rtf.format(Math.round(diff / 60_000), "minute");
  if (abs < 86_400_000) return rtf.format(Math.round(diff / 3_600_000), "hour");
  if (abs < 30 * 86_400_000) return rtf.format(Math.round(diff / 86_400_000), "day");
  return formatDate(iso, locale);
}

export function isMacPlatform(): boolean {
  if (typeof navigator === "undefined") return false;
  const ua = navigator.userAgent || "";
  const platform = (navigator as Navigator & { userAgentData?: { platform?: string } }).userAgentData?.platform || navigator.platform || "";
  return /mac/i.test(platform) || /Mac OS X/.test(ua);
}

/** Pretty-print an accelerator for the current platform. */
export function formatShortcut(accel: string, mac = isMacPlatform()): string {
  const parts = accel.split("+").map((p) => p.trim()).filter(Boolean);
  if (mac) {
    return parts
      .map((p) => {
        switch (p.toLowerCase()) {
          case "commandorcontrol":
          case "cmdorctrl":
          case "command":
          case "cmd":
          case "super":
          case "meta":
            return "⌘";
          case "control":
          case "ctrl":
            return "⌃";
          case "alt":
          case "option":
            return "⌥";
          case "shift":
            return "⇧";
          case "space":
            return "Espace";
          case "arrowup":
            return "↑";
          case "arrowdown":
            return "↓";
          case "arrowleft":
            return "←";
          case "arrowright":
            return "→";
          default:
            return p.length === 1 ? p.toUpperCase() : p.charAt(0).toUpperCase() + p.slice(1);
        }
      })
      .join("");
  }
  return parts
    .map((p) => {
      switch (p.toLowerCase()) {
        case "commandorcontrol":
        case "cmdorctrl":
        case "command":
        case "cmd":
        case "control":
        case "ctrl":
          return "Ctrl";
        case "super":
        case "meta":
          return "Win";
        case "alt":
        case "option":
          return "Alt";
        case "shift":
          return "Shift";
        case "space":
          return "Espace";
        case "arrowup":
          return "↑";
        case "arrowdown":
          return "↓";
        case "arrowleft":
          return "←";
        case "arrowright":
          return "→";
        default:
          return p.length === 1 ? p.toUpperCase() : p.charAt(0).toUpperCase() + p.slice(1);
      }
    })
    .join("+");
}

/** Build a Tauri accelerator from a keyboard event, or null if only modifiers are pressed. */
export function acceleratorFromEvent(e: KeyboardEvent): string | null {
  const key = e.key;
  if (["Control", "Shift", "Alt", "Meta", "OS", "CapsLock", "Dead"].includes(key)) return null;
  const mods: string[] = [];
  if (e.ctrlKey || e.metaKey) mods.push("CommandOrControl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (mods.length === 0) return null;
  let code: string | null = null;
  if (key === " ") code = "Space";
  else if (key === "ArrowUp") code = "Up";
  else if (key === "ArrowDown") code = "Down";
  else if (key === "ArrowLeft") code = "Left";
  else if (key === "ArrowRight") code = "Right";
  else if (key === "Enter") code = "Enter";
  else if (key === "Escape") return null;
  else if (/^F\d{1,2}$/.test(key)) code = key;
  else if (key.length === 1 && /[a-zA-Z0-9]/.test(key)) code = key.toUpperCase();
  else return null;
  return [...mods, code].join("+");
}

export function uid(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return "id-" + Math.random().toString(36).slice(2) + Date.now().toString(36);
}

export function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function fileStem(path: string): string {
  const name = path.split(/[\\/]/).pop() || path;
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}

export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}
