import { useEffect, useMemo, useRef, useState } from "react";
import {
  AudioLines,
  AudioWaveform,
  CheckCircle2,
  Download,
  FolderOpen,
  Globe,
  Info,
  Languages,
  LoaderCircle,
  Pilcrow,
  RefreshCw,
  Search,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { useApp, modelDisplayName } from "../state/AppContext";
import { ConfirmDialog, Modal, ProgressBar, Segmented, Spinner } from "../components/ui";
import { QuickSetupContent } from "../components/QuickSetup";
import { api } from "../lib/api";
import { baseLanguage, formatBytes, formatPercent, languageName } from "../lib/format";
import type { ModelCategory, ModelStatus } from "../lib/types";

type Filter = "all" | "installed" | "available";

const ENGINE_ICONS: Record<string, typeof AudioWaveform> = {
  "engine-vad": AudioWaveform,
  "engine-lid": Globe,
  "engine-para": Pilcrow,
};

export function ModelsPage() {
  const app = useApp();
  const {
    t,
    locale,
    languages,
    models,
    info,
    installModel,
    cancelModel,
    removeModel,
    navigate,
  } = app;
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [removeTarget, setRemoveTarget] = useState<ModelStatus | null>(null);
  const [removing, setRemoving] = useState(false);
  const [setupOpen, setSetupOpen] = useState(false);
  const [setupRunning, setSetupRunning] = useState(false);
  const [welcomeVisible, setWelcomeVisible] = useState(false);
  const welcomeInit = useRef(false);

  // Show the onboarding panel once, on the first load where nothing is installed yet.
  useEffect(() => {
    if (welcomeInit.current || models.length === 0) return;
    welcomeInit.current = true;
    setWelcomeVisible(models.every((m) => !m.installed));
  }, [models]);

  const installedCount = models.filter((m) => m.installed).length;
  const installedBytes = models.reduce((acc, m) => acc + (m.installed ? m.installedBytes || m.pack.files.reduce((a, f) => a + f.sizeBytes, 0) : 0), 0);
  const totalBytes = models.reduce((acc, m) => acc + m.pack.files.reduce((a, f) => a + f.sizeBytes, 0), 0);
  const usedRatio = totalBytes > 0 ? Math.min(1, installedBytes / totalBytes) : 0;

  const searchIndex = useMemo(() => {
    const map = new Map<string, string>();
    for (const m of models) {
      const p = m.pack;
      const parts: string[] = [p.id, p.name, p.description, p.engine || "", p.sourceLanguage || "", p.targetLanguage || ""];
      for (const code of p.languages) {
        parts.push(code, languageName(baseLanguage(code), locale, languages), languageName(baseLanguage(code), "en", languages));
      }
      if (p.category === "engine") {
        const key = p.id.replace(/^engine-/, "");
        parts.push(t(`models.engine.${key}.name`), t(`models.engine.${key}.desc`));
      }
      if (p.category === "asr") {
        parts.push("speech asr transcription tinyasr");
      }
      if (p.category === "translation") {
        parts.push("translation translate", languageName(p.sourceLanguage || "", locale, languages), languageName(p.targetLanguage || "", locale, languages));
      }
      map.set(p.id, parts.join(" ").toLowerCase());
    }
    return map;
  }, [models, locale, languages, t]);

  const q = query.trim().toLowerCase();
  const matches = (m: ModelStatus): boolean => {
    if (filter === "installed" && !m.installed) return false;
    if (filter === "available" && m.installed) return false;
    if (q && !(searchIndex.get(m.pack.id) || "").includes(q)) return false;
    return true;
  };

  const sections: { category: ModelCategory; titleKey: string; descKey: string; icon: typeof AudioLines; tone: string }[] = [
    { category: "engine", titleKey: "models.section.engine", descKey: "models.section.engineDesc", icon: ShieldCheck, tone: "is-engine" },
    { category: "asr", titleKey: "models.section.asr", descKey: "models.section.asrDesc", icon: AudioLines, tone: "is-asr" },
    { category: "translation", titleKey: "models.section.translation", descKey: "models.section.translationDesc", icon: Languages, tone: "is-translation" },
  ];

  const visibleTotal = models.filter(matches).length;

  const confirmRemove = async () => {
    if (!removeTarget || removing) return;
    setRemoving(true);
    await removeModel(removeTarget.pack.id);
    setRemoving(false);
    setRemoveTarget(null);
  };

  return (
    <div className="page">
      <div className="page-header">
        <div className="page-heading">
          <span className="eyebrow">{t("models.eyebrow")}</span>
          <h1 className="page-title">{t("models.title")}</h1>
          <p className="page-subtitle">{t("models.subtitle")}</p>
        </div>
      </div>

      {welcomeVisible ? (
        <section className="setup-card" aria-labelledby="setup-welcome-title">
          <div className="setup-hero">
            <div className="setup-hero-icon" aria-hidden="true">
              <Languages size={20} />
            </div>
            <div>
              <span className="eyebrow">{t("setup.eyebrow")}</span>
              <h2 className="setup-title" id="setup-welcome-title">
                {t("setup.welcome.title")}
              </h2>
              <p className="setup-subtitle">{t("setup.welcome.subtitle")}</p>
            </div>
          </div>
          <QuickSetupContent
            onDismiss={() => setWelcomeVisible(false)}
            onFinish={() => {
              setWelcomeVisible(false);
              navigate("live");
            }}
          />
          <div className="setup-footnote">{t("setup.orIndividual")}</div>
        </section>
      ) : installedCount > 0 ? (
        <section className="setup-banner">
          <div className="setup-banner-icon" aria-hidden="true">
            <Languages size={17} />
          </div>
          <div className="setup-banner-text">
            <div className="setup-banner-title">{t("setup.title")}</div>
            <div className="setup-banner-body">{t("setup.banner.body")}</div>
          </div>
          <button type="button" className="btn btn-secondary btn-sm" onClick={() => setSetupOpen(true)}>
            {t("setup.banner.action")}
          </button>
        </section>
      ) : null}

      <div className="models-topbar">
        <div className="input-icon">
          <Search size={15} />
          <input
            className="input"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("models.search")}
            aria-label={t("models.search")}
          />
          {query ? (
            <button
              type="button"
              className="btn-icon btn-sm"
              style={{ position: "absolute", right: 5, width: 26, height: 26 }}
              onClick={() => setQuery("")}
              aria-label={t("common.reset")}
            >
              <X size={13} />
            </button>
          ) : null}
        </div>
        <Segmented
          value={filter}
          onChange={setFilter}
          options={[
            { value: "all", label: t("models.filter.all") },
            { value: "installed", label: t("models.filter.installed") },
            { value: "available", label: t("models.filter.available") },
          ]}
          ariaLabel={t("models.filter.all")}
        />
      </div>

      <div className="card storage-card">
        <div className="storage-ring">
          <svg width="46" height="46" viewBox="0 0 46 46">
            <circle cx="23" cy="23" r="19" fill="none" stroke="var(--surface-3)" strokeWidth="5" />
            <circle
              cx="23"
              cy="23"
              r="19"
              fill="none"
              stroke="var(--accent)"
              strokeWidth="5"
              strokeLinecap="round"
              strokeDasharray={2 * Math.PI * 19}
              strokeDashoffset={2 * Math.PI * 19 * (1 - usedRatio)}
              style={{ transition: "stroke-dashoffset 500ms var(--ease-out)" }}
            />
          </svg>
          <span className="storage-ring-label">{formatPercent(usedRatio, locale).replace(/\s/g, "")}</span>
        </div>
        <div className="storage-main">
          <div className="storage-title">
            {t("models.storage")} · {formatBytes(installedBytes, locale)}
          </div>
          <div className="storage-sub">{t("models.count", { installed: installedCount, total: models.length })}</div>
        </div>
        <div className="storage-path">
          <span className="path-box" title={info.modelsDir}>
            {info.modelsDir}
          </span>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => {
              void api.revealInFolder(info.modelsDir).catch(() => {});
            }}
          >
            <FolderOpen size={14} />
            {t("models.openFolder")}
          </button>
        </div>
      </div>

      <div className="callout models-note">
        <ShieldCheck size={16} style={{ color: "var(--accent)" }} />
        <div>{t("models.offlineNote")}</div>
      </div>

      {visibleTotal === 0 ? (
        <div className="models-empty">
          {filter === "installed" && !q ? t("models.empty.installed") : t("models.empty.filtered")}
        </div>
      ) : null}

      {sections.map((section) => {
        const all = models.filter((m) => m.pack.category === section.category);
        const list = all.filter(matches);
        if (!list.length) return null;
        const inst = all.filter((m) => m.installed).length;
        const SectionIcon = section.icon;
        return (
          <section key={section.category} className="models-section">
            <div className="section-head">
              <div>
                <div className="section-title">
                  {t(section.titleKey)}
                  <span className="section-count">
                    {inst}/{all.length}
                  </span>
                </div>
                <div className="section-desc">{t(section.descKey)}</div>
              </div>
            </div>
            <div className={`models-grid${section.category === "engine" ? " is-engine" : ""}`}>
              {list.map((m, i) => (
                <ModelCard
                  key={m.pack.id}
                  model={m}
                  index={i}
                  onInstall={() => void installModel(m.pack.id)}
                  onCancel={() => cancelModel(m.pack.id)}
                  onRemove={() => setRemoveTarget(m)}
                />
              ))}
            </div>
          </section>
        );
      })}

      <div className="models-footnote">
        <Info size={15} />
        <div>{t("models.pivotHint")}</div>
      </div>

      <Modal
        open={setupOpen}
        onClose={() => setSetupOpen(false)}
        title={t("setup.title")}
        subtitle={t("setup.subtitle")}
        wide
        dismissable={!setupRunning}
      >
        {setupOpen ? (
          <QuickSetupContent
            onRunningChange={setSetupRunning}
            onFinish={() => {
              setSetupOpen(false);
              navigate("live");
            }}
          />
        ) : null}
      </Modal>

      <ConfirmDialog
        open={removeTarget !== null}
        title={t("models.card.removeConfirm.title")}
        message={t("models.card.removeConfirm.body", {
          name: removeTarget ? modelDisplayName(removeTarget.pack, locale, languages) : "",
          size: removeTarget ? formatBytes(removeTarget.installedBytes || removeTarget.pack.files.reduce((a, f) => a + f.sizeBytes, 0), locale) : "",
        })}
        confirmLabel={t("models.card.remove")}
        cancelLabel={t("common.cancel")}
        danger
        busy={removing}
        onCancel={() => setRemoveTarget(null)}
        onConfirm={() => void confirmRemove()}
      />
    </div>
  );
}

function ModelCard({
  model,
  index,
  onInstall,
  onCancel,
  onRemove,
}: {
  model: ModelStatus;
  index: number;
  onInstall: () => void;
  onCancel: () => void;
  onRemove: () => void;
}) {
  const { t, locale, languages } = useApp();
  const p = model.pack;
  const progress = model.progress;
  const isBusy = progress && ["downloading", "verifying", "extracting"].includes(progress.state);
  const isFailed = progress && progress.state === "failed";
  const size = p.files.reduce((a, f) => a + f.sizeBytes, 0);
  const name = modelDisplayName(p, locale, languages);

  const langNames = p.languages.map((code) => languageName(baseLanguage(code), locale, languages));
  const uniqueLangs = Array.from(new Set(langNames));
  const shownLangs = uniqueLangs.slice(0, 5);
  const moreLangs = uniqueLangs.length - shownLangs.length;

  const engineLabel = p.engine ? (p.engine.toLowerCase() === "marian" ? "OPUS-MT" : p.engine.toUpperCase()) : null;
  const isNonCommercial = /NC/i.test(p.license) || p.license.includes("NonCommercial");

  let iconNode: React.ReactNode;
  let iconTone = "";
  if (p.category === "engine") {
    const Icon = ENGINE_ICONS[p.id] || ShieldCheck;
    iconNode = <Icon size={18} />;
    iconTone = "is-engine";
  } else if (p.category === "asr") {
    iconNode = <AudioLines size={18} />;
    iconTone = "is-asr";
  } else {
    iconNode = <Languages size={18} />;
    iconTone = "is-translation";
  }

  let description: string;
  if (p.category === "engine") {
    description = t(`models.engine.${p.id.replace(/^engine-/, "")}.desc`);
  } else if (p.category === "asr") {
    description = t("models.card.asrDescription", { count: uniqueLangs.length });
  } else {
    description = t("models.card.translationDescription", {
      source: languageName(p.sourceLanguage || "", locale, languages),
      target: languageName(p.targetLanguage || "", locale, languages),
    });
  }

  return (
    <article
      className={`model-card${model.installed ? " is-installed" : ""}`}
      style={{ animationDelay: `${Math.min(index, 12) * 24}ms` }}
    >
      {p.recommended ? <span className="model-ribbon">{t("models.card.recommended")}</span> : null}
      <div className="model-card-top">
        <span className={`model-icon ${iconTone}`}>{iconNode}</span>
        <div className="model-heading">
          <div className="model-name">{name}</div>
          <div className="model-sub">
            {p.category === "asr" ? <code>{p.id}</code> : null}
            {p.category === "translation" && engineLabel ? <span>{engineLabel}</span> : null}
            {p.category === "engine" ? <code>{p.id}</code> : null}
            {p.category === "translation" && isNonCommercial ? (
              <span className="badge badge-warning" style={{ height: 18, fontSize: 10, padding: "0 6px" }} data-tip={t("models.card.nonCommercialHint")}>
                {t("models.card.nonCommercial")}
              </span>
            ) : null}
          </div>
        </div>
      </div>

      <div className="model-desc">{description}</div>

      {p.category === "asr" && shownLangs.length > 0 ? (
        <div className="model-langs">
          {shownLangs.map((l) => (
            <span key={l} className="chip">
              {l}
            </span>
          ))}
          {moreLangs > 0 ? <span className="chip">{t("models.card.moreLanguages", { count: moreLangs })}</span> : null}
        </div>
      ) : null}

      <div className="model-meta">
        <span className="badge badge-outline">{formatBytes(size, locale)}</span>
        {p.approxRamMb > 0 ? <span className="badge badge-outline">{t("models.card.ram", { mb: p.approxRamMb })}</span> : null}
        {p.category === "translation" && p.license && !isNonCommercial ? <span className="badge badge-outline">{p.license}</span> : null}
      </div>

      <div className="model-foot">
        {isBusy && progress ? (
          <div className="model-progress">
            <div className="model-progress-row">
              {progress.state === "downloading" ? (
                <>
                  <span className="pct">{Math.round(progress.percent * 100)}%</span>
                  <span>
                    {progress.bytesPerSec > 0
                      ? t("models.download.remaining", {
                          remaining: formatBytes(Math.max(0, progress.totalBytes - progress.downloadedBytes), locale),
                          speed: formatBytes(progress.bytesPerSec, locale),
                        })
                      : t("models.size.download", { size: formatBytes(progress.totalBytes || size, locale) })}
                  </span>
                </>
              ) : (
                <>
                  <span className="row" style={{ gap: 5 }}>
                    <LoaderCircle size={12} className="spin" />
                    {progress.state === "verifying" ? t("models.card.verifying") : t("models.card.extracting")}
                  </span>
                  <span>{formatBytes(progress.downloadedBytes, locale)}</span>
                </>
              )}
            </div>
            <ProgressBar value={progress.state === "downloading" ? progress.percent : undefined} indeterminate={progress.state !== "downloading"} />
            <div className="row" style={{ justifyContent: "flex-end" }}>
              <button type="button" className="btn btn-secondary btn-sm" onClick={onCancel}>
                <X size={13} />
                {t("models.card.cancel")}
              </button>
            </div>
          </div>
        ) : isFailed && progress ? (
          <div className="model-progress">
            <div className="row" style={{ justifyContent: "space-between", gap: 8 }}>
              <span className="model-error-text">
                {progress.error ? progress.error : t("models.card.failed")}
              </span>
              <button type="button" className="btn btn-soft btn-sm" onClick={onInstall}>
                <RefreshCw size={13} />
                {t("models.card.retry")}
              </button>
            </div>
          </div>
        ) : model.installed ? (
          <>
            <span className="model-installed-tag">
              <CheckCircle2 size={15} />
              {t("models.card.installed")}
              <span className="muted" style={{ fontWeight: 450, fontSize: 11.5 }}>
                · {formatBytes(model.installedBytes || size, locale)}
              </span>
            </span>
            <button
              type="button"
              className="btn-icon"
              style={{ width: 30, height: 30 }}
              aria-label={t("models.card.remove")}
              data-tip={t("models.card.remove")}
              onClick={onRemove}
            >
              <Trash2 size={15} />
            </button>
          </>
        ) : (
          <>
            <span className="model-size">{formatBytes(size, locale)}</span>
            <button type="button" className="btn btn-soft btn-sm" onClick={onInstall}>
              <Download size={14} />
              {t("models.card.install")}
            </button>
          </>
        )}
      </div>
    </article>
  );
}
