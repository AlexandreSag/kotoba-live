import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  AlertTriangle,
  AudioLines,
  Clock,
  Download,
  FastForward,
  FileText,
  Film,
  History,
  Layers,
  LoaderCircle,
  Pause,
  PenLine,
  Play,
  Plus,
  Radio,
  Rewind,
  Save,
  Trash2,
  Upload,
} from "lucide-react";
import { useApp } from "../state/AppContext";
import { ExportModal } from "../components/ExportModal";
import { BurnModal } from "../components/BurnModal";
import { ConfirmDialog, Select, Spinner, Switch } from "../components/ui";
import { api } from "../lib/api";
import { describeError } from "../lib/errors";
import {
  baseLanguage,
  clamp,
  fileName,
  formatClock,
  formatShortcut,
  formatTimecode,
  languageName,
  parseTimestamp,
  uid,
} from "../lib/format";
import type { MediaInfo, Segment, Transcript } from "../lib/types";

/* -------------------------------------------------------------------------- */
/* Page wrapper                                                               */
/* -------------------------------------------------------------------------- */

export function EditorPage() {
  const { editor, t, navigate } = useApp();

  if (!editor) {
    return (
      <div className="page">
        <div className="page-header">
          <div className="page-heading">
            <span className="eyebrow">{t("editor.eyebrow")}</span>
            <h1 className="page-title">{t("editor.title")}</h1>
            <p className="page-subtitle">{t("editor.subtitle")}</p>
          </div>
        </div>
        <div className="card editor-empty-card">
          <div className="empty-state">
            <div className="empty-icon">
              <FileText size={24} />
            </div>
            <div className="empty-title">{t("editor.empty.title")}</div>
            <div className="empty-body">{t("editor.empty.body")}</div>
            <div className="empty-actions">
              <button type="button" className="btn btn-primary" onClick={() => navigate("import")}>
                <Upload size={15} />
                {t("editor.empty.import")}
              </button>
              <button type="button" className="btn btn-secondary" onClick={() => navigate("history")}>
                <History size={15} />
                {t("editor.empty.history")}
              </button>
            </div>
          </div>
        </div>
      </div>
    );
  }

  return <EditorWorkspace key={editor.id} transcript={editor} />;
}

/* -------------------------------------------------------------------------- */
/* Workspace                                                                  */
/* -------------------------------------------------------------------------- */

function scriptLabel(language: string, t: (key: string) => string): string | null {
  if (/-hira$/i.test(language)) return t("editor.info.scriptHiragana");
  if (/-kana$/i.test(language)) return t("editor.info.scriptKatakana");
  if (baseLanguage(language) === "ja") return t("editor.info.scriptKanji");
  return null;
}

function EditorWorkspace({ transcript }: { transcript: Transcript }) {
  const app = useApp();
  const {
    t,
    locale,
    settings,
    languages,
    updateEditor,
    setEditorDirty,
    editorDirty,
    refreshHistoryStats,
    toast,
    navigate,
    modelLabel,
  } = app;

  const [exportOpen, setExportOpen] = useState(false);
  const [burnOpen, setBurnOpen] = useState(false);
  const [saving, setSaving] = useState(false);
  const savingRef = useRef(false);

  const mediaPath = transcript.mediaPath || "";
  const [mediaInfo, setMediaInfo] = useState<MediaInfo | null>(transcript.media ?? null);
  const [mediaChecked, setMediaChecked] = useState(false);
  const [mediaAvailable, setMediaAvailable] = useState(false);
  const [mediaSrc, setMediaSrc] = useState<string | null>(null);
  const [mediaFailed, setMediaFailed] = useState(false);
  const mediaRef = useRef<HTMLMediaElement | null>(null);

  const [currentMs, setCurrentMs] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [durationMs, setDurationMs] = useState(() => transcript.durationMs || transcript.media?.durationMs || 0);
  const [speed, setSpeed] = useState(1);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [follow, setFollow] = useState(true);
  const [focusId, setFocusId] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<Segment | null>(null);
  const segRefs = useRef(new Map<string, HTMLDivElement>());

  const segments = transcript.segments;
  const hasVideo = Boolean(mediaInfo?.hasVideo ?? transcript.media?.hasVideo);
  const showTranslationField =
    transcript.translated || (transcript.targetLanguage && transcript.targetLanguage !== "none") || segments.some((s) => (s.translation || "").trim().length > 0);
  const hasTranslation = segments.some((s) => (s.translation || "").trim().length > 0);

  /* ------------------------------------------------------------ media load */
  useEffect(() => {
    let cancelled = false;
    setMediaChecked(false);
    setMediaAvailable(false);
    setMediaSrc(null);
    setMediaFailed(false);
    setPlaying(false);
    setCurrentMs(0);
    setSelectedId(null);
    setDurationMs(transcript.durationMs || transcript.media?.durationMs || 0);
    if (!mediaPath) {
      setMediaInfo(transcript.media ?? null);
      setMediaChecked(true);
      return;
    }
    api
      .probeMedia(mediaPath)
      .then((info) => {
        if (cancelled) return;
        setMediaInfo(info);
        setMediaAvailable(true);
        setMediaSrc(convertFileSrc(mediaPath));
        if (info.durationMs > 0) setDurationMs(info.durationMs);
        setMediaChecked(true);
      })
      .catch(() => {
        if (cancelled) return;
        setMediaInfo(transcript.media ?? null);
        setMediaAvailable(false);
        setMediaChecked(true);
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mediaPath]);

  /* -------------------------------------------------------- playback state */
  const activeSeg = useMemo(() => {
    if (!segments.length) return null;
    return segments.find((s) => s.startMs <= currentMs && currentMs < s.endMs) || null;
  }, [segments, currentMs]);

  const highlightId = activeSeg?.id ?? (!playing ? selectedId : null);

  const seekTo = useCallback(
    (ms: number) => {
      const target = clamp(ms, 0, Math.max(0, durationMs));
      setCurrentMs(target);
      const el = mediaRef.current;
      if (el && mediaAvailable) {
        try {
          el.currentTime = target / 1000;
        } catch {
          /* ignore */
        }
      }
    },
    [durationMs, mediaAvailable],
  );

  const togglePlay = useCallback(() => {
    const el = mediaRef.current;
    if (!el || !mediaAvailable) return;
    if (el.paused) {
      void el.play().catch(() => {});
    } else {
      el.pause();
    }
  }, [mediaAvailable]);

  const changeSpeed = useCallback((raw: string) => {
    const v = Number(raw);
    if (!Number.isFinite(v)) return;
    setSpeed(v);
    if (mediaRef.current) mediaRef.current.playbackRate = v;
  }, []);

  useEffect(() => {
    if (playing && follow && activeSeg) {
      const el = segRefs.current.get(activeSeg.id);
      if (el) el.scrollIntoView({ block: "nearest", behavior: "smooth" });
    }
  }, [activeSeg?.id, playing, follow]); // eslint-disable-line react-hooks/exhaustive-deps

  const mediaHandlers = {
    onTimeUpdate: (e: React.SyntheticEvent<HTMLMediaElement>) => {
      const ms = Math.round(e.currentTarget.currentTime * 1000);
      setCurrentMs((prev) => (Math.abs(prev - ms) > 40 ? ms : prev));
    },
    onLoadedMetadata: (e: React.SyntheticEvent<HTMLMediaElement>) => {
      const el = e.currentTarget;
      if (Number.isFinite(el.duration) && el.duration > 0) {
        setDurationMs(Math.round(el.duration * 1000));
      }
      el.playbackRate = speed;
    },
    onPlay: () => setPlaying(true),
    onPause: () => setPlaying(false),
    onEnded: () => {
      setPlaying(false);
      setCurrentMs(durationMs);
    },
    onError: () => {
      setPlaying(false);
      setMediaFailed(true);
    },
  };

  /* -------------------------------------------------------------- mutations */
  const patchSegment = useCallback(
    (id: string, patch: Partial<Segment>) => {
      updateEditor((prev) => ({
        ...prev,
        segments: prev.segments.map((s) => (s.id === id ? { ...s, ...patch } : s)),
      }));
    },
    [updateEditor],
  );

  const removeSegment = useCallback(
    (id: string) => {
      updateEditor((prev) => ({ ...prev, segments: prev.segments.filter((s) => s.id !== id) }));
      segRefs.current.delete(id);
    },
    [updateEditor],
  );

  const requestDelete = (seg: Segment) => {
    if ((seg.text || "").trim() || (seg.translation || "").trim()) {
      setDeleteTarget(seg);
    } else {
      removeSegment(seg.id);
    }
  };

  const addSegment = () => {
    const last = segments[segments.length - 1];
    let start = last ? last.endMs + 200 : Math.round(currentMs);
    if (!last) start = Math.max(0, Math.round(currentMs));
    const seg: Segment = {
      id: uid(),
      startMs: start,
      endMs: start + 2000,
      text: "",
      translation: null,
    };
    updateEditor((prev) => ({ ...prev, segments: [...prev.segments, seg] }));
    setFocusId(seg.id);
    window.setTimeout(() => {
      segRefs.current.get(seg.id)?.scrollIntoView({ block: "nearest", behavior: "smooth" });
    }, 60);
  };

  const selectSegment = (seg: Segment) => {
    setSelectedId(seg.id);
    seekTo(seg.startMs);
  };

  /* ------------------------------------------------------------------- save */
  const handleSave = useCallback(async () => {
    if (!editorDirty || savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    try {
      const saved = await api.saveTranscript(transcript);
      updateEditor((prev) => ({ ...prev, updatedAt: saved.updatedAt, createdAt: saved.createdAt }), false);
      setEditorDirty(false);
      void refreshHistoryStats();
      toast("success", t("editor.savedToast"));
    } catch (err) {
      const desc = describeError(err, t);
      toast("error", `${desc.title} — ${desc.message}`);
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  }, [editorDirty, transcript, updateEditor, setEditorDirty, refreshHistoryStats, t, toast]);

  const handleSaveRef = useRef(handleSave);
  handleSaveRef.current = handleSave;
  const togglePlayRef = useRef(togglePlay);
  togglePlayRef.current = togglePlay;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (mod && e.key.toLowerCase() === "s") {
        e.preventDefault();
        void handleSaveRef.current();
        return;
      }
      if (e.code === "Space" && !mod && !e.altKey) {
        const target = e.target as HTMLElement | null;
        const tag = target?.tagName || "";
        if (["INPUT", "TEXTAREA", "SELECT", "BUTTON", "A", "VIDEO", "AUDIO"].includes(tag) || target?.isContentEditable) return;
        e.preventDefault();
        togglePlayRef.current();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  /* ------------------------------------------------------------ derived info */
  const langBase = baseLanguage(transcript.language);
  const langLabel = languageName(langBase, locale, languages);
  const langScript = scriptLabel(transcript.language, t);
  const targetLabel =
    transcript.targetLanguage && transcript.targetLanguage !== "none" ? languageName(baseLanguage(transcript.targetLanguage), locale, languages) : null;
  const words = segments.reduce((acc, s) => {
    if (s.words && s.words.length) return acc + s.words.length;
    return acc + (s.text.trim() ? s.text.trim().split(/\s+/).length : 0);
  }, 0);
  const durationDisplay = formatClock(durationMs || transcript.durationMs);
  const stats = transcript.stats;
  const rtf = stats?.realTimeFactor;
  const processingLabel = stats && stats.processingMs > 0
    ? stats.processingMs >= 1000
      ? `${(stats.processingMs / 1000).toFixed(2)} s`
      : `${stats.processingMs} ms`
    : null;
  const canBurn = Boolean(mediaPath && hasVideo);

  const saveShortcut = formatShortcut("CommandOrControl+S");
  const scrubPct = durationMs > 0 ? clamp(currentMs / durationMs, 0, 1) * 100 : 0;

  return (
    <div className="page">
      <div className="page-header" style={{ alignItems: "flex-start" }}>
        <div className="page-heading" style={{ flex: 1, minWidth: 0 }}>
          <span className="eyebrow">{t("editor.eyebrow")}</span>
          <input
            className="editor-title-input"
            value={transcript.title}
            placeholder={t("editor.titlePlaceholder")}
            aria-label={t("editor.titlePlaceholder")}
            onChange={(e) => updateEditor((prev) => ({ ...prev, title: e.target.value }))}
            maxLength={180}
          />
          <div className="editor-meta-line">
            <span className={`badge ${transcript.sourceKind === "live" ? "badge-accent" : "badge-indigo"}`}>
              {transcript.sourceKind === "live" ? <Radio size={11} /> : <Film size={11} />}
              {transcript.sourceKind === "live" ? t("editor.info.sourceLive") : t("editor.info.sourceFile")}
            </span>
            <span className="badge badge-outline">
              <Clock size={11} />
              {durationDisplay}
            </span>
            <span className="badge badge-outline">
              <Layers size={11} />
              {t("editor.segments.count", { count: segments.length })}
            </span>
            <span className="row" style={{ gap: 5, fontSize: 12, color: editorDirty ? "var(--warning)" : "var(--success)", marginLeft: 4 }}>
              <span className="dot" style={{ background: "currentColor" }} />
              {editorDirty ? t("editor.unsaved") : t("editor.saved")}
            </span>
          </div>
        </div>
        <div className="page-actions">
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => void handleSave()}
            disabled={!editorDirty || saving}
            title={t("editor.saveHint", { shortcut: saveShortcut })}
          >
            {saving ? <Spinner size={15} /> : <Save size={15} />}
            {t("editor.save")}
          </button>
          <button type="button" className="btn btn-secondary" onClick={() => setExportOpen(true)}>
            <Download size={15} />
            {t("editor.export.title")}
          </button>
          <button
            type="button"
            className={`btn btn-secondary${!canBurn ? " is-disabled" : ""}`}
            onClick={() => setBurnOpen(true)}
            disabled={!canBurn}
            title={canBurn ? t("editor.burn.button") : t("editor.burn.videoOnly")}
          >
            <Film size={15} />
            {t("editor.burn.button")}
          </button>
        </div>
      </div>

      <div className="editor-layout">
        {/* ---------------------------------------------------- left column */}
        <div className="editor-left">
          <div className="card player-card">
            <div className="player-viewport">
              {mediaAvailable && mediaSrc && !mediaFailed ? (
                hasVideo ? (
                  <video
                    key={mediaSrc}
                    ref={(el) => {
                      mediaRef.current = el;
                    }}
                    src={mediaSrc}
                    playsInline
                    preload="metadata"
                    onClick={togglePlay}
                    {...mediaHandlers}
                  />
                ) : (
                  <>
                    <div className="audio-visual">
                      <div className="audio-visual-inner">
                        <div className={`audio-orb${playing ? " is-playing" : ""}`}>
                          <AudioLines size={28} />
                        </div>
                        <div className="audio-visual-name">{fileName(mediaPath)}</div>
                      </div>
                    </div>
                    <audio
                      key={mediaSrc}
                      ref={(el) => {
                        mediaRef.current = el;
                      }}
                      src={mediaSrc}
                      preload="metadata"
                      style={{ display: "none" }}
                      {...mediaHandlers}
                    />
                  </>
                )
              ) : mediaChecked ? (
                <div className="player-missing" style={{ color: "var(--muted)" }}>
                  <div className="player-missing-icon" style={{ background: "var(--surface-2)", borderColor: "var(--line)" }}>
                    <AlertTriangle size={20} />
                  </div>
                  <div className="player-missing-title" style={{ color: "var(--text)" }}>
                    {mediaFailed ? t("editor.player.unavailable") : t("editor.player.noMedia")}
                  </div>
                  <div className="player-missing-hint" style={{ color: "var(--muted)" }}>
                    {mediaFailed ? t("editor.player.unavailableHint") : t("editor.player.noMediaHint")}
                  </div>
                </div>
              ) : (
                <div className="player-placeholder">
                  <LoaderCircle size={22} className="spin" />
                  <span>{t("common.loading")}</span>
                </div>
              )}
            </div>

            <div className="player-controls">
              <input
                type="range"
                className="player-scrub"
                min={0}
                max={Math.max(1, durationMs)}
                step={10}
                value={Math.min(currentMs, Math.max(1, durationMs))}
                disabled={!mediaAvailable}
                aria-label={t("editor.player.title")}
                style={{ "--pct": `${scrubPct}%` } as React.CSSProperties}
                onChange={(e) => seekTo(Number(e.target.value))}
              />
              <div className="player-row">
                <button
                  type="button"
                  className="btn-icon"
                  onClick={() => seekTo(currentMs - 2000)}
                  disabled={!mediaAvailable}
                  aria-label={t("editor.player.back")}
                  data-tip={t("editor.player.back")}
                >
                  <Rewind size={16} />
                </button>
                <button
                  type="button"
                  className="player-play"
                  onClick={togglePlay}
                  disabled={!mediaAvailable}
                  aria-label={playing ? t("editor.player.pause") : t("editor.player.play")}
                >
                  {playing ? <Pause size={16} fill="currentColor" /> : <Play size={16} fill="currentColor" style={{ marginLeft: 2 }} />}
                </button>
                <button
                  type="button"
                  className="btn-icon"
                  onClick={() => seekTo(currentMs + 2000)}
                  disabled={!mediaAvailable}
                  aria-label={t("editor.player.forward")}
                  data-tip={t("editor.player.forward")}
                >
                  <FastForward size={16} />
                </button>
                <span className="player-time">
                  <b>{formatClock(currentMs)}</b> / {formatClock(durationMs)}
                </span>
                <span className="spacer" />
                <Select
                  className="speed-select"
                  size="sm"
                  value={String(speed)}
                  onChange={changeSpeed}
                  disabled={!mediaAvailable}
                  ariaLabel={t("editor.player.speed")}
                  options={[
                    { value: "0.5", label: "0.5×" },
                    { value: "0.75", label: "0.75×" },
                    { value: "1", label: "1×" },
                    { value: "1.25", label: "1.25×" },
                    { value: "1.5", label: "1.5×" },
                    { value: "2", label: "2×" },
                  ]}
                />
              </div>
            </div>
          </div>

          <div className="card info-card">
            <div className="card-title" style={{ marginBottom: 12 }}>
              <PenLine size={15} />
              {t("editor.info.title")}
            </div>
            <div className="info-grid">
              <div>
                <div className="info-cell-label">{t("editor.info.language")}</div>
                <div className="info-cell-value">
                  {langLabel}
                  {langScript ? <span className="chip" style={{ marginLeft: 6 }}>{langScript}</span> : null}
                </div>
              </div>
              <div>
                <div className="info-cell-label">{t("editor.info.detection")}</div>
                <div className="info-cell-value">
                  {transcript.languageConfidence != null
                    ? `${Math.round(transcript.languageConfidence * 100)}%`
                    : transcript.detectedLanguage
                      ? languageName(baseLanguage(transcript.detectedLanguage), locale, languages)
                      : t("common.auto")}
                </div>
              </div>
              <div>
                <div className="info-cell-label">{t("editor.info.target")}</div>
                <div className="info-cell-value">
                  {targetLabel ? `${targetLabel}${transcript.bilingual ? " · " + t("common.bilingual") : ""}` : t("editor.info.none")}
                </div>
              </div>
              <div>
                <div className="info-cell-label">{t("editor.info.words")}</div>
                <div className="info-cell-value">{words}</div>
              </div>
              <div>
                <div className="info-cell-label">{t("editor.info.model")}</div>
                <div className="info-cell-value">{transcript.modelId ? modelLabel(transcript.modelId) : t("editor.info.none")}</div>
              </div>
              <div>
                <div className="info-cell-label">{t("editor.info.rtf")}</div>
                <div className="info-cell-value">
                  {processingLabel || (rtf != null && rtf > 0) ? (
                    <>
                      {processingLabel}
                      {rtf != null && rtf > 0 ? (
                        <span className="muted">
                          {processingLabel ? " · " : ""}
                          {t("editor.info.realtime", { rtf: (1 / rtf).toFixed(1) })}
                        </span>
                      ) : null}
                    </>
                  ) : (
                    "—"
                  )}
                </div>
              </div>
              {transcript.translationModels.length > 0 ? (
                <div style={{ gridColumn: "1 / -1" }}>
                  <div className="info-cell-label">{t("editor.info.translationModel")}</div>
                  <div className="info-cell-value">
                    {Array.from(new Set(transcript.translationModels)).map((id) => modelLabel(id)).join(" · ")}
                  </div>
                </div>
              ) : null}
            </div>
            {langBase === "ja" ? (
              <div className="info-note">
                <strong>{t("editor.info.japaneseMode")} :</strong> {t("editor.info.japaneseHint")}
              </div>
            ) : null}
            <div className="divider" style={{ margin: "12px 0" }} />
            <div className="info-note" style={{ marginTop: 0 }}>
              {t("editor.tips.click")} {t("editor.tips.times")}
            </div>
          </div>
        </div>

        {/* --------------------------------------------------- right column */}
        <div className="card segments-card">
          <div className="segments-head">
            <div className="segments-head-title">
              <Layers size={15} style={{ color: "var(--accent)" }} />
              <span>{t("editor.segments.title")}</span>
              <span className="count">{segments.length}</span>
            </div>
            <div className="row" style={{ gap: 8 }}>
              <span className="row" style={{ gap: 6, fontSize: 12, color: "var(--muted)" }}>
                {t("editor.segments.followPlayhead")}
                <Switch checked={follow} onChange={setFollow} ariaLabel={t("editor.segments.followPlayhead")} />
              </span>
              <button type="button" className="btn btn-soft btn-sm" onClick={addSegment}>
                <Plus size={14} />
                {t("editor.segments.add")}
              </button>
            </div>
          </div>

          <div className="segments-body">
            {segments.length === 0 ? (
              <div className="segments-empty">
                <div className="empty-state" style={{ padding: "28px 12px" }}>
                  <div className="empty-icon">
                    <FileText size={22} />
                  </div>
                  <div className="empty-body">{t("editor.segments.empty")}</div>
                  <div className="empty-actions">
                    <button type="button" className="btn btn-soft btn-sm" onClick={addSegment}>
                      <Plus size={14} />
                      {t("editor.segments.add")}
                    </button>
                  </div>
                </div>
              </div>
            ) : (
              segments.map((seg, index) => {
                const highlighted = seg.id === highlightId;
                return (
                  <div
                    key={seg.id}
                    ref={(el) => {
                      if (el) segRefs.current.set(seg.id, el);
                      else segRefs.current.delete(seg.id);
                    }}
                    className={`segment-card${highlighted ? " is-current" : ""}`}
                    onClick={(e) => {
                      if ((e.target as HTMLElement).closest("input, textarea, button")) return;
                      selectSegment(seg);
                    }}
                  >
                    <div className="segment-card-head">
                      <span className="seg-index">{index + 1}</span>
                      <TimeInput
                        valueMs={seg.startMs}
                        onCommit={(ms) => patchSegment(seg.id, { startMs: ms })}
                        label={t("editor.segments.start")}
                      />
                      <span className="seg-time-arrow">→</span>
                      <TimeInput
                        valueMs={seg.endMs}
                        onCommit={(ms) => patchSegment(seg.id, { endMs: ms })}
                        label={t("editor.segments.end")}
                        warn={seg.endMs <= seg.startMs}
                      />
                      <span className="seg-head-spacer" />
                      {highlighted && playing ? (
                        <span className="seg-tag">
                          <AudioLines size={12} />
                        </span>
                      ) : null}
                      <button
                        type="button"
                        className="seg-delete"
                        aria-label={t("editor.segments.delete")}
                        data-tip={t("editor.segments.delete")}
                        onClick={(e) => {
                          e.stopPropagation();
                          requestDelete(seg);
                        }}
                      >
                        <Trash2 size={14} />
                      </button>
                    </div>
                    <AutoTextarea
                      value={seg.text}
                      onChange={(v) => patchSegment(seg.id, { text: v })}
                      placeholder={t("editor.segments.placeholder")}
                      className="seg-textarea"
                      ariaLabel={t("editor.segments.source")}
                      autoFocus={focusId === seg.id}
                    />
                    {showTranslationField ? (
                      <AutoTextarea
                        value={seg.translation || ""}
                        onChange={(v) => patchSegment(seg.id, { translation: v })}
                        placeholder={t("editor.segments.placeholderTranslation")}
                        className="seg-textarea is-translation"
                        ariaLabel={t("editor.segments.translation")}
                      />
                    ) : null}
                  </div>
                );
              })
            )}
          </div>

          {segments.length > 0 ? (
            <div className="segments-foot">
              <button type="button" className="btn btn-ghost btn-sm" onClick={addSegment}>
                <Plus size={14} />
                {t("editor.segments.add")}
              </button>
            </div>
          ) : null}
        </div>
      </div>

      <ExportModal open={exportOpen} onClose={() => setExportOpen(false)} transcript={transcript} />
      <BurnModal open={burnOpen} onClose={() => setBurnOpen(false)} transcript={transcript} />

      <ConfirmDialog
        open={deleteTarget !== null}
        title={t("editor.segments.confirmDelete")}
        message={deleteTarget?.text ? `« ${deleteTarget.text.slice(0, 160)} »` : ""}
        confirmLabel={t("common.delete")}
        cancelLabel={t("common.cancel")}
        danger
        onCancel={() => setDeleteTarget(null)}
        onConfirm={() => {
          if (deleteTarget) removeSegment(deleteTarget.id);
          setDeleteTarget(null);
        }}
      />
    </div>
  );
}

/* -------------------------------------------------------------------------- */
/* TimeInput                                                                  */
/* -------------------------------------------------------------------------- */

function TimeInput({
  valueMs,
  onCommit,
  label,
  warn = false,
}: {
  valueMs: number;
  onCommit: (ms: number) => void;
  label: string;
  warn?: boolean;
}) {
  const [text, setText] = useState(() => formatTimecode(valueMs));
  const [focused, setFocused] = useState(false);

  useEffect(() => {
    if (!focused) setText(formatTimecode(valueMs));
  }, [valueMs, focused]);

  const parsed = parseTimestamp(text);
  const valid = parsed !== null && text.includes(":") && /^\d{1,3}:[0-5]?\d{1,2}(\.\d{1,3})?$/.test(text.trim());

  const commit = () => {
    if (valid && parsed !== null) {
      onCommit(parsed);
      setText(formatTimecode(parsed));
    } else {
      setText(formatTimecode(valueMs));
    }
  };

  return (
    <input
      className={`seg-time-input${(!valid && text.trim() !== "") || warn ? " is-invalid" : ""}`}
      value={text}
      aria-label={label}
      spellCheck={false}
      onFocus={(e) => {
        setFocused(true);
        e.currentTarget.select();
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => {
        setFocused(false);
        commit();
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.currentTarget.blur();
        } else if (e.key === "Escape") {
          setText(formatTimecode(valueMs));
          e.currentTarget.blur();
        }
      }}
    />
  );
}

/* -------------------------------------------------------------------------- */
/* AutoTextarea                                                               */
/* -------------------------------------------------------------------------- */

function AutoTextarea({
  value,
  onChange,
  placeholder,
  className,
  ariaLabel,
  autoFocus,
}: {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  className?: string;
  ariaLabel?: string;
  autoFocus?: boolean;
}) {
  const ref = useRef<HTMLTextAreaElement>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.max(32, el.scrollHeight)}px`;
  }, [value]);

  return (
    <textarea
      ref={ref}
      className={className}
      value={value}
      placeholder={placeholder}
      aria-label={ariaLabel}
      rows={1}
      spellCheck={false}
      autoFocus={autoFocus}
      onChange={(e) => onChange(e.target.value)}
    />
  );
}
