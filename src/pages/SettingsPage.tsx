import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Captions,
  Check,
  CheckCircle2,
  Cpu,
  Download,
  ExternalLink,
  FolderOpen,
  Gauge,
  HardDrive,
  Info,
  Keyboard,
  Languages,
  Monitor,
  MonitorUp,
  Moon,
  Palette,
  Radio,
  RefreshCw,
  RotateCcw,
  Sparkles,
  Sun,
  Trash2,
  Type,
  Zap,
} from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { useApp } from "../state/AppContext";
import { SubtitleStage } from "../components/SubtitleStage";
import { ColorField, ConfirmDialog, Select, Segmented, Slider, Spinner, SwitchRow } from "../components/ui";
import { api } from "../lib/api";
import { describeError, type DescribedError } from "../lib/errors";
import { acceleratorFromEvent, formatBytes, formatClock, formatDate, formatPercent, formatShortcut } from "../lib/format";
import { sampleCue } from "../lib/subtitle";
import type { AppSettings, SubtitleStyle, ThemeMode, UiLanguage, UpdateProgress } from "../lib/types";

const DEFAULT_STYLE: SubtitleStyle = {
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

const DEFAULT_SHORTCUTS = {
  toggleLive: "CommandOrControl+Shift+L",
  toggleOverlay: "CommandOrControl+Shift+O",
  toggleClickThrough: "CommandOrControl+Shift+T",
  toggleMain: "CommandOrControl+Shift+K",
};

const NAV: { id: string; labelKey: string; icon: typeof Palette }[] = [
  { id: "appearance", labelKey: "settings.section.appearance", icon: Palette },
  { id: "subtitles", labelKey: "settings.section.subtitles", icon: Captions },
  { id: "overlay", labelKey: "settings.section.overlay", icon: MonitorUp },
  { id: "live", labelKey: "settings.section.live", icon: Radio },
  { id: "translation", labelKey: "settings.section.translation", icon: Languages },
  { id: "shortcuts", labelKey: "settings.section.shortcuts", icon: Keyboard },
  { id: "storage", labelKey: "settings.section.storage", icon: HardDrive },
  { id: "updates", labelKey: "settings.section.updates", icon: RefreshCw },
  { id: "about", labelKey: "settings.section.about", icon: Info },
];

export function SettingsPage() {
  const app = useApp();
  const {
    t,
    locale,
    settings,
    updateSettings,
    info,
    fonts,
    overlay,
    setOverlayVisible,
    setOverlayClickThrough,
    resetOverlayPosition,
    historyStats,
    refreshHistoryStats,
    toast,
    navigate,
    updateAvailable,
    setUpdateAvailable,
  } = app;

  const [activeSection, setActiveSection] = useState("appearance");
  const [saveState, setSaveState] = useState<"idle" | "saving" | "saved">("idle");
  const [clearHistoryOpen, setClearHistoryOpen] = useState(false);
  const [clearingHistory, setClearingHistory] = useState(false);
  const [updateStatus, setUpdateStatus] = useState<"idle" | "checking" | "uptodate" | "error">("idle");
  const [updateError, setUpdateError] = useState<DescribedError | null>(null);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgress | null>(null);
  const updateInstallingRef = useRef(false);
  const updateUnlistenRef = useRef<(() => void) | null>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const saveTimer = useRef<number | null>(null);

  const touch = useCallback(() => {
    setSaveState("saving");
    if (saveTimer.current) window.clearTimeout(saveTimer.current);
    saveTimer.current = window.setTimeout(() => setSaveState("saved"), 700);
  }, []);

  useEffect(() => {
    return () => {
      if (saveTimer.current) window.clearTimeout(saveTimer.current);
      updateUnlistenRef.current?.();
      updateUnlistenRef.current = null;
    };
  }, []);

  const mutate = useCallback(
    (updater: (prev: AppSettings) => AppSettings) => {
      updateSettings(updater);
      touch();
    },
    [updateSettings, touch],
  );

  const updateStage = updateProgress?.stage ?? null;
  const updateInstalling = updateStage === "downloading" || updateStage === "installing" || updateStage === "restarting";
  const updateBusy = updateStatus === "checking" || updateInstalling;

  const checkUpdates = useCallback(async () => {
    setUpdateStatus("checking");
    setUpdateError(null);
    try {
      const res = await api.updateCheck();
      setUpdateAvailable(res.update);
      setUpdateStatus(res.update ? "idle" : "uptodate");
    } catch (err) {
      setUpdateStatus("error");
      setUpdateError(describeError(err, t));
    }
  }, [setUpdateAvailable, t]);

  const installUpdate = useCallback(async () => {
    if (updateInstallingRef.current) return;
    updateInstallingRef.current = true;
    setUpdateError(null);
    setUpdateStatus("idle");
    setUpdateProgress({ stage: "downloading", downloaded: 0, total: null });
    try {
      const unlisten = await listen<UpdateProgress>("update://progress", (event) => {
        setUpdateProgress(event.payload);
      });
      updateUnlistenRef.current = unlisten;
      await api.updateInstall();
      // The backend restarts the app (or the Windows installer takes over), so this
      // resolves only if the install finished without a restart being needed.
      updateUnlistenRef.current?.();
      updateUnlistenRef.current = null;
      updateInstallingRef.current = false;
      setUpdateProgress(null);
    } catch (err) {
      updateUnlistenRef.current?.();
      updateUnlistenRef.current = null;
      updateInstallingRef.current = false;
      setUpdateProgress(null);
      setUpdateStatus("error");
      setUpdateError(describeError(err, t));
    }
  }, [t]);

  const patchStyle = useCallback(
    (patch: Partial<SubtitleStyle>) => {
      mutate((prev) => ({ ...prev, subtitleStyle: { ...prev.subtitleStyle, ...patch } }));
    },
    [mutate],
  );

  /* ------------------------------------------------------------- scrollspy */
  useEffect(() => {
    const scroller = document.querySelector<HTMLElement>(".app-scroll");
    if (!scroller) return;
    const ids = NAV.map((n) => n.id);
    let raf = 0;
    const compute = () => {
      raf = 0;
      const threshold = scroller.getBoundingClientRect().top + 150;
      let current = ids[0];
      for (const id of ids) {
        const el = document.getElementById(`settings-${id}`);
        if (el && el.getBoundingClientRect().top <= threshold) current = id;
      }
      if (scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 6) {
        current = ids[ids.length - 1];
      }
      setActiveSection(current);
    };
    const onScroll = () => {
      if (!raf) raf = window.requestAnimationFrame(compute);
    };
    scroller.addEventListener("scroll", onScroll, { passive: true });
    compute();
    return () => {
      scroller.removeEventListener("scroll", onScroll);
      if (raf) window.cancelAnimationFrame(raf);
    };
  }, []);

  const goTo = (id: string) => {
    setActiveSection(id);
    const el = document.getElementById(`settings-${id}`);
    el?.scrollIntoView({ behavior: "smooth", block: "start" });
  };

  /* ----------------------------------------------------------- derived data */
  const style = settings.subtitleStyle;
  const gpuBackend = info.translation.gpuBackend || info.gpuBackend;
  const sample = useMemo(() => {
    const target = settings.live.targetLanguage && settings.live.targetLanguage !== "none" ? settings.live.targetLanguage : settings.uiLanguage;
    return sampleCue(target, settings.uiLanguage);
  }, [settings.live.targetLanguage, settings.uiLanguage]);

  const clearCache = async () => {
    try {
      await api.clearTranslationCache();
      toast("success", t("settings.translation.cacheCleared"));
    } catch (err) {
      const desc = describeError(err, t);
      toast("error", `${desc.title} — ${desc.message}`);
    }
  };

  const clearHistory = async () => {
    if (clearingHistory) return;
    setClearingHistory(true);
    try {
      await api.historyClear();
      await refreshHistoryStats();
      setClearHistoryOpen(false);
      toast("success", t("settings.storage.historyCleared"));
    } catch (err) {
      const desc = describeError(err, t);
      toast("error", `${desc.title} — ${desc.message}`);
    } finally {
      setClearingHistory(false);
    }
  };

  const reveal = (path: string) => {
    void api.revealInFolder(path).catch(() => {});
  };

  const fontOptions = fonts.map((f) => ({ value: f.key, label: f.label }));

  return (
    <div className="page">
      <div className="page-header">
        <div className="page-heading">
          <span className="eyebrow">{t("settings.eyebrow")}</span>
          <h1 className="page-title">{t("settings.title")}</h1>
          <p className="page-subtitle">{t("settings.subtitle")}</p>
        </div>
        <div className="page-actions">
          <span
            className="row"
            style={{
              gap: 6,
              fontSize: 12,
              color: saveState === "saving" ? "var(--muted)" : saveState === "saved" ? "var(--success)" : "var(--faint)",
              transition: "color 200ms ease",
            }}
          >
            {saveState === "idle" ? null : (
              <>
                {saveState === "saving" ? <Spinner size={13} /> : <Check size={14} />}
                {saveState === "saving" ? t("settings.autosave.saving") : t("settings.autosave.saved")}
              </>
            )}
          </span>
        </div>
      </div>

      <div className="settings-layout">
        <nav className="settings-nav" aria-label={t("settings.title")}>
          {NAV.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.id}
                type="button"
                className={`settings-nav-item${activeSection === item.id ? " is-active" : ""}`}
                onClick={() => goTo(item.id)}
              >
                <Icon size={16} strokeWidth={1.8} />
                <span>{t(item.labelKey)}</span>
              </button>
            );
          })}
        </nav>

        <div className="settings-content" ref={contentRef}>
          {/* ============================================================ Appearance */}
          <section id="settings-appearance" data-section className="card settings-section">
            <div className="settings-section-head">
              <span className="settings-section-icon">
                <Palette size={17} />
              </span>
              <div>
                <h2 className="settings-section-title">{t("settings.section.appearance")}</h2>
                <p className="settings-section-desc">{t("settings.section.appearanceDesc")}</p>
              </div>
            </div>
            <div className="settings-section-body">
              <div className="field">
                <span className="field-label">{t("settings.theme.label")}</span>
                <div className="theme-cards">
                  {(
                    [
                      { value: "system", label: t("settings.theme.system"), icon: Monitor, cls: "is-system" },
                      { value: "light", label: t("settings.theme.light"), icon: Sun, cls: "is-light" },
                      { value: "dark", label: t("settings.theme.dark"), icon: Moon, cls: "is-dark" },
                    ] as const
                  ).map((opt) => {
                    const Icon = opt.icon;
                    const active = settings.theme === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        className={`theme-card${active ? " is-active" : ""}`}
                        onClick={() => mutate((prev) => ({ ...prev, theme: opt.value as ThemeMode }))}
                        aria-pressed={active}
                      >
                        <div className={`theme-thumb ${opt.cls}`}>
                          <div className="theme-thumb-side" />
                          <div className="theme-thumb-main">
                            <div className="theme-thumb-line" style={{ width: "55%" }} />
                            <div className="theme-thumb-line is-accent" style={{ width: "35%" }} />
                            <div className="theme-thumb-pill" />
                          </div>
                        </div>
                        <span className="theme-card-label">
                          <Icon size={14} />
                          {opt.label}
                          {active ? <Check size={13} style={{ marginLeft: "auto", color: "var(--accent)" }} /> : null}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="field" style={{ marginTop: 18 }}>
                <span className="field-label">{t("settings.uiLanguage.label")}</span>
                <Segmented
                  value={settings.uiLanguage}
                  onChange={(v) => mutate((prev) => ({ ...prev, uiLanguage: v as UiLanguage }))}
                  options={[
                    { value: "fr", label: t("settings.uiLanguage.fr") },
                    { value: "en", label: t("settings.uiLanguage.en") },
                    { value: "ja", label: t("settings.uiLanguage.ja") },
                  ]}
                />
              </div>
            </div>
          </section>

          {/* ============================================================ Subtitles */}
          <section id="settings-subtitles" data-section className="card settings-section">
            <div className="settings-section-head">
              <span className="settings-section-icon">
                <Captions size={17} />
              </span>
              <div>
                <h2 className="settings-section-title">{t("settings.section.subtitles")}</h2>
                <p className="settings-section-desc">{t("settings.section.subtitlesDesc")}</p>
              </div>
            </div>
            <div className="settings-section-body">
              <div className="settings-two-col">
                <div className="style-scroll">
                  <div className="settings-subhead" style={{ display: "flex", alignItems: "center", gap: 6 }}>
                    <Type size={12} />
                    {t("settings.subtitles.group.typography")}
                  </div>
                  <div className="sub-grid">
                    <div className="field">
                      <span className="field-label">{t("settings.subtitles.font")}</span>
                      <Select
                        value={style.fontFamily}
                        options={fontOptions}
                        onChange={(v) => patchStyle({ fontFamily: v })}
                        ariaLabel={t("settings.subtitles.font")}
                      />
                    </div>
                    <div className="field">
                      <span className="field-label">
                        {t("settings.subtitles.textColor")}
                      </span>
                      <ColorField value={style.textColor} onChange={(v) => patchStyle({ textColor: v })} ariaLabel={t("settings.subtitles.textColor")} />
                    </div>
                  </div>
                  <div className="field" style={{ marginTop: 12 }}>
                    <span className="field-label">
                      {t("settings.subtitles.size")} <span className="field-value">{style.fontSize} px</span>
                    </span>
                    <Slider value={style.fontSize} min={18} max={72} step={1} onChange={(v) => patchStyle({ fontSize: v })} ariaLabel={t("settings.subtitles.size")} />
                  </div>
                  <div className="field" style={{ marginTop: 12 }}>
                    <span className="field-label">
                      {t("settings.subtitles.outlineWidth")} <span className="field-value">{style.outlineWidth.toFixed(1)} px</span>
                    </span>
                    <Slider value={style.outlineWidth} min={0} max={6} step={0.5} onChange={(v) => patchStyle({ outlineWidth: v })} ariaLabel={t("settings.subtitles.outlineWidth")} />
                  </div>
                  {style.outlineWidth > 0 ? (
                    <div className="field" style={{ marginTop: 12 }}>
                      <span className="field-label">{t("settings.subtitles.outlineColor")}</span>
                      <ColorField value={style.outlineColor} onChange={(v) => patchStyle({ outlineColor: v })} ariaLabel={t("settings.subtitles.outlineColor")} />
                    </div>
                  ) : null}
                  <div style={{ marginTop: 8 }}>
                    <SwitchRow
                      title={t("settings.subtitles.shadow")}
                      hint={t("settings.subtitles.shadowHint")}
                      checked={style.shadow}
                      onChange={(v) => patchStyle({ shadow: v })}
                    />
                  </div>

                  <div className="settings-subhead" style={{ marginTop: 14 }}>
                    {t("settings.subtitles.group.box")}
                  </div>
                  <div className="color-grid">
                    <div className="field">
                      <span className="field-label">{t("settings.subtitles.bgColor")}</span>
                      <ColorField value={style.backgroundColor} onChange={(v) => patchStyle({ backgroundColor: v })} ariaLabel={t("settings.subtitles.bgColor")} />
                    </div>
                    <div className="field">
                      <span className="field-label">{t("settings.subtitles.bgOpacity")}</span>
                      <Slider
                        value={Math.round(style.backgroundOpacity * 100)}
                        min={0}
                        max={100}
                        step={1}
                        onChange={(v) => patchStyle({ backgroundOpacity: v / 100 })}
                        ariaLabel={t("settings.subtitles.bgOpacity")}
                        display={`${Math.round(style.backgroundOpacity * 100)} %`}
                      />
                    </div>
                  </div>
                  <div className="sub-grid" style={{ marginTop: 12 }}>
                    <div className="field">
                      <span className="field-label">
                        {t("settings.subtitles.bgPadding")} <span className="field-value">{style.backgroundPadding} px</span>
                      </span>
                      <Slider value={style.backgroundPadding} min={0} max={32} step={1} onChange={(v) => patchStyle({ backgroundPadding: v })} ariaLabel={t("settings.subtitles.bgPadding")} />
                    </div>
                    <div className="field">
                      <span className="field-label">
                        {t("settings.subtitles.bgRadius")} <span className="field-value">{style.backgroundRadius} px</span>
                      </span>
                      <Slider value={style.backgroundRadius} min={0} max={32} step={1} onChange={(v) => patchStyle({ backgroundRadius: v })} ariaLabel={t("settings.subtitles.bgRadius")} />
                    </div>
                  </div>
                  <div className="field" style={{ marginTop: 12 }}>
                    <span className="field-label">
                      {t("settings.subtitles.maxWidth")} <span className="field-value">{style.maxWidthPct} %</span>
                    </span>
                    <Slider value={style.maxWidthPct} min={40} max={100} step={2} onChange={(v) => patchStyle({ maxWidthPct: v })} ariaLabel={t("settings.subtitles.maxWidth")} />
                  </div>
                  <div className="sub-grid" style={{ marginTop: 14 }}>
                    <div className="field">
                      <span className="field-label">{t("settings.subtitles.position")}</span>
                      <Segmented
                        block
                        value={style.position}
                        onChange={(v) => patchStyle({ position: v })}
                        options={[
                          { value: "top", label: t("settings.subtitles.pos.top") },
                          { value: "center", label: t("settings.subtitles.pos.center") },
                          { value: "bottom", label: t("settings.subtitles.pos.bottom") },
                        ]}
                        ariaLabel={t("settings.subtitles.position")}
                      />
                    </div>
                    <div className="field">
                      <span className="field-label">{t("settings.subtitles.alignment")}</span>
                      <Segmented
                        block
                        value={style.alignment}
                        onChange={(v) => patchStyle({ alignment: v })}
                        options={[
                          { value: "center", label: t("settings.subtitles.align.center") },
                          { value: "left", label: t("settings.subtitles.align.left") },
                        ]}
                        ariaLabel={t("settings.subtitles.alignment")}
                      />
                    </div>
                  </div>

                  <div className="settings-subhead" style={{ marginTop: 18 }}>
                    {t("settings.subtitles.group.content")}
                  </div>
                  <SwitchRow
                    title={t("settings.subtitles.showOriginal")}
                    checked={style.showOriginal}
                    onChange={(v) => patchStyle({ showOriginal: v })}
                  />
                  <SwitchRow
                    title={t("settings.subtitles.showTranslation")}
                    checked={style.showTranslation}
                    onChange={(v) => patchStyle({ showTranslation: v })}
                  />
                  <SwitchRow
                    title={t("settings.subtitles.translationFirst")}
                    checked={style.translationFirst}
                    onChange={(v) => patchStyle({ translationFirst: v })}
                  />
                  <div className="sub-grid" style={{ marginTop: 10 }}>
                    <div className="field">
                      <span className="field-label">{t("settings.subtitles.translationColor")}</span>
                      <ColorField value={style.translationColor} onChange={(v) => patchStyle({ translationColor: v })} ariaLabel={t("settings.subtitles.translationColor")} />
                    </div>
                    <div className="field">
                      <span className="field-label">
                        {t("settings.subtitles.translationSize")}
                        <span className="field-value">{formatPercent(style.translationSizeRatio, locale)}</span>
                      </span>
                      <Slider
                        value={Math.round(style.translationSizeRatio * 100)}
                        min={55}
                        max={100}
                        step={1}
                        onChange={(v) => patchStyle({ translationSizeRatio: v / 100 })}
                        ariaLabel={t("settings.subtitles.translationSize")}
                      />
                    </div>
                  </div>
                  <div className="field" style={{ marginTop: 14 }}>
                    <span className="field-label">{t("settings.subtitles.japaneseScript")}</span>
                    <Segmented
                      block
                      value={style.japaneseScript}
                      onChange={(v) => patchStyle({ japaneseScript: v })}
                      options={[
                        { value: "kanji", label: t("live.script.kanji") },
                        { value: "hiragana", label: t("live.script.hiragana") },
                        { value: "katakana", label: t("live.script.katakana") },
                      ]}
                      ariaLabel={t("settings.subtitles.japaneseScript")}
                    />
                    <span className="field-hint">{t("settings.subtitles.japaneseHint")}</span>
                  </div>

                  <div style={{ marginTop: 16 }}>
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={() => {
                        patchStyle(DEFAULT_STYLE);
                        touch();
                      }}
                    >
                      <RotateCcw size={13} />
                      {t("settings.subtitles.resetStyle")}
                    </button>
                  </div>
                </div>

                <div className="style-preview-sticky">
                  <div className="card" style={{ padding: 10, background: "var(--surface-2)" }}>
                    <div className="preview-stage">
                      <div className="preview-stage-inner">
                        <SubtitleStage
                          style={style}
                          fonts={fonts}
                          cue={{ original: sample.original, translation: style.showTranslation ? sample.translation : null }}
                          scale={0.56}
                        />
                      </div>
                    </div>
                    <div className="preview-caption" style={{ padding: "8px 4px 2px" }}>
                      <span className="row" style={{ gap: 5 }}>
                        <span className="dot dot-live" />
                        {t("settings.subtitles.previewTitle")}
                      </span>
                      <span>{t("settings.subtitles.previewHint")}</span>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </section>

          {/* ============================================================ Overlay */}
          <section id="settings-overlay" data-section className="card settings-section">
            <div className="settings-section-head">
              <span className="settings-section-icon">
                <MonitorUp size={17} />
              </span>
              <div>
                <h2 className="settings-section-title">{t("settings.section.overlay")}</h2>
                <p className="settings-section-desc">{t("settings.section.overlayDesc")}</p>
              </div>
            </div>
            <div className="settings-section-body">
              <div className="overlay-status-card">
                <span className={`overlay-status-icon${overlay.visible ? " is-on" : ""}`}>
                  <MonitorUp size={17} />
                </span>
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div className="overlay-status-title">{overlay.visible ? t("settings.overlay.visible") : t("settings.overlay.hidden")}</div>
                  <div className="overlay-status-sub">
                    {overlay.clickThrough ? t("overlay.clickThroughHint", { shortcut: formatShortcut(settings.shortcuts.toggleClickThrough) }) : t("settings.overlay.interactiveHint")}
                  </div>
                </div>
                <button type="button" className="btn btn-secondary btn-sm" onClick={() => void resetOverlayPosition()}>
                  <RotateCcw size={13} />
                  {t("settings.overlay.resetPosition")}
                </button>
                <button type="button" className={`btn btn-sm ${overlay.visible ? "btn-secondary" : "btn-primary"}`} onClick={() => void setOverlayVisible(!overlay.visible)}>
                  {overlay.visible ? t("settings.overlay.hide") : t("settings.overlay.show")}
                </button>
              </div>
              <SwitchRow
                title={t("settings.overlay.clickThrough")}
                hint={t("settings.overlay.clickThroughHint", { shortcut: formatShortcut(settings.shortcuts.toggleClickThrough) })}
                checked={overlay.clickThrough}
                onChange={(v) => void setOverlayClickThrough(v)}
              />
              <SwitchRow
                title={t("settings.overlay.autoShow")}
                hint={t("settings.overlay.autoShowHint")}
                checked={settings.overlayAutoShow}
                onChange={(v) => mutate((prev) => ({ ...prev, overlayAutoShow: v }))}
              />
            </div>
          </section>

          {/* ============================================================ Live */}
          <section id="settings-live" data-section className="card settings-section">
            <div className="settings-section-head">
              <span className="settings-section-icon">
                <Radio size={17} />
              </span>
              <div>
                <h2 className="settings-section-title">{t("settings.section.live")}</h2>
                <p className="settings-section-desc">{t("settings.section.liveDesc")}</p>
              </div>
            </div>
            <div className="settings-section-body">
              <div className="field">
                <span className="field-label">
                  {t("settings.live.autoDetect")}
                  <span className="field-value">{t("settings.live.autoDetectValue", { seconds: settings.live.autoDetectSeconds })}</span>
                </span>
                <Slider
                  value={settings.live.autoDetectSeconds}
                  min={2}
                  max={12}
                  step={1}
                  onChange={(v) => mutate((prev) => ({ ...prev, live: { ...prev.live, autoDetectSeconds: v } }))}
                  ariaLabel={t("settings.live.autoDetect")}
                />
              </div>
              <div className="field" style={{ marginTop: 16 }}>
                <span className="field-label">{t("settings.live.beam")}</span>
                <div className="choice-cards">
                  {(
                    [
                      { value: 1, label: t("settings.live.beamFast") },
                      { value: 4, label: t("settings.live.beamBalanced") },
                      { value: 5, label: t("settings.live.beamAccurate") },
                    ] as const
                  ).map((b) => (
                    <button
                      key={b.value}
                      type="button"
                      className={`choice-card${settings.live.beam === b.value ? " is-active" : ""}`}
                      onClick={() => mutate((prev) => ({ ...prev, live: { ...prev.live, beam: b.value } }))}
                    >
                      <span className="choice-title">
                        {settings.live.beam === b.value ? <Check size={13} /> : null}
                        {b.label}
                      </span>
                    </button>
                  ))}
                </div>
              </div>
              <div className="field" style={{ marginTop: 16 }}>
                <span className="field-label">
                  {t("settings.translation.threads")}
                  <span className="field-value">{settings.live.threads === 0 ? t("common.auto") : settings.live.threads}</span>
                </span>
                <Slider
                  value={settings.live.threads}
                  min={0}
                  max={16}
                  step={1}
                  onChange={(v) => mutate((prev) => ({ ...prev, live: { ...prev.live, threads: v } }))}
                  ariaLabel={t("settings.translation.threads")}
                />
              </div>
              <div style={{ marginTop: 12 }}>
                <label className="field">
                  <span className="field-label">{t("settings.live.hotwords")}</span>
                  <input className="input" maxLength={2048} value={settings.live.hotwords ?? ""}
                    onChange={(e) => {
                      const hotwords = e.target.value;
                      mutate((prev) => ({ ...prev, live: { ...prev.live, hotwords } }));
                    }} />
                </label>
                <SwitchRow title={t("settings.live.learn")} hint={t("settings.live.learnHint")}
                  checked={settings.live.learnTerms ?? false}
                  onChange={(learnTerms) => mutate((prev) => ({ ...prev, live: { ...prev.live, learnTerms } }))} />
                <SwitchRow
                  title={t("settings.live.partialTranslation")}
                  hint={t("settings.live.partialTranslationHint")}
                  checked={settings.live.partialTranslation}
                  onChange={(v) => mutate((prev) => ({ ...prev, live: { ...prev.live, partialTranslation: v } }))}
                />
                <SwitchRow
                  title={t("settings.live.diagnostics")}
                  hint={t("settings.live.diagnosticsHint")}
                  checked={settings.showDiagnostics}
                  onChange={(v) => mutate((prev) => ({ ...prev, showDiagnostics: v }))}
                />
              </div>
            </div>
          </section>

          {/* ============================================================ Translation */}
          <section id="settings-translation" data-section className="card settings-section">
            <div className="settings-section-head">
              <span className="settings-section-icon">
                <Languages size={17} />
              </span>
              <div>
                <h2 className="settings-section-title">{t("settings.section.translation")}</h2>
                <p className="settings-section-desc">{t("settings.section.translationDesc")}</p>
              </div>
            </div>
            <div className="settings-section-body">
              <div className="field">
                <span className="field-label">{t("settings.translation.profile")}</span>
                <div className="choice-cards">
                  {(
                    [
                      { value: "fast", label: t("settings.translation.profile.fast"), hint: t("settings.translation.profile.fastHint"), icon: <Zap size={13} /> },
                      { value: "balanced", label: t("settings.translation.profile.balanced"), hint: t("settings.translation.profile.balancedHint"), icon: <Gauge size={13} /> },
                      { value: "quality", label: t("settings.translation.profile.quality"), hint: t("settings.translation.profile.qualityHint"), icon: <Sparkles size={13} /> },
                    ] as const
                  ).map((p) => (
                    <button
                      key={p.value}
                      type="button"
                      className={`choice-card${settings.translation.profile === p.value ? " is-active" : ""}`}
                      onClick={() =>
                        mutate((prev) => ({ ...prev, translation: { ...prev.translation, profile: p.value as "fast" | "balanced" | "quality" } }))
                      }
                    >
                      <span className="choice-title">
                        {settings.translation.profile === p.value ? <Check size={13} /> : p.icon}
                        {p.label}
                      </span>
                      <span className="choice-hint">{p.hint}</span>
                    </button>
                  ))}
                </div>
              </div>
              <div className="field" style={{ marginTop: 16 }}>
                <span className="field-label">{t("settings.translation.device")}</span>
                <div className="choice-cards">
                  {(
                    [
                      { value: "auto", label: t("settings.translation.device.auto"), hint: <Cpu size={13} />, disabled: false },
                      { value: "cpu", label: t("settings.translation.device.cpu"), hint: <Cpu size={13} />, disabled: false },
                      { value: "gpu", label: t("settings.translation.device.gpu"), hint: <CheckCircle2 size={13} />, disabled: !gpuBackend },
                    ] as const
                  ).map((d) => (
                    <button
                      key={d.value}
                      type="button"
                      className={`choice-card${settings.translation.device === d.value ? " is-active" : ""}`}
                      disabled={d.disabled}
                      onClick={() => mutate((prev) => ({ ...prev, translation: { ...prev.translation, device: d.value as "auto" | "cpu" | "gpu" } }))}
                    >
                      <span className="choice-title">
                        {settings.translation.device === d.value ? <Check size={13} /> : null}
                        {d.label}
                      </span>
                    </button>
                  ))}
                </div>
              </div>
              <div className={`callout ${gpuBackend ? "callout-success" : ""}`} style={{ marginTop: 12 }}>
                {gpuBackend ? <CheckCircle2 size={15} /> : <Info size={15} />}
                <div>
                  {gpuBackend
                    ? t("settings.translation.gpuAvailable", { backend: gpuBackend.toUpperCase() })
                    : t("settings.translation.gpuUnavailable")}
                </div>
              </div>

              <div className="field" style={{ marginTop: 16 }}>
                <span className="field-label">
                  {t("settings.translation.threads")}
                  <span className="field-value">{settings.translation.threads === 0 ? t("common.auto") : settings.translation.threads}</span>
                </span>
                <Slider
                  value={settings.translation.threads}
                  min={0}
                  max={16}
                  step={1}
                  onChange={(v) => mutate((prev) => ({ ...prev, translation: { ...prev.translation, threads: v } }))}
                  ariaLabel={t("settings.translation.threads")}
                />
              </div>
              <div style={{ marginTop: 10 }}>
                <SwitchRow
                  title={t("settings.translation.cache")}
                  hint={t("settings.translation.cacheHint")}
                  checked={settings.translation.cacheEnabled}
                  onChange={(v) => mutate((prev) => ({ ...prev, translation: { ...prev.translation, cacheEnabled: v } }))}
                />
              </div>
              <div className="row wrap" style={{ marginTop: 12 }}>
                <button type="button" className="btn btn-secondary btn-sm" onClick={() => void clearCache()}>
                  <Trash2 size={13} />
                  {t("settings.translation.clearCache")}
                </button>
                <span className="chip">
                  {t("settings.translation.runtime")} : {info.translation.runtime || "ONNX Runtime"}
                </span>
                <span className="chip">
                  <Cpu size={12} />
                  {info.translation.cpuThreads || "auto"}
                </span>
              </div>
            </div>
          </section>

          {/* ============================================================ Shortcuts */}
          <section id="settings-shortcuts" data-section className="card settings-section">
            <div className="settings-section-head">
              <span className="settings-section-icon">
                <Keyboard size={17} />
              </span>
              <div>
                <h2 className="settings-section-title">{t("settings.section.shortcuts")}</h2>
                <p className="settings-section-desc">{t("settings.section.shortcutsDesc")}</p>
              </div>
            </div>
            <div className="settings-section-body">
              <div className="shortcut-list">
                {(
                  [
                    { key: "toggleLive", label: t("settings.shortcuts.toggleLive") },
                    { key: "toggleOverlay", label: t("settings.shortcuts.toggleOverlay") },
                    { key: "toggleClickThrough", label: t("settings.shortcuts.toggleClickThrough") },
                    { key: "toggleMain", label: t("settings.shortcuts.toggleMain") },
                  ] as const
                ).map((item) => (
                  <div key={item.key} className="shortcut-row">
                    <span className="shortcut-row-label">{item.label}</span>
                    <ShortcutRecorder
                      value={settings.shortcuts[item.key]}
                      onChange={(accel) => mutate((prev) => ({ ...prev, shortcuts: { ...prev.shortcuts, [item.key]: accel } }))}
                    />
                  </div>
                ))}
              </div>
              <div className="row wrap" style={{ marginTop: 14 }}>
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() => {
                    mutate((prev) => ({ ...prev, shortcuts: { ...DEFAULT_SHORTCUTS } }));
                    toast("info", t("settings.autosave.saved"));
                  }}
                >
                  <RotateCcw size={13} />
                  {t("settings.shortcuts.reset")}
                </button>
                <span className="field-hint">{t("settings.shortcuts.hint")}</span>
              </div>
            </div>
          </section>

          {/* ============================================================ Storage */}
          <section id="settings-storage" data-section className="card settings-section">
            <div className="settings-section-head">
              <span className="settings-section-icon">
                <HardDrive size={17} />
              </span>
              <div>
                <h2 className="settings-section-title">{t("settings.section.storage")}</h2>
                <p className="settings-section-desc">{t("settings.section.storageDesc")}</p>
              </div>
            </div>
            <div className="settings-section-body">
              <div className="storage-rows">
                {(
                  [
                    { label: t("settings.storage.dataDir"), path: info.dataDir },
                    { label: t("settings.storage.modelsDir"), path: info.modelsDir },
                    { label: t("settings.storage.recordingsDir"), path: info.recordingsDir },
                  ] as const
                ).map((row) => (
                  <div key={row.label} className="storage-row">
                    <span className="storage-row-label">{row.label}</span>
                    <span className="path-box" title={row.path}>
                      {row.path}
                    </span>
                    <button type="button" className="btn btn-secondary btn-sm" onClick={() => reveal(row.path)}>
                      <FolderOpen size={13} />
                      {t("settings.storage.open")}
                    </button>
                  </div>
                ))}
              </div>
              <div className="divider" />
              <div className="row wrap">
                <div style={{ flex: 1, minWidth: 200 }}>
                  <div className="switch-row-title">{t("settings.storage.historyCount")}</div>
                  <div className="switch-row-hint">
                    {historyStats.total} · {formatClock(historyStats.totalDurationMs)}
                  </div>
                </div>
                <button
                  type="button"
                  className="btn btn-danger btn-sm"
                  disabled={historyStats.total === 0}
                  onClick={() => setClearHistoryOpen(true)}
                >
                  <Trash2 size={13} />
                  {t("settings.storage.clearHistory")}
                </button>
              </div>
            </div>
          </section>

          {/* ============================================================ Updates */}
          <section id="settings-updates" data-section className="card settings-section">
            <div className="settings-section-head">
              <span className="settings-section-icon">
                <RefreshCw size={17} />
              </span>
              <div>
                <h2 className="settings-section-title">{t("settings.section.updates")}</h2>
                <p className="settings-section-desc">{t("settings.section.updatesDesc")}</p>
              </div>
            </div>
            <div className="settings-section-body">
              <div className="row wrap" style={{ justifyContent: "space-between", gap: 12 }}>
                <div style={{ flex: 1, minWidth: 220 }}>
                  <div className="switch-row-title">{t("settings.updates.current", { version: info.version })}</div>
                  <div className="switch-row-hint">{t("settings.updates.autoNote")}</div>
                </div>
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  disabled={updateBusy}
                  onClick={() => void checkUpdates()}
                >
                  {updateStatus === "checking" ? <Spinner size={13} /> : <RefreshCw size={13} />}
                  {updateStatus === "checking" ? t("settings.updates.checking") : t("settings.updates.check")}
                </button>
              </div>

              {updateStatus === "uptodate" ? (
                <div className="callout callout-success" style={{ marginTop: 14 }}>
                  <CheckCircle2 size={15} />
                  <div>{t("settings.updates.upToDate")}</div>
                </div>
              ) : null}

              {updateError ? (
                <div className="callout callout-danger" style={{ marginTop: 14 }}>
                  <Info size={15} />
                  <div>
                    <div className="callout-title">{updateError.title}</div>
                    <div>{updateError.message}</div>
                  </div>
                </div>
              ) : null}

              {updateAvailable ? (
                <div className="update-card">
                  <div className="update-card-head">
                    <div>
                      <div className="update-card-title">
                        {t("settings.updates.availableTitle", { version: updateAvailable.version })}
                      </div>
                      <div className="switch-row-hint">
                        {t("settings.updates.availableBody", {
                          current: updateAvailable.currentVersion || info.version,
                        })}
                      </div>
                    </div>
                    {updateAvailable.date ? (
                      <span className="update-date">{formatDate(updateAvailable.date, locale)}</span>
                    ) : null}
                  </div>

                  {updateAvailable.notes ? (
                    <div className="update-notes">
                      <div className="info-cell-label">{t("settings.updates.notes")}</div>
                      <div className="update-notes-body">{updateAvailable.notes}</div>
                    </div>
                  ) : null}

                  {updateStage === "downloading" ? (
                    <div className="update-progress">
                      <div className="progress-track">
                        <div
                          className={`progress-fill${updateProgress?.total ? "" : " is-indeterminate"}`}
                          style={updateProgress?.total ? { width: `${Math.min(100, (updateProgress.downloaded / updateProgress.total) * 100)}%` } : undefined}
                        />
                      </div>
                      <div className="progress-caption">
                        {t("settings.updates.downloading", {
                          percent: updateProgress?.total
                            ? formatPercent(updateProgress.downloaded / updateProgress.total, locale)
                            : formatBytes(updateProgress?.downloaded ?? 0, locale),
                        })}
                      </div>
                    </div>
                  ) : null}

                  {updateStage === "installing" || updateStage === "restarting" ? (
                    <div className="callout callout-accent" style={{ marginTop: 12 }}>
                      <Spinner size={14} />
                      <div>{updateStage === "restarting" ? t("settings.updates.restarting") : t("settings.updates.installing")}</div>
                    </div>
                  ) : null}

                  <div className="update-actions">
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={updateInstalling}
                      onClick={() => void installUpdate()}
                    >
                      <Download size={13} />
                      {updateInstalling ? t("settings.updates.installingShort") : t("settings.updates.install")}
                    </button>
                  </div>
                </div>
              ) : null}
            </div>
          </section>

          {/* ============================================================ About */}
          <section id="settings-about" data-section className="card settings-section">
            <div className="settings-section-head">
              <span className="settings-section-icon">
                <Info size={17} />
              </span>
              <div>
                <h2 className="settings-section-title">{t("settings.section.about")}</h2>
                <p className="settings-section-desc">{t("settings.section.aboutDesc")}</p>
              </div>
            </div>
            <div className="settings-section-body">
              <div className="about-grid">
                <div className="about-cell">
                  <div className="info-cell-label">{t("settings.about.version")}</div>
                  <div className="info-cell-value">Kotoba Live {info.version}</div>
                </div>
                <div className="about-cell">
                  <div className="info-cell-label">{t("settings.about.platform")}</div>
                  <div className="info-cell-value">
                    {info.os} · {info.arch}
                  </div>
                </div>
                <div className="about-cell">
                  <div className="info-cell-label">{t("settings.about.engine")}</div>
                  <div className="info-cell-value">{t("settings.about.engineValue")}</div>
                </div>
                <div className="about-cell">
                  <div className="info-cell-label">{t("settings.about.translation")}</div>
                  <div className="info-cell-value">{info.translation.runtime}</div>
                </div>
                <div className="about-cell" style={{ gridColumn: "1 / -1" }}>
                  <div className="info-cell-label">{t("settings.about.ffmpeg")}</div>
                  <div className="info-cell-value">
                    {info.ffmpeg ? info.ffmpeg.version : t("settings.about.ffmpegMissing")}
                  </div>
                </div>
              </div>
              <div className="callout callout-success">
                <CheckCircle2 size={16} />
                <div>{t("settings.about.local")}</div>
              </div>
              <div className="info-cell-label" style={{ marginTop: 16 }}>
                {t("settings.about.creditsTitle")}
              </div>
              <div className="about-credits">{t("settings.about.credits")}</div>
              <div className="about-actions">
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() => void api.openInBrowser("https://github.com/AlexandreSag/kotoba-live").catch(() => {})}
                >
                  <ExternalLink size={13} />
                  {t("settings.about.source")}
                </button>
                {!info.ffmpeg ? (
                  <button type="button" className="btn btn-soft btn-sm" onClick={() => navigate("models")}>
                    <FolderOpen size={13} />
                    {t("models.openFolder")}
                  </button>
                ) : null}
              </div>
              <div className="field-hint" style={{ marginTop: 14 }}>
                {t("settings.about.madeWith")}
              </div>
            </div>
          </section>
        </div>
      </div>

      <ConfirmDialog
        open={clearHistoryOpen}
        title={t("settings.storage.clearHistoryConfirm.title")}
        message={t("settings.storage.clearHistoryConfirm.body", { count: historyStats.total })}
        confirmLabel={t("settings.storage.clearHistory")}
        cancelLabel={t("common.cancel")}
        danger
        busy={clearingHistory}
        onCancel={() => setClearHistoryOpen(false)}
        onConfirm={() => void clearHistory()}
      />
    </div>
  );
}

/* -------------------------------------------------------------------------- */
/* Shortcut recorder                                                          */
/* -------------------------------------------------------------------------- */

function ShortcutRecorder({ value, onChange }: { value: string; onChange: (accel: string) => void }) {
  const { t } = useApp();
  const [recording, setRecording] = useState(false);

  useEffect(() => {
    if (!recording) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setRecording(false);
        return;
      }
      const accel = acceleratorFromEvent(e);
      if (accel) {
        onChange(accel);
        setRecording(false);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [recording, onChange]);

  return (
    <button
      type="button"
      className={`shortcut-recorder${recording ? " is-recording" : ""}`}
      onClick={() => setRecording((r) => !r)}
      onBlur={() => setRecording(false)}
    >
      {recording ? t("settings.shortcuts.recording") : value ? formatShortcut(value) : t("settings.shortcuts.empty")}
    </button>
  );
}
