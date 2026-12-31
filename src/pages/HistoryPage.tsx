import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Clock,
  FileAudio,
  FileText,
  FileVideo,
  Film,
  History as HistoryIcon,
  LoaderCircle,
  Radio,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { useApp } from "../state/AppContext";
import { ConfirmDialog, Spinner } from "../components/ui";
import { api } from "../lib/api";
import { describeError } from "../lib/errors";
import { baseLanguage, formatClock, formatRelative, languageName } from "../lib/format";
import type { HistoryItem } from "../lib/types";

export function HistoryPage() {
  const { t, locale, languages, navigate, openInEditor, historyStats, refreshHistoryStats, toast } = useApp();
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [openingId, setOpeningId] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<HistoryItem | null>(null);
  const [deleting, setDeleting] = useState(false);
  const reqRef = useRef(0);

  const load = useCallback(
    async (q: string) => {
      const token = ++reqRef.current;
      try {
        const list = await api.historyList(q.trim() || undefined);
        if (token === reqRef.current) {
          setItems(list);
          setLoading(false);
        }
      } catch (err) {
        if (token === reqRef.current) {
          setLoading(false);
          const desc = describeError(err, t);
          toast("error", `${desc.title} — ${desc.message}`);
        }
      }
    },
    [t, toast],
  );

  useEffect(() => {
    setLoading(true);
    const timer = window.setTimeout(() => void load(query), query ? 180 : 0);
    return () => window.clearTimeout(timer);
  }, [query, load]);

  useEffect(() => {
    void refreshHistoryStats();
  }, [refreshHistoryStats]);

  const openItem = async (item: HistoryItem) => {
    if (openingId) return;
    setOpeningId(item.id);
    try {
      const transcript = await api.historyGet(item.id);
      if (transcript) {
        openInEditor(transcript);
      } else {
        toast("error", t("errors.not_found.message"));
        void load(query);
      }
    } catch (err) {
      const desc = describeError(err, t);
      toast("error", `${desc.title} — ${desc.message}`);
    } finally {
      setOpeningId(null);
    }
  };

  const confirmDelete = async () => {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    try {
      await api.historyDelete(deleteTarget.id);
      toast("success", t("history.deleted"));
      setDeleteTarget(null);
      await Promise.all([load(query), refreshHistoryStats()]);
    } catch (err) {
      const desc = describeError(err, t);
      toast("error", `${desc.title} — ${desc.message}`);
    } finally {
      setDeleting(false);
    }
  };

  const stats = [
    { icon: FileText, tone: "", value: String(historyStats.total), label: t("history.stat.total") },
    { icon: Clock, tone: "is-indigo", value: formatClock(historyStats.totalDurationMs), label: t("history.stat.duration") },
    { icon: Radio, tone: "", value: String(historyStats.liveSessions), label: t("history.stat.live") },
    { icon: Film, tone: "is-success", value: String(historyStats.fileTranscripts), label: t("history.stat.files") },
  ];

  const hasQuery = query.trim().length > 0;

  const renderedItems = useMemo(
    () =>
      items.map((item, i) => {
        const lang = languageName(baseLanguage(item.language), locale, languages);
        const target = item.targetLanguage && item.targetLanguage !== "none" ? languageName(baseLanguage(item.targetLanguage), locale, languages) : null;
        return (
          <div
            key={item.id}
            className="history-item"
            style={{ animationDelay: `${Math.min(i, 10) * 22}ms` }}
            role="button"
            tabIndex={0}
            onClick={() => void openItem(item)}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                void openItem(item);
              }
            }}
          >
            <div className={`history-source${item.sourceKind === "live" ? " is-live" : ""}`}>
              {openingId === item.id ? (
                <LoaderCircle size={18} className="spin" />
              ) : item.sourceKind === "live" ? (
                <Radio size={18} />
              ) : item.hasMedia ? (
                <Film size={18} />
              ) : (
                <FileAudio size={18} />
              )}
            </div>
            <div className="history-main">
              <div className="history-title">{item.title || t("editor.untitled")}</div>
              <div className="history-meta">
                <span className={`badge ${item.sourceKind === "live" ? "badge-accent" : "badge-indigo"}`} style={{ height: 19, fontSize: 10.5, padding: "0 6px" }}>
                  {item.sourceKind === "live" ? t("history.source.live") : t("history.source.file")}
                </span>
                <span>{lang}</span>
                {target ? (
                  <>
                    <span className="sep" />
                    <span>→ {target}</span>
                  </>
                ) : null}
                <span className="sep" />
                <span className="row" style={{ gap: 4 }}>
                  <Clock size={11} />
                  {formatClock(item.durationMs)}
                </span>
                <span className="sep" />
                <span>{t("history.segments", { count: item.segmentCount })}</span>
                <span className="sep" />
                <span>{t("history.updated", { when: formatRelative(item.updatedAt, locale) })}</span>
              </div>
            </div>
            <div className="history-actions">
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                onClick={(e) => {
                  e.stopPropagation();
                  void openItem(item);
                }}
              >
                {t("history.open")}
              </button>
              <button
                type="button"
                className="btn-icon"
                style={{ width: 30, height: 30 }}
                aria-label={t("history.delete")}
                data-tip={t("history.delete")}
                onClick={(e) => {
                  e.stopPropagation();
                  setDeleteTarget(item);
                }}
              >
                <Trash2 size={15} />
              </button>
            </div>
          </div>
        );
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [items, openingId, locale, languages, t],
  );

  return (
    <div className="page">
      <div className="page-header">
        <div className="page-heading">
          <span className="eyebrow">{t("history.eyebrow")}</span>
          <h1 className="page-title">{t("history.title")}</h1>
          <p className="page-subtitle">{t("history.subtitle")}</p>
        </div>
      </div>

      <div className="stats-strip">
        {stats.map((s) => {
          const Icon = s.icon;
          return (
            <div key={s.label} className="stat-card">
              <span className={`stat-icon ${s.tone}`}>
                <Icon size={17} />
              </span>
              <div style={{ minWidth: 0 }}>
                <div className="stat-value">{s.value}</div>
                <div className="stat-label">{s.label}</div>
              </div>
            </div>
          );
        })}
      </div>

      <div className="history-toolbar">
        <div className="input-icon">
          <Search size={15} />
          <input
            className="input"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("history.search")}
            aria-label={t("history.search")}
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
      </div>

      {loading ? (
        <div className="card">
          <div className="empty-state">
            <Spinner size={22} />
            <div className="empty-body">{t("common.loading")}</div>
          </div>
        </div>
      ) : items.length === 0 ? (
        <div className="card">
          {hasQuery ? (
            <div className="empty-state">
              <div className="empty-icon">
                <Search size={22} />
              </div>
              <div className="empty-title">{t("history.empty.filtered", { query: query.trim() })}</div>
              <div className="empty-actions">
                <button type="button" className="btn btn-secondary" onClick={() => setQuery("")}>
                  {t("common.reset")}
                </button>
              </div>
            </div>
          ) : (
            <div className="empty-state">
              <div className="empty-icon">
                <HistoryIcon size={24} />
              </div>
              <div className="empty-title">{t("history.empty.title")}</div>
              <div className="empty-body">{t("history.empty.body")}</div>
              <div className="empty-actions">
                <button type="button" className="btn btn-primary" onClick={() => navigate("import")}>
                  <FileVideo size={15} />
                  {t("history.empty.import")}
                </button>
                <button type="button" className="btn btn-secondary" onClick={() => navigate("live")}>
                  <Radio size={15} />
                  {t("history.empty.live")}
                </button>
              </div>
            </div>
          )}
        </div>
      ) : (
        <div className="history-list">{renderedItems}</div>
      )}

      <ConfirmDialog
        open={deleteTarget !== null}
        title={t("history.deleteConfirm.title")}
        message={t("history.deleteConfirm.body", { title: deleteTarget?.title || t("editor.untitled") })}
        confirmLabel={t("history.delete")}
        cancelLabel={t("common.cancel")}
        danger
        busy={deleting}
        onCancel={() => setDeleteTarget(null)}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  );
}
