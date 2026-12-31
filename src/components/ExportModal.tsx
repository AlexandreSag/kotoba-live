import { useEffect, useMemo, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, Check, Download, FileText } from "lucide-react";
import { useApp } from "../state/AppContext";
import { api } from "../lib/api";
import { describeError, type DescribedError } from "../lib/errors";
import { fileStem } from "../lib/format";
import type { ContentMode, ExportFormat, Transcript } from "../lib/types";
import { Modal, Spinner } from "./ui";

const FORMATS: { value: ExportFormat; label: string; ext: string; name: string; hintKey?: string }[] = [
  { value: "srt", label: "SRT", ext: "srt", name: "SubRip" },
  { value: "vtt", label: "VTT", ext: "vtt", name: "WebVTT" },
  { value: "txt", label: "TXT", ext: "txt", name: "TXT", hintKey: "editor.export.fmtTxt" },
  { value: "json", label: "JSON", ext: "json", name: "JSON", hintKey: "editor.export.fmtJson" },
];

export function ExportModal({
  open,
  onClose,
  transcript,
}: {
  open: boolean;
  onClose: () => void;
  transcript: Transcript;
}) {
  const { t, toast } = useApp();
  const hasTranslation = useMemo(
    () => transcript.segments.some((s) => (s.translation || "").trim().length > 0),
    [transcript.segments],
  );
  const defaultMode: ContentMode = transcript.bilingual && hasTranslation ? "bilingual" : "source";
  const [format, setFormat] = useState<ExportFormat>("srt");
  const [mode, setMode] = useState<ContentMode>(defaultMode);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<DescribedError | null>(null);

  useEffect(() => {
    if (open) {
      setError(null);
      setBusy(false);
      setMode(defaultMode);
    }
  }, [open, defaultMode]);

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

  const doExport = async () => {
    setError(null);
    setBusy(true);
    try {
      const fmt = FORMATS.find((f) => f.value === format)!;
      const base = fileStem(transcript.title || t("editor.untitled")).replace(/[\\/:*?"<>|]+/g, "").trim() || t("editor.export.defaultName");
      const suffix = mode === "bilingual" ? t("editor.export.suffixBilingual") : mode === "translation" ? t("editor.export.suffixTranslation") : "";
      const suggested = `${base}${suffix}.${fmt.ext}`;
      const chosen = await saveDialog({
        title: t("editor.export.title"),
        defaultPath: suggested,
        filters: [{ name: fmt.name, extensions: [fmt.ext] }],
      });
      if (!chosen) {
        setBusy(false);
        return;
      }
      let outPath = chosen;
      const extSuffix = `.${fmt.ext}`;
      // Some native dialogs append the filter extension even when the typed name already has it.
      if (outPath.toLowerCase().endsWith(extSuffix + extSuffix)) outPath = outPath.slice(0, -extSuffix.length);
      if (!outPath.toLowerCase().endsWith(extSuffix)) outPath += extSuffix;
      const written = await api.exportTranscript(transcript, format, mode, outPath);
      toast("success", t("editor.export.success", { path: written }));
      setBusy(false);
      onClose();
    } catch (err) {
      setError(describeError(err, t));
      setBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={busy ? () => {} : onClose}
      dismissable={!busy}
      title={t("editor.export.title")}
      subtitle={t("editor.export.subtitle")}
      footer={
        <>
          <button type="button" className="btn btn-secondary" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn btn-primary" onClick={() => void doExport()} disabled={busy}>
            {busy ? <Spinner size={15} /> : <Download size={15} />}
            {t("editor.export.button")}
          </button>
        </>
      }
    >
      <div className="field">
        <span className="field-label">{t("editor.export.format")}</span>
        <div className="choice-cards" style={{ gridTemplateColumns: "repeat(4, minmax(0, 1fr))" }}>
          {FORMATS.map((f) => (
            <button
              key={f.value}
              type="button"
              className={`choice-card${format === f.value ? " is-active" : ""}`}
              onClick={() => setFormat(f.value)}
              disabled={busy}
            >
              <span className="choice-title">
                {format === f.value ? <Check size={13} /> : null}
                {f.label}
              </span>
              <span className="choice-hint">{f.hintKey ? t(f.hintKey) : f.name}</span>
            </button>
          ))}
        </div>
      </div>

      <div className="field" style={{ marginTop: 16 }}>
        <span className="field-label">{t("editor.export.content")}</span>
        <div className="choice-cards">
          {modes.map((m) => (
            <button
              key={m.value}
              type="button"
              className={`choice-card${mode === m.value ? " is-active" : ""}`}
              onClick={() => setMode(m.value)}
              disabled={busy || m.disabled}
            >
              <span className="choice-title">
                {mode === m.value ? <Check size={13} /> : null}
                {m.label}
              </span>
              <span className="choice-hint">{m.hint}</span>
            </button>
          ))}
        </div>
        {!hasTranslation ? (
          <div className="callout" style={{ marginTop: 10 }}>
            <FileText size={15} />
            <div>{t("editor.export.noTranslation")}</div>
          </div>
        ) : null}
      </div>

      {error ? (
        <div className="callout callout-danger" style={{ marginTop: 14 }}>
          <AlertTriangle size={15} />
          <div>
            <div className="callout-title">{error.title}</div>
            <div>{error.message}</div>
          </div>
        </div>
      ) : null}
    </Modal>
  );
}
