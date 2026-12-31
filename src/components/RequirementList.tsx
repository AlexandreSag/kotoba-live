import { CheckCircle2, Download } from "lucide-react";
import { useApp } from "../state/AppContext";
import { languageName, baseLanguage } from "../lib/format";

/**
 * Compact checklist of model packs required for a planned transcription/translation.
 */
export function RequirementList({
  packs,
  onManage,
  readyTitleKey = "import.requirements.ready",
  missingTitleKey = "import.requirements.missing",
  manageKey = "import.requirements.manage",
}: {
  packs: string[];
  onManage: () => void;
  readyTitleKey?: string;
  missingTitleKey?: string;
  manageKey?: string;
}) {
  const { models, t, locale, languages } = useApp();
  const installedIds = new Set(models.filter((m) => m.installed).map((m) => m.pack.id));
  const unique = Array.from(new Set(packs));
  const missing = unique.filter((id) => !installedIds.has(id));

  const describe = (id: string): string => {
    const pack = models.find((m) => m.pack.id === id)?.pack;
    if (!pack) return id;
    if (pack.category === "engine") return t(`models.engine.${id.replace(/^engine-/, "")}.name`);
    if (pack.category === "asr") {
      const names = Array.from(new Set(pack.languages.map((c) => languageName(baseLanguage(c), locale, languages))));
      return names.join(" · ");
    }
    const s = languageName(pack.sourceLanguage || "", locale, languages);
    const tgt = languageName(pack.targetLanguage || "", locale, languages);
    return `${s} → ${tgt}`;
  };

  if (!unique.length) return null;

  if (!missing.length) {
    return (
      <div className="callout callout-success">
        <CheckCircle2 size={16} />
        <div>{t(readyTitleKey)}</div>
      </div>
    );
  }

  return (
    <div className="callout callout-accent" style={{ flexDirection: "column", gap: 6 }}>
      <div style={{ display: "flex", gap: 9, alignItems: "flex-start" }}>
        <Download size={16} style={{ marginTop: 2, flexShrink: 0 }} />
        <div style={{ fontWeight: 550 }}>{t(missingTitleKey)}</div>
      </div>
      <div className="req-list" style={{ width: "100%", marginTop: 2 }}>
        {unique.map((id) => {
          const ok = installedIds.has(id);
          return (
            <div key={id} className={`req-item ${ok ? "is-ok" : "is-missing"}`}>
              {ok ? <CheckCircle2 size={15} /> : <Download size={15} />}
              <span className="req-name">{describe(id)}</span>
              <code>{id}</code>
            </div>
          );
        })}
      </div>
      <div>
        <button type="button" className="btn btn-soft btn-sm" onClick={onManage}>
          {t(manageKey)}
        </button>
      </div>
    </div>
  );
}
