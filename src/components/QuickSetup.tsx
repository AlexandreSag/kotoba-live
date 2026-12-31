import { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowRight,
  Check,
  CheckCircle2,
  CircleAlert,
  Download,
  LoaderCircle,
  RefreshCw,
} from "lucide-react";
import { modelDisplayName, useApp } from "../state/AppContext";
import { ProgressBar } from "./ui";
import { baseLanguage, formatBytes, formatPercent, languageName } from "../lib/format";
import { defaultSetupSelection, packDownloadBytes, planSetup, setupLanguages } from "../lib/setup";
import type { ModelStatus } from "../lib/types";

/** Native names shown prominently on the language tiles. */
const NATIVE_LABELS: Record<string, string> = {
  fr: "Français",
  en: "English",
  ja: "日本語",
  es: "Español",
  de: "Deutsch",
  zh: "中文",
  ru: "Русский",
};

const FALLBACK_LANGUAGES = ["fr", "en", "ja", "es", "de", "zh", "ru"];

export interface QuickSetupContentProps {
  /** Called from the final "Get started" button after a successful installation. */
  onFinish?: () => void;
  /** When provided, shows a discreet "Later" action while idle (onboarding). */
  onDismiss?: () => void;
  /** Notifies the host when a download batch starts or stops (used to lock the modal). */
  onRunningChange?: (running: boolean) => void;
}

export function QuickSetupContent({ onFinish, onDismiss, onRunningChange }: QuickSetupContentProps) {
  const { t, locale, languages, models, installModel, cancelModel, translationLanguages } = useApp();

  const available = useMemo(() => {
    const codes = translationLanguages.length
      ? translationLanguages
      : FALLBACK_LANGUAGES;
    const fallback = models
      .filter((m) => m.pack.category === "translation")
      .flatMap((m) => [m.pack.sourceLanguage || "", m.pack.targetLanguage || ""])
      .filter(Boolean);
    const merged = codes.length >= 2 ? codes : fallback.length ? fallback : FALLBACK_LANGUAGES;
    return setupLanguages(merged);
  }, [translationLanguages, models]);

  const [selected, setSelected] = useState<string[]>(() => defaultSetupSelection(locale, available));
  const [running, setRunning] = useState(false);
  const [completed, setCompleted] = useState(false);
  const [failedPack, setFailedPack] = useState<string | null>(null);
  const [activePack, setActivePack] = useState<string | null>(null);
  const [runIds, setRunIds] = useState<string[]>([]);
  const [runTotal, setRunTotal] = useState(0);

  const modelsRef = useRef(models);
  modelsRef.current = models;
  const mountedRef = useRef(true);
  const cancelRequested = useRef(false);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (!selected.length && available.length) {
      setSelected(defaultSetupSelection(locale, available));
    }
    // Only fill an empty selection once the catalogue is known.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [available]);

  useEffect(() => {
    onRunningChange?.(running);
  }, [running, onRunningChange]);

  const byId = useMemo(() => new Map(models.map((model) => [model.pack.id, model])), [models]);
  const plan = useMemo(() => planSetup(selected, models), [selected, models]);
  const todo = plan.all.filter((id) => !byId.get(id)?.installed);
  const todoBytes = todo.reduce((acc, id) => {
    const model = byId.get(id);
    return acc + (model ? packDownloadBytes(model) : 0);
  }, 0);

  /**
   * Single batched install. We keep the event-driven `installModel` promise so each
   * pack reaches a terminal state before starting the next one.
   */
  const start = async () => {
    if (running || !selected.length) return;
    const queue = plan.all.filter(
      (id) => !modelsRef.current.find((m) => m.pack.id === id)?.installed,
    );
    if (!queue.length) {
      setCompleted(true);
      return;
    }
    const total = queue.reduce((acc, id) => {
      const model = modelsRef.current.find((m) => m.pack.id === id);
      return acc + (model ? packDownloadBytes(model) : 0);
    }, 0);
    cancelRequested.current = false;
    setRunIds(queue);
    setRunTotal(total);
    setRunning(true);
    setCompleted(false);
    setFailedPack(null);

    for (const id of queue) {
      if (cancelRequested.current) break;
      if (modelsRef.current.find((m) => m.pack.id === id)?.installed) continue;
      setActivePack(id);
      const ok = await installModel(id);
      if (!mountedRef.current) return;
      if (cancelRequested.current) break;
      if (!ok) {
        setActivePack(null);
        setRunning(false);
        setFailedPack(id);
        return;
      }
    }
    if (!mountedRef.current) return;
    setActivePack(null);
    setRunning(false);
    if (!cancelRequested.current) {
      setCompleted(true);
    }
  };

  const cancel = () => {
    cancelRequested.current = true;
    if (activePack) cancelModel(activePack);
  };

  const toggle = (code: string) => {
    if (running) return;
    setCompleted(false);
    setFailedPack(null);
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(code)) next.delete(code);
      else next.add(code);
      return setupLanguages(available.filter((candidate) => next.has(candidate)));
    });
  };

  let doneBytes = 0;
  for (const id of runIds) {
    const model = byId.get(id);
    if (!model) continue;
    const size = packDownloadBytes(model);
    if (model.installed) {
      doneBytes += size;
    } else if (
      model.progress &&
      (model.progress.state === "downloading" ||
        model.progress.state === "verifying" ||
        model.progress.state === "extracting")
    ) {
      doneBytes += Math.min(size, model.progress.downloadedBytes);
    }
  }
  const overall = runTotal > 0 ? Math.min(1, doneBytes / runTotal) : 0;
  const activeModel = activePack ? byId.get(activePack) : undefined;
  const failedModel = failedPack ? byId.get(failedPack) : undefined;
  const failedName = failedModel ? modelDisplayName(failedModel.pack, locale, languages) : "";

  const groups = [
    { key: "engine", labelKey: "setup.plan.group.engine", ids: plan.engine },
    { key: "asr", labelKey: "setup.plan.group.asr", ids: plan.asr },
    { key: "translation", labelKey: "setup.plan.group.translation", ids: plan.translation },
  ];

  if (completed) {
    return (
      <div className="setup">
        <div className="setup-done">
          <div className="setup-done-icon">
            <CheckCircle2 size={26} strokeWidth={2.1} />
          </div>
          <div className="setup-done-title">{t("setup.done.title")}</div>
          <div className="setup-done-body">{t("setup.done.body")}</div>
          <div className="setup-done-actions">
            <button type="button" className="btn btn-primary btn-lg" onClick={() => onFinish?.()}>
              {t("setup.start")}
              <ArrowRight size={15} />
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="setup">
      <div className="setup-section">
        <div className="setup-section-head">
          <span className="field-label">{t("setup.languages.label")}</span>
          <span className="setup-hint">{t("setup.languages.hint")}</span>
        </div>
        <div className="setup-langs" role="group" aria-label={t("setup.languages.label")}>
          {available.map((code) => {
            const isSelected = selected.includes(code);
            const native = NATIVE_LABELS[baseLanguage(code)] || languageName(code, locale, languages);
            const localized = languageName(code, locale, languages);
            const showLocalized = localized.toLowerCase() !== native.toLowerCase();
            return (
              <button
                key={code}
                type="button"
                className={`setup-lang${isSelected ? " is-selected" : ""}`}
                aria-pressed={isSelected}
                disabled={running}
                onClick={() => toggle(code)}
              >
                <span className="setup-lang-mark" aria-hidden="true">
                  {baseLanguage(code).toUpperCase()}
                </span>
                <span className="setup-lang-text">
                  <span className="setup-lang-native">{native}</span>
                  {showLocalized ? <span className="setup-lang-local">{localized}</span> : null}
                </span>
                <span className="setup-lang-check" aria-hidden="true">
                  {isSelected ? <Check size={12} strokeWidth={3} /> : null}
                </span>
              </button>
            );
          })}
        </div>
      </div>

      <div className="setup-section">
        <div className="setup-section-head">
          <span className="field-label">{t("setup.plan.title")}</span>
          <span className="setup-hint">{t("setup.plan.hint")}</span>
        </div>
        <div className="setup-plan">
          {groups.map((group) =>
            group.ids.length ? (
              <div className="setup-group" key={group.key}>
                <div className="setup-group-title">{t(group.labelKey)}</div>
                {group.ids.map((id) => (
                  <SetupRow key={id} model={byId.get(id)} />
                ))}
              </div>
            ) : null,
          )}
        </div>
      </div>

      {failedPack ? (
        <div className="setup-error" role="alert">
          <CircleAlert size={16} />
          <div>{t("setup.failedMessage", { name: failedName })}</div>
        </div>
      ) : null}

      {running ? (
        <div className="setup-run">
          <div className="setup-run-head">
            <span className="setup-run-label">
              {t("setup.installing")}
              {activeModel ? (
                <span className="setup-run-file">
                  {modelDisplayName(activeModel.pack, locale, languages)}
                </span>
              ) : null}
            </span>
            <span className="setup-run-percent">{formatPercent(overall, locale)}</span>
          </div>
          <ProgressBar value={overall} />
          <div className="setup-run-foot">
            <span>
              {formatBytes(doneBytes, locale)} / {formatBytes(runTotal, locale)}
            </span>
            <button type="button" className="btn btn-secondary btn-sm" onClick={cancel}>
              {t("common.cancel")}
            </button>
          </div>
        </div>
      ) : (
        <div className="setup-actions">
          <div className="setup-total">
            {!selected.length
              ? t("setup.languages.hint")
              : todo.length > 0
                ? t("setup.total", { count: todo.length, size: formatBytes(todoBytes, locale) })
                : t("setup.total.none")}
          </div>
          <div className="setup-buttons">
            {onDismiss ? (
              <button type="button" className="btn btn-ghost" onClick={onDismiss}>
                {t("setup.later")}
              </button>
            ) : null}
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => void start()}
              disabled={!selected.length || todo.length === 0}
            >
              {failedPack ? <RefreshCw size={15} /> : <Download size={15} />}
              {failedPack ? t("common.retry") : t("setup.install")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

function SetupRow({ model }: { model: ModelStatus | undefined }) {
  const { t, locale, languages } = useApp();
  if (!model) return null;
  const name = modelDisplayName(model.pack, locale, languages);
  const size = formatBytes(packDownloadBytes(model), locale);
  const progress = model.progress;
  const isActive =
    !model.installed &&
    progress &&
    (progress.state === "downloading" ||
      progress.state === "verifying" ||
      progress.state === "extracting");
  const isFailed = !model.installed && progress?.state === "failed";

  let state: React.ReactNode = null;
  if (model.installed) {
    state = (
      <span className="setup-row-state is-done">
        <Check size={13} strokeWidth={2.6} />
        {t("setup.plan.installed")}
      </span>
    );
  } else if (isActive && progress) {
    const label =
      progress.state === "downloading"
        ? `${t("setup.plan.downloading")} ${formatPercent(progress.percent, locale)}`
        : progress.state === "verifying"
          ? t("models.card.verifying")
          : t("models.card.extracting");
    state = (
      <span className="setup-row-state is-active">
        <LoaderCircle size={13} className="spin" />
        {label}
      </span>
    );
  } else if (isFailed) {
    state = (
      <span className="setup-row-state is-error">
        <CircleAlert size={13} />
        {t("setup.plan.failed")}
      </span>
    );
  }

  return (
    <div className="setup-row">
      <span className="setup-row-name">{name}</span>
      <span className="setup-row-size">{size}</span>
      {state}
    </div>
  );
}
