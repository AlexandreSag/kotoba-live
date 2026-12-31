import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  CircleCheck,
  Film,
  FolderOpen,
  LoaderCircle,
  Sparkles,
} from "lucide-react";
import { useApp } from "../state/AppContext";
import { api } from "../lib/api";
import { describeError, type DescribedError } from "../lib/errors";
import { fileStem, uid } from "../lib/format";
import type { ContentMode, JobProgress, Transcript } from "../lib/types";
import { Modal, ProgressBar, Select } from "./ui";

type BurnState = "idle" | "running" | "done" | "error";

const QUALITIES: { crf: number; preset: string; labelKey: string }[] = [
  { crf: 18, preset: "slow", labelKey: "editor.burn.qualityHigh" },
  { crf: 20, preset: "medium", labelKey: "editor.burn.qualityBalanced" },
  { crf: 24, preset: "fast", labelKey: "editor.burn.qualityLight" },
];

function buildDefaultOutput(mediaPath: string, suffix: string): string {
  const sep = mediaPath.includes("\\") ? "\\" : "/";
  const idx = mediaPath.lastIndexOf(sep);
  const dir = idx >= 0 ? mediaPath.slice(0, idx + 1) : "";
  const stem = fileStem(mediaPath) || "video";
  return `${dir}${stem}${suffix}.mp4`;
}

export function BurnModal({
  open,
  onClose,
  transcript,
}: {
  open: boolean;
  onClose: () => void;
  transcript: Transcript;
}) {
  const { t, settings, info } = useApp();
  const mediaPath = transcript.mediaPath || "";
  const hasTranslation = useMemo(
    () => transcript.segments.some((s) => (s.translation || "").trim().length > 0),
    [transcript.segments],
  );

  const [mode, setMode] = useState<ContentMode>(transcript.bilingual && hasTranslation ? "bilingual" : "source");
  const [crf, setCrf] = useState(20);
  const [encoder, setEncoder] = useState("cpu");
  const [outputPath, setOutputPath] = useState("");
  const [state, setState] = useState<BurnState>("idle");
  const [progress, setProgress] = useState(0);
  const [resultPath, setResultPath] = useState<string | null>(null);
  const [error, setError] = useState<DescribedError | null>(null);
  const [validation, setValidation] = useState<string | null>(null);
  const jobIdRef = useRef<string | null>(null);

  const isMac = info.os === "macos";
  const encoderOptions = useMemo(() => {
    const list = [{ value: "cpu", label: t("editor.burn.encoderCpu") }];
    if (isMac) {
      list.push({ value: "videotoolbox", label: t("editor.burn.encoderVideotoolbox") });
    } else {
      list.push({ value: "nvenc", label: t("editor.burn.encoderNvenc") });
      list.push({ value: "qsv", label: t("editor.burn.encoderQsv") });
      list.push({ value: "amf", label: t("editor.burn.encoderAmf") });
    }
    return list;
  }, [isMac, t]);

  useEffect(() => {
    if (!open) return;
    setState("idle");
    setProgress(0);
    setResultPath(null);
    setError(null);
    setValidation(null);
    setCrf(20);
    setEncoder("cpu");
    setMode(transcript.bilingual && hasTranslation ? "bilingual" : "source");
    setOutputPath(mediaPath ? buildDefaultOutput(mediaPath, t("editor.burn.defaultSuffix")) : "");
  }, [open, mediaPath, hasTranslation, transcript.bilingual, t]);

  useEffect(() => {
    if (!open) return;
    let unlisten: (() => void) | undefined;
    let disposed = false;
    listen<JobProgress>("job://progress", (e) => {
      if (!jobIdRef.current || e.payload.jobId !== jobIdRef.current) return;
      const p = e.payload;
      if (p.phase === "encoding") setProgress(p.overall ?? p.progress ?? 0);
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
  }, [open]);

  const modes: { value: ContentMode; label: string; hint: string; disabled: boolean }[] = [
    {
      value: "bilingual",
      label: t("editor.export.bilingual"),
      hint: t("common.original") + " + " + t("common.translation"),
      disabled: !hasTranslation,
    },
    { value: "source", label: t("editor.export.original"), hint: t("common.original"), disabled: false },
    { value: "translation", label: t("editor.export.translation"), hint: t("common.translation"), disabled: !hasTranslation },
  ];

  const chooseOutput = async () => {
    try {
      const chosen = await saveDialog({
        title: t("editor.burn.output"),
        defaultPath: outputPath || "video.mp4",
        filters: [
          { name: "MP4", extensions: ["mp4"] },
          { name: "MKV", extensions: ["mkv"] },
          { name: "MOV", extensions: ["mov"] },
        ],
      });
      if (typeof chosen === "string" && chosen) {
        setOutputPath(/\.(mp4|mkv|mov|webm|avi)$/i.test(chosen) ? chosen : `${chosen}.mp4`);
      }
    } catch {
      /* dialog cancelled */
    }
  };

  const startBurn = useCallback(async () => {
    setValidation(null);
    setError(null);
    const out = outputPath.trim();
    if (!out) {
      setValidation(t("editor.burn.outputRequired"));
      return;
    }
    if (!mediaPath) return;
    const normalize = (p: string) => p.replace(/\\/g, "/").toLowerCase();
    if (normalize(out) === normalize(mediaPath)) {
      setValidation(t("editor.burn.sameFile"));
      return;
    }
    const q = QUALITIES.find((x) => x.crf === crf) || QUALITIES[1];
    const jobId = uid();
    jobIdRef.current = jobId;
    setState("running");
    setProgress(0);
    try {
      const result = await api.burnSubtitles({
        jobId,
        inputPath: mediaPath,
        outputPath: out,
        transcript,
        style: settings.subtitleStyle,
        contentMode: mode,
        crf: q.crf,
        preset: q.preset,
        hardwareEncoder: encoder === "cpu" ? null : encoder,
        bilingual: transcript.bilingual,
      });
      jobIdRef.current = null;
      setResultPath(result);
      setState("done");
    } catch (err) {
      jobIdRef.current = null;
      const desc = describeError(err, t);
      setError(desc);
      setState("error");
    }
  }, [outputPath, mediaPath, crf, mode, encoder, transcript, settings.subtitleStyle, t]);

  const cancelBurn = async () => {
    const id = jobIdRef.current;
    if (!id) return;
    try {
      await api.cancelJob(id);
    } catch {
      /* ignore */
    }
  };

  const percent = Math.round(Math.max(0, Math.min(1, progress)) * 100);
  const busy = state === "running";

  return (
    <Modal
      open={open}
      onClose={busy ? () => {} : onClose}
      dismissable={!busy}
      wide
      title={t("editor.burn.dialogTitle")}
      subtitle={t("editor.burn.dialogSubtitle")}
      footer={
        state === "done" ? (
          <>
            {resultPath ? (
              <button type="button" className="btn btn-secondary modal-footer-left" onClick={() => void api.revealInFolder(resultPath).catch(() => {})}>
                <FolderOpen size={15} />
                {t("editor.burn.reveal")}
              </button>
            ) : null}
            <button type="button" className="btn btn-primary" onClick={onClose}>
              {t("editor.burn.another")}
            </button>
          </>
        ) : busy ? (
          <>
            <button type="button" className="btn btn-secondary" onClick={() => void cancelBurn()}>
              {t("import.progress.cancel")}
            </button>
          </>
        ) : (
          <>
            <button type="button" className="btn btn-secondary" onClick={onClose}>
              {t("common.cancel")}
            </button>
            <button type="button" className="btn btn-primary" onClick={() => void startBurn()} disabled={!mediaPath}>
              <Sparkles size={15} />
              {state === "error" ? t("common.retry") : t("editor.burn.start")}
            </button>
          </>
        )
      }
    >
      {state === "running" ? (
        <div style={{ padding: "10px 0 12px" }}>
          <div className="row" style={{ gap: 12, marginBottom: 14 }}>
            <div className="status-pill is-live" style={{ height: 28 }}>
              <LoaderCircle size={13} className="spin" />
              {t("editor.burn.progress")}
            </div>
            <span className="progress-caption" style={{ marginLeft: "auto", fontFamily: "var(--font-mono)" }}>
              {percent}%
            </span>
          </div>
          <ProgressBar value={progress} />
          <div className="field-hint" style={{ marginTop: 12 }}>
            {t("editor.burn.encoding")}
          </div>
          <div className="path-box" style={{ marginTop: 10 }}>
            {outputPath}
          </div>
        </div>
      ) : state === "done" ? (
        <div style={{ padding: "8px 0 14px", textAlign: "center", display: "flex", flexDirection: "column", alignItems: "center", gap: 8 }}>
          <div className="finished-icon">
            <CheckCircle2 size={28} />
          </div>
          <div className="finished-title">{t("editor.burn.done")}</div>
          <div className="finished-summary">{t("editor.burn.doneHint")}</div>
          {resultPath ? (
            <div className="path-box" style={{ marginTop: 10, maxWidth: "100%" }}>
              {resultPath}
            </div>
          ) : null}
        </div>
      ) : (
        <>
          <div className="field">
            <span className="field-label">{t("editor.burn.content")}</span>
            <div className="choice-cards">
              {modes.map((m) => (
                <button
                  key={m.value}
                  type="button"
                  className={`choice-card${mode === m.value ? " is-active" : ""}`}
                  onClick={() => setMode(m.value)}
                  disabled={m.disabled || !mediaPath}
                >
                  <span className="choice-title">
                    {mode === m.value ? <Check size={13} /> : null}
                    {m.label}
                  </span>
                  <span className="choice-hint">{m.hint}</span>
                </button>
              ))}
            </div>
          </div>

          <div className="field" style={{ marginTop: 16 }}>
            <span className="field-label">{t("editor.burn.quality")}</span>
            <div className="choice-cards">
              {QUALITIES.map((q) => (
                <button
                  key={q.crf}
                  type="button"
                  className={`choice-card${crf === q.crf ? " is-active" : ""}`}
                  onClick={() => setCrf(q.crf)}
                  disabled={!mediaPath}
                >
                  <span className="choice-title">
                    {crf === q.crf ? <Check size={13} /> : null}
                    {t(q.labelKey)}
                  </span>
                </button>
              ))}
            </div>
          </div>

          <div className="field" style={{ marginTop: 16 }}>
            <span className="field-label">{t("editor.burn.encoder")}</span>
            <Select
              value={encoder}
              options={encoderOptions}
              onChange={setEncoder}
              disabled={!mediaPath}
              ariaLabel={t("editor.burn.encoder")}
            />
            <span className="field-hint">{t("editor.burn.encoderHint")}</span>
          </div>

          <div className="field" style={{ marginTop: 16 }}>
            <span className="field-label">{t("editor.burn.output")}</span>
            <div className="row" style={{ gap: 8 }}>
              <input
                className="input"
                style={{ fontFamily: "var(--font-mono)", fontSize: 12 }}
                value={outputPath}
                onChange={(e) => setOutputPath(e.target.value)}
                spellCheck={false}
                aria-label={t("editor.burn.output")}
              />
              <button type="button" className="btn btn-secondary" onClick={() => void chooseOutput()}>
                {t("editor.burn.choose")}
              </button>
            </div>
          </div>

          {!mediaPath ? (
            <div className="callout callout-warning" style={{ marginTop: 14 }}>
              <Film size={15} />
              <div>{t("editor.burn.videoOnly")}</div>
            </div>
          ) : null}

          {validation ? <div className="field-error" style={{ marginTop: 10 }}>{validation}</div> : null}

          {error ? (
            <div className="callout callout-danger" style={{ marginTop: 14 }}>
              {error.code === "cancelled" ? <CircleCheck size={15} /> : <AlertTriangle size={15} />}
              <div>
                <div className="callout-title">{error.title}</div>
                <div>{error.message}</div>
              </div>
            </div>
          ) : null}
        </>
      )}
    </Modal>
  );
}
