import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  AudioLines,
  CheckCircle2,
  LoaderCircle,
  Mic,
  Monitor,
  MonitorUp,
  MousePointerClick,
  RotateCcw,
  Settings2,
  Square,
} from "lucide-react";
import { useApp } from "../state/AppContext";
import { LanguageSelect, TargetLanguageSelect, effectiveAsrLanguage } from "../components/LanguageSelect";
import { RequirementList } from "../components/RequirementList";
import { LevelMeter } from "../components/LevelMeter";
import { Segmented, Select, SwitchRow } from "../components/ui";
import { describeError, requiredAsrPacks, requiredTranslationPacks, type DescribedError } from "../lib/errors";
import { baseLanguage, formatClock, formatShortcut, languageName } from "../lib/format";
import type { LanguageEntry, LiveLevel, LiveStartRequest, Segment, Transcript, UiLanguage } from "../lib/types";

interface Tick {
  elapsedMs: number;
  audioSeconds: number;
}

export function LivePage() {
  const app = useApp();
  const {
    t,
    locale,
    settings,
    updateSettings,
    saveSettingsNow,
    models,
    devices,
    live,
    overlay,
    setOverlayVisible,
    setOverlayClickThrough,
    resetOverlayPosition,
    startLive,
    stopLive,
    navigate,
    refreshDevices,
    openInEditor,
    info,
    languages,
  } = app;

  const liveSettings = settings.live;
  const style = settings.subtitleStyle;
  const [busyStart, setBusyStart] = useState(false);
  const [startError, setStartError] = useState<DescribedError | null>(null);
  const [finished, setFinished] = useState<Transcript | null>(null);
  const [tick, setTick] = useState<Tick>({ elapsedMs: 0, audioSeconds: 0 });
  const listRef = useRef<HTMLDivElement>(null);
  const stickRef = useRef(true);

  const status = live.status;
  const isRunning = status === "starting" || status === "detectingLanguage" || status === "listening" || status === "stopping";
  const isListening = status === "listening";
  const isStopping = status === "stopping";
  const isDetecting = status === "detectingLanguage";

  const source = liveSettings.source;
  const language = liveSettings.language || "auto";
  const isAuto = language === "auto";
  const baseLang = isAuto ? "auto" : baseLanguage(language);
  const showScript = baseLang === "ja";
  const target = liveSettings.targetLanguage || "none";

  /* ------------------------------------------------------------- lifecycle */
  useEffect(() => {
    void refreshDevices();
  }, [refreshDevices]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    listen<Transcript>("live://finished", (e) => {
      if (!disposed) setFinished(e.payload);
    })
      .then((un) => {
        if (disposed) un();
        else unlisten = un;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    let lastUpdate = 0;
    listen<LiveLevel>("live://level", (e) => {
      const now = performance.now();
      if (now - lastUpdate < 160) return;
      lastUpdate = now;
      setTick({ elapsedMs: e.payload.elapsedMs, audioSeconds: e.payload.audioSeconds });
    })
      .then((un) => {
        if (disposed) un();
        else unlisten = un;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    if (live.status === "idle" && finished) {
      // keep the finished panel visible until dismissed
    }
  }, [live.status, finished]);

  // Auto-scroll transcript when new content arrives.
  useEffect(() => {
    if (!isRunning) return;
    const el = listRef.current;
    if (el && stickRef.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [live.segments.length, live.partialText, live.partialTranslation, isRunning]);

  const onListScroll = useCallback(() => {
    const el = listRef.current;
    if (!el) return;
    stickRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 90;
  }, []);

  /* ------------------------------------------------------------- options */
  const sourceDevices = source === "microphone" ? devices.microphones : devices.system;
  const deviceOptions = useMemo(() => {
    const opts = [{ value: "", label: t("live.device.default") }];
    for (const d of sourceDevices) {
      opts.push({ value: d.id, label: d.isDefault ? `${d.name} · ${t("common.auto")}` : d.name });
    }
    return opts;
  }, [sourceDevices, t]);

  const deviceValue = liveSettings.inputDevice && deviceOptions.some((o) => o.value === liveSettings.inputDevice) ? liveSettings.inputDevice : "";

  const packList = useMemo(
    () =>
      models.map((m) => ({
        id: m.pack.id,
        category: m.pack.category,
        languages: m.pack.languages,
        sourceLanguage: m.pack.sourceLanguage,
        targetLanguage: m.pack.targetLanguage,
      })),
    [models],
  );

  const requiredPacks = useMemo(() => {
    const packs: string[] = [];
    const asrLang = language === "auto" ? "auto" : baseLanguage(effectiveAsrLanguage(language, style.japaneseScript));
    packs.push(...requiredAsrPacks(asrLang, packList));
    if (!isAuto && target !== "none") {
      packs.push(...requiredTranslationPacks(asrLang, baseLanguage(target), packList));
    }
    return Array.from(new Set(packs));
  }, [language, isAuto, target, packList, style.japaneseScript]);

  const installedIds = useMemo(() => new Set(models.filter((m) => m.installed).map((m) => m.pack.id)), [models]);
  const missingRequired = requiredPacks.filter((id) => !installedIds.has(id));
  // Auto-detection can only pick a language whose speech model is installed.
  const installedAsrLanguages = useMemo(() => {
    const codes: string[] = [];
    for (const m of models) {
      if (!m.installed || m.pack.category !== "asr") continue;
      for (const code of m.pack.languages) {
        const base = baseLanguage(code);
        if (base && !codes.includes(base)) codes.push(base);
      }
    }
    return codes.map((code) => languageName(code, locale, languages));
  }, [models, locale, languages]);

  const updateLive = (patch: Partial<typeof liveSettings>) => {
    updateSettings((prev) => ({ ...prev, live: { ...prev.live, ...patch } }));
  };

  const handleStart = async () => {
    setStartError(null);
    setFinished(null);
    setTick({ elapsedMs: 0, audioSeconds: 0 });
    stickRef.current = true;
    setBusyStart(true);
    try {
      // Ensure the Japanese script preference is persisted before the worker reads it.
      await saveSettingsNow((s) => s);
      const req: LiveStartRequest = {
        source,
        device: deviceValue || null,
        language: language === "auto" ? "auto" : effectiveAsrLanguage(language, style.japaneseScript),
        targetLanguage: target,
        bilingual: liveSettings.bilingual,
        partialTranslation: liveSettings.partialTranslation,
        beam: liveSettings.beam,
        threads: liveSettings.threads,
      };
      await startLive(req);
    } catch (err) {
      setStartError(describeError(err, t));
    } finally {
      setBusyStart(false);
    }
  };

  const handleStop = async () => {
    try {
      await stopLive();
    } catch (err) {
      setStartError(describeError(err, t));
    }
  };

  const elapsedMs = isRunning ? tick.elapsedMs || live.elapsedMs : live.elapsedMs;
  const detectedLabel = live.detectedLanguage
    ? languageName(baseLanguage(live.detectedLanguage), locale, languages) +
      (live.languageConfidence != null ? ` ${(live.languageConfidence * 100).toFixed(0)}%` : "")
    : live.language && live.language !== "auto" && isRunning
      ? languageName(baseLanguage(live.language), locale, languages)
      : null;

  const statusLabel = t(`live.status.${status}`);
  const showDetectedInfo = Boolean(detectedLabel) && (isRunning || status === "idle");

  const canStart = !isRunning && !busyStart && missingRequired.length === 0;
  const startDisabledReason =
    missingRequired.length > 0 ? t("live.requirements.missing") : undefined;

  return (
    <div className="page">
      <div className="page-header">
        <div className="page-heading">
          <span className="eyebrow">{t("live.eyebrow")}</span>
          <h1 className="page-title">{t("live.title")}</h1>
          <p className="page-subtitle">{t("live.subtitle")}</p>
        </div>
      </div>

      <div className="live-grid">
        {/* ------------------------------------------------------- console */}
        <section className="card card-pad console" aria-label={t("live.source.label")}>
          <div className="console-block">
            <div className="console-label">{t("live.source.label")}</div>
            <Segmented
              block
              value={source}
              onChange={(v) => {
                if (v === source) return;
                updateLive({ source: v, inputDevice: null });
                void refreshDevices();
              }}
              options={[
                { value: "microphone", label: t("live.source.microphone"), icon: <Mic size={15} />, disabled: isRunning },
                { value: "system", label: t("live.source.system"), icon: <Monitor size={15} />, disabled: isRunning },
              ]}
            />
          </div>

          <div className="console-block">
            <div className="console-label">
              <span>{t("live.device.label")}</span>
              <button
                type="button"
                className="btn-icon btn-sm"
                style={{ width: 22, height: 22 }}
                title={t("live.device.label")}
                onClick={() => void refreshDevices()}
                disabled={isRunning}
              >
                <RotateCcw size={12} />
              </button>
            </div>
            <Select
              value={deviceValue}
              options={deviceOptions}
              onChange={(v) => updateLive({ inputDevice: v || null })}
              disabled={isRunning}
              ariaLabel={t("live.device.label")}
            />
            {sourceDevices.length === 0 ? (
              <div className="field-hint" style={{ display: "flex", gap: 6, alignItems: "flex-start" }}>
                <AlertTriangle size={13} style={{ flexShrink: 0, marginTop: 2, color: "var(--warning)" }} />
                <span>{t("live.device.noneHint")}</span>
              </div>
            ) : null}
          </div>

          <div className="console-row">
            <div className="console-block">
              <div className="console-label">{t("live.language.label")}</div>
              <LanguageSelect
                value={isAuto ? "auto" : baseLang}
                onChange={(v) => updateLive({ language: v })}
                includeAuto
                disabled={isRunning}
                ariaLabel={t("live.language.label")}
              />
            </div>
            <div className="console-block">
              <div className="console-label">{t("live.target.label")}</div>
              <TargetLanguageSelect
                value={target}
                onChange={(v) => updateLive({ targetLanguage: v })}
                disabled={isRunning}
                ariaLabel={t("live.target.label")}
              />
            </div>
          </div>

          {showScript ? (
            <div className="console-block">
              <div className="console-label">{t("live.script.label")}</div>
              <Segmented
                block
                size="sm"
                value={style.japaneseScript}
                onChange={(v) =>
                  updateSettings((prev) => ({
                    ...prev,
                    subtitleStyle: { ...prev.subtitleStyle, japaneseScript: v },
                  }))
                }
                options={[
                  { value: "kanji", label: t("live.script.kanji") },
                  { value: "hiragana", label: t("live.script.hiragana") },
                  { value: "katakana", label: t("live.script.katakana") },
                ]}
                ariaLabel={t("live.script.label")}
              />
            </div>
          ) : isAuto ? (
            <div className="field-hint" style={{ display: "flex", gap: 6, alignItems: "flex-start" }}>
              <Settings2 size={13} style={{ flexShrink: 0, marginTop: 2 }} />
              <span>
                {t("live.language.autoHint", { seconds: liveSettings.autoDetectSeconds })}
                {` · ${t("live.language.autoInstalled")} : ${
                  installedAsrLanguages.length > 0 ? installedAsrLanguages.join(", ") : "—"
                }`}
                {` · ${t("live.script.label")} : ${t(`live.script.${style.japaneseScript}`)}`}
              </span>
            </div>
          ) : null}

          <div className="console-divider" />

          <div>
            <SwitchRow
              title={t("live.bilingual.label")}
              hint={t("live.bilingual.hint")}
              checked={liveSettings.bilingual}
              onChange={(v) => updateLive({ bilingual: v })}
              disabled={isRunning || target === "none"}
            />
            <SwitchRow
              title={t("live.partialTranslation.label")}
              hint={t("live.partialTranslation.hint")}
              checked={liveSettings.partialTranslation}
              onChange={(v) => updateLive({ partialTranslation: v })}
              disabled={isRunning || target === "none"}
            />
          </div>

          {live.status === "error" && live.error ? (
            <div className="callout callout-danger">
              <AlertTriangle size={15} />
              <div>
                <div className="callout-title">{t("live.error.title")}</div>
                <div>{localizeLiveError(live.error, t, locale, languages)}</div>
              </div>
            </div>
          ) : null}

          {startError ? (
            <div className="callout callout-danger">
              <AlertTriangle size={15} />
              <div>
                <div className="callout-title">{startError.title}</div>
                <div>{startError.message}</div>
              </div>
            </div>
          ) : null}

          {missingRequired.length > 0 ? (
            <div className="callout callout-accent" style={{ flexDirection: "column", gap: 8 }}>
              <div style={{ display: "flex", gap: 9 }}>
                <AlertTriangle size={15} style={{ flexShrink: 0, marginTop: 2 }} />
                <span>{t("live.requirements.missing")}</span>
              </div>
              <div className="req-list">
                {requiredPacks.map((id) => {
                  const ok = installedIds.has(id);
                  return (
                    <div key={id} className={`req-item ${ok ? "is-ok" : "is-missing"}`}>
                      {ok ? <CheckCircle2 size={14} /> : <AlertTriangle size={14} />}
                      <span className="req-name">{app.modelLabel(id)}</span>
                      <code>{id}</code>
                    </div>
                  );
                })}
              </div>
              {isAuto && target !== "none" ? (
                <div style={{ fontSize: 11.8, opacity: 0.85 }}>{t("live.requirements.translationNote")}</div>
              ) : null}
              <div>
                <button type="button" className="btn btn-soft btn-sm" onClick={() => navigate("models")}>
                  {t("live.requirements.manage")}
                </button>
              </div>
            </div>
          ) : null}

          {isRunning || live.status === "error" || live.elapsedMs > 0 ? (
            <div className="console-status">
              <div>
                <div className="status-timer-label">{t("live.timer")}</div>
                <div className="status-timer">{formatClock(isRunning ? elapsedMs : live.elapsedMs)}</div>
              </div>
              <LevelMeter active={isListening || isStopping} />
              <div className="status-state">
                <span className={`status-pill ${isListening ? "is-live" : status === "error" ? "is-error" : ""}`}>
                  {isListening ? <span className="dot dot-live" /> : isDetecting || status === "starting" ? <LoaderCircle size={12} className="spin" /> : null}
                  {statusLabel}
                </span>
                {showDetectedInfo ? <span className="status-detected">{t("live.detectedShort", { language: detectedLabel || "" })}</span> : null}
              </div>
            </div>
          ) : null}

          {settings.showDiagnostics && isRunning && (live.rtf != null || live.latencyMs != null) ? (
            <div className="row wrap" style={{ gap: 6 }}>
              {live.rtf != null ? (
                <span className="badge badge-outline">
                  {t("live.rtf")} {live.rtf.toFixed(2)}×
                </span>
              ) : null}
              {live.latencyMs != null ? (
                <span className="badge badge-outline">
                  {t("live.latency")} {Math.round(live.latencyMs)} ms
                </span>
              ) : null}
            </div>
          ) : null}

          <button
            type="button"
            className={`btn live-toggle ${isRunning ? "is-stop" : "btn-primary"}`}
            disabled={isRunning ? isStopping || status === "starting" : !canStart}
            title={!isRunning ? startDisabledReason : undefined}
            onClick={() => (isRunning ? void handleStop() : void handleStart())}
          >
            <span className="live-toggle-icon">
              {busyStart || status === "starting" || isStopping ? (
                <LoaderCircle size={18} className="spin" />
              ) : isRunning ? (
                <Square size={15} fill="currentColor" />
              ) : (
                <AudioLines size={19} />
              )}
            </span>
            {isStopping
              ? t("live.stopping")
              : status === "starting" || busyStart
                ? t("live.starting")
                : isDetecting
                  ? t("live.detecting")
                  : isRunning
                    ? t("live.stop")
                    : t("live.start")}
          </button>
          {!isRunning ? (
            <div className="row" style={{ justifyContent: "center", marginTop: -4, gap: 6, fontSize: 11.5, color: "var(--muted)" }}>
              <span>{t("live.empty.shortcut", { shortcut: formatShortcut(settings.shortcuts.toggleLive) })}</span>
            </div>
          ) : null}
        </section>

        {/* ---------------------------------------------------- transcript */}
        <section className="card transcript-card" aria-label={t("live.transcript.title")}>
          <div className="transcript-head">
            <div className="transcript-head-title">
              <span>{t("live.transcript.title")}</span>
              <span className="count">{t("live.transcript.count", { count: live.segments.length })}</span>
            </div>
            <div className="transcript-head-tools">
              {live.pendingTranslations > 0 ? (
                <span className="badge badge-accent">
                  <LoaderCircle size={11} className="spin" />
                  {t("common.translation")}
                </span>
              ) : null}
              {isListening ? (
                <span className="badge badge-accent">
                  <span className="dot dot-live" />
                  {t("live.status.listening")}
                </span>
              ) : isDetecting ? (
                <span className="badge badge-warning">
                  <LoaderCircle size={11} className="spin" />
                  {t("live.status.detectingLanguage")}
                </span>
              ) : status === "idle" ? (
                <span className="badge badge-outline">{t("live.status.idle")}</span>
              ) : null}
            </div>
          </div>

          {live.translationError ? (
            <div className="translation-error-strip">
              <AlertTriangle size={14} />
              <span style={{ flex: 1 }}>{t("live.controls.translationError")}</span>
              <button type="button" className="btn btn-sm btn-ghost" onClick={() => navigate("models")}>
                {t("live.controls.manageModels")}
              </button>
            </div>
          ) : null}

          <div className="transcript-list" ref={listRef} onScroll={onListScroll}>
            {live.segments.length === 0 && !live.partialText ? (
              live.status === "error" && live.error ? (
                <div className="error-panel">
                  <div className="error-icon">
                    <AlertTriangle size={24} />
                  </div>
                  <div className="error-title">{t("live.error.title")}</div>
                  <div className="error-message">{localizeLiveError(live.error, t, locale, languages)}</div>
                  <div className="error-actions">
                    <button type="button" className="btn btn-primary" onClick={() => void handleStart()} disabled={!canStart}>
                      {t("live.error.dismiss")}
                    </button>
                    <button type="button" className="btn btn-secondary" onClick={() => navigate("models")}>
                      {t("live.controls.manageModels")}
                    </button>
                  </div>
                </div>
              ) : isDetecting ? (
                <div className="transcript-empty">
                  <div className="live-orb">
                    <LoaderCircle size={28} className="spin" />
                  </div>
                  <div className="transcript-empty-title">{t("live.detecting")}</div>
                  <div className="transcript-empty-body">{t("live.detectingHint")}</div>
                </div>
              ) : (
                <div className="transcript-empty">
                  <div className="live-orb">
                    <Mic size={26} strokeWidth={1.7} />
                  </div>
                  <div className="transcript-empty-title">{isListening ? t("live.status.listening") : t("live.empty.title")}</div>
                  <div className="transcript-empty-body">{isListening ? t("live.empty.body") : t("live.empty.body")}</div>
                  <div className="shortcut-hint">
                    <span>{t("live.empty.shortcut", { shortcut: formatShortcut(settings.shortcuts.toggleLive) })}</span>
                  </div>
                </div>
              )
            ) : (
              <>
                {live.segments.map((seg, index) => (
                  <TranscriptRow
                    key={seg.id}
                    segment={seg}
                    latest={index === live.segments.length - 1}
                    bilingual={live.bilingual && live.translated}
                    pending={live.translated && live.bilingual && !seg.translation && live.pendingTranslations > 0}
                    pendingLabel={t("live.transcript.pending")}
                  />
                ))}
                {live.partialText.trim() ? (
                  <div className="seg-partial">
                    <div className="seg-meta">
                      <span className="seg-tag">
                        <span className="dot dot-live" />
                        {t("live.transcript.partial")}
                      </span>
                    </div>
                    <div className="seg-original">
                      {live.partialText}
                      <span className="caret" />
                    </div>
                    {live.translated && live.bilingual ? (
                      live.partialTranslation ? (
                        <div className="seg-translation">{live.partialTranslation}</div>
                      ) : liveSettings.partialTranslation ? (
                        <div className="seg-translation is-pending">{t("live.transcript.translating")}</div>
                      ) : null
                    ) : null}
                  </div>
                ) : null}
              </>
            )}
          </div>

          <div className="transcript-foot">
            <div className="broadcast-tools">
              <button
                type="button"
                className={`broadcast-btn${overlay.visible ? " is-on" : ""}`}
                onClick={() => void setOverlayVisible(!overlay.visible)}
                title={t("live.controls.overlayHint")}
              >
                <MonitorUp size={15} />
                {t("live.controls.overlay")}
              </button>
              <button
                type="button"
                className={`broadcast-btn${overlay.clickThrough ? " is-on" : ""}`}
                onClick={() => void setOverlayClickThrough(!overlay.clickThrough)}
                title={t("live.controls.clickThroughHint")}
              >
                <MousePointerClick size={15} />
                {t("live.controls.clickThrough")}
              </button>
              <button
                type="button"
                className="btn-icon"
                style={{ width: 30, height: 30 }}
                onClick={() => void resetOverlayPosition()}
                aria-label={t("live.controls.resetOverlay")}
                data-tip={t("live.controls.resetOverlay")}
              >
                <RotateCcw size={14} />
              </button>
            </div>
            <div className="broadcast-foot-note">
              <span className="kbd">{formatShortcut(settings.shortcuts.toggleClickThrough)}</span>
              <span>{t("live.controls.clickThroughShort")}</span>
            </div>
          </div>

          {finished ? (
            <div className="finished-panel">
              <div className="finished-icon">
                <CheckCircle2 size={28} />
              </div>
              <div className="finished-title">{t("live.finished.title")}</div>
              <div className="finished-summary">
                {t("live.finished.summary", {
                  segments: finished.segments.length,
                  duration: formatClock(finished.durationMs),
                })}
              </div>
              <div className="row" style={{ fontSize: 12, color: "var(--success)" }}>
                <CheckCircle2 size={13} />
                {t("live.finished.saved")}
              </div>
              <div className="finished-actions">
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => {
                    openInEditor(finished);
                    setFinished(null);
                  }}
                >
                  {t("live.finished.openEditor")}
                </button>
                <button type="button" className="btn btn-secondary" onClick={() => setFinished(null)}>
                  {t("live.finished.newSession")}
                </button>
              </div>
            </div>
          ) : null}
        </section>
      </div>
    </div>
  );
}

function localizeLiveError(
  raw: string,
  t: (key: string, vars?: Record<string, string | number>) => string,
  locale: UiLanguage,
  languages: LanguageEntry[],
): string {
  const msg = raw || "";
  if (msg.startsWith("no_speech")) return t("errors.no_speech.message");
  // `no_asr_model:<code>` — the speech was identified, but its model is not installed.
  const missing = /^no_asr_model:([^\s:]+)/.exec(msg);
  if (missing) {
    const name = languageName(baseLanguage(missing[1]), locale, languages);
    return t("errors.no_asr_model.messageLanguage", { language: name });
  }
  if (msg.includes("model") && msg.includes("not installed")) return t("errors.model_not_installed.message");
  if (msg.includes("translation") && msg.includes("no ")) return t("errors.no_translation_route.message");
  return msg;
}

function TranscriptRow({
  segment,
  latest,
  bilingual,
  pending,
  pendingLabel,
}: {
  segment: Segment;
  latest: boolean;
  bilingual: boolean;
  pending: boolean;
  pendingLabel: string;
}) {
  return (
    <div className={`seg-row${latest ? " is-latest" : ""}`}>
      <div className="seg-meta">
        <span className="seg-time">{formatClock(segment.startMs)}</span>
      </div>
      <div className="seg-original">{segment.text}</div>
      {bilingual ? (
        segment.translation ? (
          <div className="seg-translation">{segment.translation}</div>
        ) : pending ? (
          <div className="seg-translation is-pending">{pendingLabel}</div>
        ) : null
      ) : null}
    </div>
  );
}
