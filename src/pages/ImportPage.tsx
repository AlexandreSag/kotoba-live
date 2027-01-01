import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Clock,
  FileAudio,
  FileText,
  FileVideo,
  FolderOpen,
  Info,
  Languages,
  LoaderCircle,
  Sparkles,
  Upload,
} from "lucide-react";
import { useApp } from "../state/AppContext";
import { LanguageSelect, TargetLanguageSelect, effectiveAsrLanguage } from "../components/LanguageSelect";
import { RequirementList } from "../components/RequirementList";
import { ProgressBar, Segmented, SwitchRow } from "../components/ui";
import { api } from "../lib/api";
import { describeError, requiredAsrPacks, requiredTranslationPacks, type DescribedError } from "../lib/errors";
import {
  baseLanguage,
  fileName,
  fileStem,
  formatBytes,
  formatClock,
  formatRelative,
  formatShortcut,
  languageName,
  uid,
} from "../lib/format";
import type { HistoryItem, JobPhase, JobProgress, MediaInfo, Transcript } from "../lib/types";

const PHASE_KEYS: Record<string, string> = {
  probing: "import.phase.probing",
  decodingAudio: "import.phase.decodingAudio",
  detectingLanguage: "import.phase.detectingLanguage",
  loadingModel: "import.phase.loadingModel",
  transcribing: "import.phase.transcribing",
  translating: "import.phase.translating",
  encoding: "import.phase.encoding",
  done: "import.phase.done",
  failed: "import.phase.failed",
  cancelled: "import.phase.cancelled",
};

export function ImportPage() {
  const app = useApp();
  const {
    t,
    locale,
    languages,
    settings,
    models,
    navigate,
    openInEditor,
    refreshHistoryStats,
    toast,
    info,
  } = app;

  const [path, setPath] = useState<string | null>(null);
  const [media, setMedia] = useState<MediaInfo | null>(null);
  const [probing, setProbing] = useState(false);
  const [probeError, setProbeError] = useState<DescribedError | null>(null);
  const [dragOver, setDragOver] = useState(false);

  const [title, setTitle] = useState("");
  const [language, setLanguage] = useState(settings.live.language && settings.live.language !== "auto" ? baseLanguage(settings.live.language) : "auto");
  const [script, setScript] = useState<"kanji" | "hiragana" | "katakana">(settings.subtitleStyle.japaneseScript);
  const [target, setTarget] = useState(settings.live.targetLanguage || "none");
  const [bilingual, setBilingual] = useState(settings.live.bilingual);
  const [quality, setQuality] = useState<"fast" | "balanced" | "accurate" | "studio">("balanced");
  const [asrEngine, setAsrEngine] = useState<"tiny" | "whisper" | "qwen">("tiny");
  const [whisper, setWhisper] = useState("");
  const [qwen, setQwen] = useState(() => localStorage.getItem("kotoba.qwen.gguf") ?? "");
  const selectWhisper = async () => {
    try {
      const dir = await openDialog({ multiple: false, directory: true });
      if (typeof dir === "string") {
        setWhisper(dir);
        setAsrEngine("whisper");
      }
    } catch (err) {
      toast("error", String(err));
    }
  };
  const selectQwen = async () => {
    try {
      const file = await openDialog({ multiple: false, filters: [{ name: "GGUF", extensions: ["gguf"] }] });
      if (typeof file === "string") {
        setQwen(file);
        setAsrEngine("qwen");
        localStorage.setItem("kotoba.qwen.gguf", file);
      }
    } catch (err) {
      toast("error", String(err));
    }
  };
  const [gguf, setGguf] = useState(() => localStorage.getItem("kotoba.studio.gguf") ?? "");
  const useStudio = quality === "studio" && target !== "none" &&
    (language === "auto" || baseLanguage(language) !== baseLanguage(target));
  const selectGguf = async () => {
    try {
      const file = await openDialog({ multiple: false, filters: [{ name: "GGUF", extensions: ["gguf"] }] });
      if (typeof file === "string") {
        setGguf(file);
        localStorage.setItem("kotoba.studio.gguf", file);
      }
    } catch (err) {
      toast("error", String(err));
    }
  };
  const [keywords, setKeywords] = useState("");

  const [running, setRunning] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [jobProgress, setJobProgress] = useState<JobProgress | null>(null);
  const [lastActivePhase, setLastActivePhase] = useState<JobPhase | null>(null);
  const [jobError, setJobError] = useState<DescribedError | null>(null);
  const [cancelled, setCancelled] = useState(false);
  const [lastTranscript, setLastTranscript] = useState<Transcript | null>(null);
  const [recents, setRecents] = useState<HistoryItem[]>([]);

  const jobIdRef = useRef<string | null>(null);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  /* ------------------------------------------------------------ job events */
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    listen<JobProgress>("job://progress", (e) => {
      if (e.payload.jobId !== jobIdRef.current) return;
      const p = e.payload;
      setJobProgress(p);
      if (p.phase !== "done" && p.phase !== "failed" && p.phase !== "cancelled") {
        setLastActivePhase(p.phase);
      }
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

  /* -------------------------------------------------------------- recents */
  const loadRecents = useCallback(async () => {
    try {
      const items = await api.historyList();
      if (mountedRef.current) setRecents(items.slice(0, 5));
    } catch {
      /* ignore */
    }
  }, []);

  useEffect(() => {
    void loadRecents();
  }, [loadRecents]);

  const openRecent = async (item: HistoryItem) => {
    try {
      const transcript = await api.historyGet(item.id);
      if (transcript) openInEditor(transcript);
      else toast("error", t("errors.not_found.title"));
    } catch (err) {
      const desc = describeError(err, t);
      toast("error", `${desc.title} — ${desc.message}`);
    }
  };

  /* --------------------------------------------------------- file selection */
  const selectPath = useCallback(
    async (rawPath: string) => {
      if (!rawPath) return;
      setPath(rawPath);
      setMedia(null);
      setProbeError(null);
      setProbing(true);
      setJobError(null);
      setCancelled(false);
      setJobProgress(null);
      setLastTranscript(null);
      try {
        const info = await api.probeMedia(rawPath);
        if (!mountedRef.current) return;
        setMedia(info);
        setTitle(info.title?.trim() || fileStem(info.fileName || fileName(rawPath)));
      } catch (err) {
        if (!mountedRef.current) return;
        setProbeError(describeError(err, t));
      } finally {
        if (mountedRef.current) setProbing(false);
      }
    },
    [t],
  );

  const pickFile = useCallback(async () => {
    try {
      const selected = await openDialog({
        multiple: false,
        directory: false,
        title: t("import.drop.button"),
        filters: [
          {
            name: t("import.eyebrow"),
            extensions: ["mp3", "wav", "m4a", "aac", "flac", "ogg", "opus", "wma", "mp4", "mkv", "mov", "webm", "avi", "m4v", "ts", "mpg", "wmv", "flv"],
          },
          { name: "*", extensions: ["*"] },
        ],
      });
      if (typeof selected === "string" && selected) {
        await selectPath(selected);
      }
    } catch (err) {
      const desc = describeError(err, t);
      toast("error", `${desc.title} — ${desc.message}`);
    }
  }, [selectPath, t, toast]);

  // Drag & drop from the OS file manager.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload as { type: string; paths?: string[] };
        if (payload.type === "enter" || payload.type === "over") {
          setDragOver(true);
        } else if (payload.type === "leave") {
          setDragOver(false);
        } else if (payload.type === "drop") {
          setDragOver(false);
          const files = payload.paths || [];
          if (files.length > 0) {
            void selectPath(files[0]);
          }
        }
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
  }, [selectPath]);

  /* ------------------------------------------------------- requirements */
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

  const effectiveLanguage = language === "auto" ? "auto" : effectiveAsrLanguage(language, script);
  const isAuto = language === "auto";
  const showScript = asrEngine === "tiny" && !isAuto && baseLanguage(language) === "ja";

  const requiredPacks = useMemo(() => {
    const packs: string[] = [];
    if (asrEngine === "tiny") packs.push(...requiredAsrPacks(effectiveLanguage, packList));
    if (!isAuto && target !== "none" && !useStudio) {
      packs.push(...requiredTranslationPacks(baseLanguage(effectiveLanguage), baseLanguage(target), packList));
    }
    return Array.from(new Set(packs));
  }, [effectiveLanguage, isAuto, target, packList, useStudio, asrEngine]);

  const installedIds = useMemo(() => new Set(models.filter((m) => m.installed).map((m) => m.pack.id)), [models]);
  const missingRequired = requiredPacks.filter((id) => !installedIds.has(id));

  /* ------------------------------------------------------------- job run */
  const phasePlan = useMemo<JobPhase[]>(() => {
    const list: JobPhase[] = ["probing", "decodingAudio"];
    if (isAuto) list.push("detectingLanguage");
    list.push("loadingModel", "transcribing");
    if (target !== "none") list.push("translating");
    list.push("done");
    return list;
  }, [isAuto, target]);

  const startJob = async () => {
    if (!path || !media) return;
    setJobError(null);
    setCancelled(false);
    setCancelling(false);
    setLastTranscript(null);
    setJobProgress(null);
    setLastActivePhase("probing");
    setRunning(true);
    const jobId = uid();
    jobIdRef.current = jobId;
    const beam = quality === "fast" ? 1 : quality === "accurate" || quality === "studio" ? 5 : 3;
    const phrases = keywords
      .split(/[,\n;]/)
      .map((s) => s.trim())
      .filter(Boolean)
      .slice(0, 64);
    try {
      const transcript = await api.transcribeFile({
        jobId,
        path,
        language: language === "auto" ? "auto" : asrEngine === "qwen" ? baseLanguage(language) : effectiveLanguage,
        targetLanguage: target,
        bilingual,
        beam,
        threads: settings.live.threads || undefined,
        title: title.trim() || null,
        contextPhrases: phrases,
        whisperModel: asrEngine === "whisper" && whisper ? whisper : undefined,
        qwenModel: asrEngine === "qwen" && qwen ? qwen : undefined,
        studioModel: useStudio ? gguf : undefined,
        saveHistory: true,
      });
      if (!mountedRef.current) return;
      setRunning(false);
      jobIdRef.current = null;
      setLastTranscript(transcript);
      await refreshHistoryStats();
      void loadRecents();
      toast("success", t("import.done.toast"));
      openInEditor(transcript);
    } catch (err) {
      if (!mountedRef.current) return;
      setRunning(false);
      setCancelling(false);
      jobIdRef.current = null;
      const desc = describeError(err, t);
      if (desc.code === "cancelled") {
        setCancelled(true);
        toast("info", t("import.cancelled.toast"));
      } else {
        setJobError(desc);
      }
    }
  };

  const cancelJob = async () => {
    const id = jobIdRef.current;
    if (!id || cancelling) return;
    setCancelling(true);
    try {
      await api.cancelJob(id);
    } catch {
      setCancelling(false);
    }
  };

  const resetSelection = () => {
    if (running) return;
    setPath(null);
    setMedia(null);
    setProbeError(null);
    setJobError(null);
    setCancelled(false);
    setJobProgress(null);
  };

  /* ------------------------------------------------------------- rendering */
  const overall = running ? (jobProgress?.overall ?? jobProgress?.progress ?? 0) : 0;
  const percent = Math.round(Math.max(0, Math.min(1, overall)) * 100);
  const currentPhase: JobPhase = jobProgress?.phase ?? "probing";
  const phaseLabel = jobProgress && (jobProgress.phase === "done" || jobProgress.phase === "failed" || jobProgress.phase === "cancelled")
    ? t(PHASE_KEYS[jobProgress.phase])
    : t(PHASE_KEYS[currentPhase] || "import.progress.title");

  const errorPhase: JobPhase | null = jobError ? lastActivePhase : null;

  const phaseState = (phase: JobPhase, index: number): "done" | "active" | "failed" | "pending" => {
    if (jobError) {
      if (errorPhase && phase === errorPhase) return "failed";
      const errIdx = errorPhase ? phasePlan.indexOf(errorPhase) : -1;
      return index < errIdx ? "done" : "pending";
    }
    if (jobProgress?.phase === "done") return "done";
    const curIdx = phasePlan.indexOf(currentPhase);
    if (curIdx < 0) return "pending";
    if (index < curIdx) return "done";
    if (index === curIdx) return "active";
    return "pending";
  };

  const mediaMeta = media
    ? [
        { label: t("import.meta.format"), value: media.format.toUpperCase() },
        { label: t("import.meta.duration"), value: formatClock(media.durationMs) },
        { label: t("import.meta.size"), value: formatBytes(media.sizeBytes, locale) },
        media.hasVideo && media.width && media.height
          ? { label: t("import.meta.resolution"), value: `${media.width}×${media.height}` }
          : {
              label: t("import.meta.audioTrack"),
              value: media.audioCodec
                ? `${media.audioCodec.toUpperCase()}${media.sampleRate ? ` · ${(media.sampleRate / 1000).toFixed(media.sampleRate % 1000 === 0 ? 0 : 1)} kHz` : ""}`
                : t("common.none"),
            },
      ]
    : [];

  return (
    <div className="page">
      <div className="page-header">
        <div className="page-heading">
          <span className="eyebrow">{t("import.eyebrow")}</span>
          <h1 className="page-title">{t("import.title")}</h1>
          <p className="page-subtitle">{t("import.subtitle")}</p>
        </div>
      </div>

      <div className="import-grid">
        {/* -------------------------------------------------- left column */}
        <div className="stack">
          {!path ? (
            <button
              type="button"
              className={`dropzone${dragOver ? " is-drag" : ""}`}
              onClick={() => void pickFile()}
              aria-label={t("import.drop.button")}
            >
              <span className="dropzone-icon">
                <Upload size={26} strokeWidth={1.7} />
              </span>
              <span className="dropzone-title">{t("import.drop.title")}</span>
              <span className="dropzone-body">{t("import.drop.body")}</span>
              <span className="btn btn-primary" style={{ marginTop: 8, pointerEvents: "none" }}>
                <FolderOpen size={16} />
                {t("import.drop.button")}
              </span>
              <span className="dropzone-or">{t("import.drop.or")}</span>
              <span className="dropzone-formats">
                {["MP3", "WAV", "M4A", "FLAC", "MP4", "MKV", "MOV", "WebM"].map((f) => (
                  <span key={f} className="chip">
                    {f}
                  </span>
                ))}
              </span>
            </button>
          ) : probing ? (
            <div className="card card-pad">
              <div className="media-main">
                <div className="media-icon">
                  <LoaderCircle size={22} className="spin" />
                </div>
                <div style={{ minWidth: 0, flex: 1 }}>
                  <div className="media-name">{fileName(path)}</div>
                  <div className="media-path">{path}</div>
                </div>
              </div>
              <div className="field-hint" style={{ marginTop: 12 }}>
                {t("import.phase.probing")}…
              </div>
            </div>
          ) : probeError ? (
            <div className="card card-pad">
              <div className="callout callout-danger">
                <AlertTriangle size={16} />
                <div>
                  <div className="callout-title">{probeError.title}</div>
                  <div>{probeError.message}</div>
                </div>
              </div>
              <div className="media-path" style={{ marginTop: 10 }}>
                {path}
              </div>
              <div className="row" style={{ marginTop: 14 }}>
                <button type="button" className="btn btn-secondary" onClick={() => void selectPath(path)}>
                  {t("common.retry")}
                </button>
                <button type="button" className="btn btn-ghost" onClick={resetSelection}>
                  {t("import.selected.change")}
                </button>
                <button type="button" className="btn btn-ghost" onClick={() => navigate("settings")}>
                  {t("settings.about.ffmpeg")}
                </button>
              </div>
            </div>
          ) : media ? (
            <>
              <div className="card media-card">
                <div className="media-main">
                  <div className={`media-icon${media.hasVideo ? "" : " is-audio"}`}>
                    {media.hasVideo ? <FileVideo size={23} /> : <FileAudio size={23} />}
                  </div>
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <div className="media-name">{media.fileName || fileName(path)}</div>
                    <div className="media-path">{path}</div>
                  </div>
                  <button type="button" className="btn btn-secondary btn-sm" onClick={() => void pickFile()} disabled={running}>
                    {t("import.selected.change")}
                  </button>
                </div>
                <div className="meta-grid">
                  {mediaMeta.map((m) => (
                    <div key={m.label} className="meta-tile">
                      <div className="meta-label">{m.label}</div>
                      <div className="meta-value">{m.value}</div>
                    </div>
                  ))}
                </div>
              </div>

              <div className="card card-pad">
                <div className="card-title" style={{ marginBottom: 14 }}>
                  <Sparkles size={15} />
                  {t("import.options.title")}
                </div>
                <div className="form-stack">
                  <div className="field">
                    <label className="field-label" htmlFor="import-title">
                      {t("import.options.titleLabel")}
                    </label>
                    <input
                      id="import-title"
                      className="input"
                      value={title}
                      onChange={(e) => setTitle(e.target.value)}
                      placeholder={t("import.options.titlePlaceholder")}
                      disabled={running}
                      maxLength={140}
                    />
                  </div>

                  <div className="form-row">
                    <div className="field">
                      <span className="field-label">{t("import.options.language")}</span>
                      <LanguageSelect
                        value={language === "auto" ? "auto" : baseLanguage(language)}
                        onChange={(v) => setLanguage(v)}
                        includeAuto
                        disabled={running}
                        ariaLabel={t("import.options.language")}
                      />
                    </div>
                    <div className="field">
                      <span className="field-label">{t("import.options.target")}</span>
                      <TargetLanguageSelect value={target} onChange={setTarget} disabled={running} ariaLabel={t("import.options.target")} />
                    </div>
                  </div>

                  {showScript ? (
                    <div className="field">
                      <span className="field-label">{t("import.script.label")}</span>
                      <Segmented
                        block
                        size="sm"
                        value={script}
                        onChange={setScript}
                        options={[
                          { value: "kanji", label: t("live.script.kanji") },
                          { value: "hiragana", label: t("live.script.hiragana") },
                          { value: "katakana", label: t("live.script.katakana") },
                        ]}
                        ariaLabel={t("import.script.label")}
                      />
                    </div>
                  ) : null}

                  {target !== "none" ? (
                    <SwitchRow
                      title={t("import.options.bilingual")}
                      hint={t("live.bilingual.hint")}
                      checked={bilingual}
                      onChange={setBilingual}
                      disabled={running}
                    />
                  ) : null}

                  <div className="field">
                    <span className="field-label">ASR</span>
                    <div className="choice-cards">
                      <button type="button" className={`choice-card${asrEngine === "tiny" ? " is-active" : ""}`}
                        onClick={() => setAsrEngine("tiny")} disabled={running}>
                        <span className="choice-title">TinyASR {asrEngine === "tiny" && <Check size={13} />}</span>
                      </button>
                      <button type="button" title={whisper} className={`choice-card${asrEngine === "whisper" ? " is-active" : ""}`}
                        onClick={() => void selectWhisper()} disabled={running}>
                        <span className="choice-title">faster-whisper {asrEngine === "whisper" ? <Check size={13} /> : <FolderOpen size={13} />}</span>
                        <span className="choice-hint">{whisper ? fileName(whisper) : t("import.whisper.select")}</span>
                      </button>
                      <button type="button" title={qwen} className={`choice-card${asrEngine === "qwen" ? " is-active" : ""}`}
                        onClick={() => void selectQwen()} disabled={running}>
                        <span className="choice-title">Qwen3-ASR {asrEngine === "qwen" ? <Check size={13} /> : <FolderOpen size={13} />}</span>
                        <span className="choice-hint">{qwen ? fileName(qwen) : t("import.qwen.select")}</span>
                      </button>
                    </div>
                    {asrEngine === "whisper" && <span className="field-hint">{t("import.whisper.requirements")}</span>}
                    {asrEngine === "qwen" && <span className="field-hint">{t("import.qwen.requirements")}</span>}
                  </div>

                  <div className="field">
                    <span className="field-label">{t("import.options.quality")}</span>
                    <div className="choice-cards">
                      {(
                        [
                          { key: "fast", title: t("import.options.qualityFast"), hint: t("import.options.qualityFastHint") },
                          { key: "balanced", title: t("import.options.qualityBalanced"), hint: t("import.options.qualityBalancedHint") },
                          { key: "studio", title: "Studio", hint: t("import.studio.hint") },
                          { key: "accurate", title: t("import.options.qualityAccurate"), hint: t("import.options.qualityAccurateHint") },
                        ] as const
                      ).map((q) => (
                        <button
                          key={q.key}
                          type="button"
                          className={`choice-card${quality === q.key ? " is-active" : ""}`}
                          onClick={() => setQuality(q.key)}
                          disabled={running}
                        >
                          <span className="choice-title">
                            {quality === q.key ? <Check size={13} /> : null}
                            {q.title}
                          </span>
                          <span className="choice-hint">{q.hint}</span>
                        </button>
                      ))}
                    </div>
                  </div>

                  {useStudio ? (
                    <div className="field">
                      <span className="field-label">llama.cpp · {t(`settings.translation.device.${settings.translation.device}`)}</span>
                      <button type="button" className="btn btn-secondary" title={gguf} disabled={running} onClick={() => void selectGguf()}>
                        <FolderOpen size={15} /> {gguf ? fileName(gguf) : t("import.studio.select")}
                      </button>
                      <span className="field-hint">{t("import.studio.requirements")}</span>
                    </div>
                  ) : null}

                  <div className="field">
                    <label className="field-label" htmlFor="import-keywords">
                      {t("import.options.keywords")} <span className="muted" style={{ fontWeight: 400 }}>· {t("common.optional")}</span>
                    </label>
                    <input
                      id="import-keywords"
                      className="input"
                      value={keywords}
                      onChange={(e) => setKeywords(e.target.value)}
                      placeholder={t("import.options.keywordsPlaceholder")}
                      disabled={running}
                    />
                    <span className="field-hint">{t("import.options.keywordsHint")}</span>
                  </div>
                </div>
              </div>
            </>
          ) : (
            <div className={`dropzone${dragOver ? " is-drag" : ""}`} onClick={() => void pickFile()}>
              <span className="dropzone-title">{t("import.drop.title")}</span>
            </div>
          )}
        </div>

        {/* ------------------------------------------------- right column */}
        <div className="import-side">
          {running ? (
            <div className="card run-card">
              <div className="progress-head">
                <span className="progress-percent">{percent}%</span>
                <span className="progress-caption">{phaseLabel}</span>
              </div>
              <ProgressBar value={overall} />
              <div className="field-hint" style={{ marginTop: 8, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                {fileName(path || "")}
              </div>
              <div className="phase-list">
                {phasePlan.filter((p) => p !== "done").map((phase, i) => {
                  const st = phaseState(phase, i);
                  return (
                    <div key={phase} className={`phase-item is-${st}`}>
                      <span className="phase-icon">
                        {st === "done" ? <Check size={12} strokeWidth={2.6} /> : st === "active" ? <LoaderCircle size={12} className="spin" /> : st === "failed" ? <AlertTriangle size={12} /> : null}
                      </span>
                      <span>{t(PHASE_KEYS[phase])}</span>
                      {st === "active" && jobProgress ? (
                        <span className="phase-step">{Math.round((jobProgress.progress || 0) * 100)}%</span>
                      ) : null}
                    </div>
                  );
                })}
              </div>
              {jobProgress?.message ? <div className="progress-detail">{jobProgress.message}</div> : null}
              <div className="run-actions">
                <button type="button" className="btn btn-secondary btn-block" onClick={() => void cancelJob()} disabled={cancelling}>
                  {cancelling ? <LoaderCircle size={15} className="spin" /> : null}
                  {t("import.progress.cancel")}
                </button>
              </div>
            </div>
          ) : jobError ? (
            <div className="card run-card">
              <div className="error-icon" style={{ marginBottom: 12 }}>
                <AlertTriangle size={24} />
              </div>
              <div className="run-card-title">{jobError.title}</div>
              <div className="run-card-body">{jobError.message}</div>
              <div className="run-actions">
                {jobError.code === "cancelled" ? null : (
                  <button type="button" className="btn btn-primary" onClick={() => void startJob()}>
                    {t("import.error.retry")}
                  </button>
                )}
                <button type="button" className="btn btn-secondary" onClick={() => navigate("models")}>
                  {t("import.error.models")}
                </button>
              </div>
            </div>
          ) : (
            <div className="card run-card">
              <div className="run-card-title">{t("import.run.title")}</div>
              <div className="run-card-body">
                {media
                  ? t("import.run.summary", {
                      duration: formatClock(media.durationMs),
                      language: language === "auto" ? t("live.language.auto") : languageName(baseLanguage(language), locale, languages),
                    })
                  : t("import.drop.body")}
              </div>

              {cancelled ? (
                <div className="callout" style={{ marginTop: 14 }}>
                  <Info size={15} />
                  {t("import.phase.cancelled")}
                </div>
              ) : null}

              {media ? (
                <div style={{ marginTop: 16 }}>
                  {missingRequired.length > 0 ? (
                    <RequirementList
                      packs={requiredPacks}
                      onManage={() => navigate("models")}
                      readyTitleKey="import.requirements.ready"
                      missingTitleKey="import.requirements.missing"
                      manageKey="import.requirements.manage"
                    />
                  ) : (
                    <div className="callout callout-success">
                      <CheckCircle2 size={16} />
                      <div>{t("import.requirements.ready")}</div>
                    </div>
                  )}
                  {isAuto && target !== "none" ? (
                    <div className="callout" style={{ marginTop: 10 }}>
                      <Info size={15} />
                      <div>{t("live.requirements.translationNote")}</div>
                    </div>
                  ) : null}
                  <div className="run-actions">
                    <button
                      type="button"
                      className="btn btn-primary btn-lg btn-block"
                      disabled={(useStudio && !gguf) || (asrEngine === "qwen" && !qwen) || missingRequired.length > 0 || probing || !media || !info.ffmpeg}
                      onClick={() => void startJob()}
                    >
                      <Sparkles size={17} />
                      {t("import.start")}
                    </button>
                    {!info.ffmpeg ? (
                      <div className="field-error" style={{ marginTop: 4 }}>
                        {t("errors.ffmpeg_missing.title")} — {t("settings.about.ffmpegMissing")}
                      </div>
                    ) : null}
                  </div>
                </div>
              ) : null}
            </div>
          )}

          <div className="card tips-card">
            <div className="tip-row">
              <FileText size={15} />
              <span>{t("import.tip.formats")}</span>
            </div>
            <div className="tip-row">
              <Sparkles size={15} />
              <span>{t("import.tip.ffmpeg")}</span>
            </div>
            <div className="tip-row">
              <Languages size={15} />
              <span>{t("import.tip.offline")}</span>
            </div>
          </div>

          <div className="card card-pad">
            <div className="card-title" style={{ marginBottom: 10 }}>
              <Clock size={15} />
              {t("import.recent.title")}
            </div>
            {recents.length === 0 ? (
              <div className="field-hint">{t("import.recent.empty")}</div>
            ) : (
              <div className="recent-list">
                {recents.map((item) => (
                  <button key={item.id} type="button" className="recent-row" onClick={() => void openRecent(item)}>
                    <span className="recent-row-icon">
                      {item.sourceKind === "live" ? <Clock size={15} /> : item.hasMedia ? <FileVideo size={15} /> : <FileAudio size={15} />}
                    </span>
                    <span className="recent-row-main">
                      <span className="recent-row-title">{item.title}</span>
                      <span className="recent-row-meta">
                        {formatClock(item.durationMs)} · {formatRelative(item.updatedAt, locale)} · {t("history.segmentsCount", { count: item.segmentCount })}
                      </span>
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
