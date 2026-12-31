import { Boxes, FileInput, History, Layers, MonitorUp, PenLine, Radio, Settings2 } from "lucide-react";
import { useApp } from "../state/AppContext";
import type { Route } from "../lib/types";

interface NavDef {
  route: Route;
  icon: typeof Radio;
  labelKey: string;
}

const STUDIO_NAV: NavDef[] = [
  { route: "live", icon: Radio, labelKey: "nav.live" },
  { route: "import", icon: FileInput, labelKey: "nav.import" },
  { route: "editor", icon: PenLine, labelKey: "nav.editor" },
  { route: "history", icon: History, labelKey: "nav.history" },
];

const SYSTEM_NAV: NavDef[] = [
  { route: "models", icon: Boxes, labelKey: "nav.models" },
  { route: "settings", icon: Settings2, labelKey: "nav.settings" },
];

export function Sidebar() {
  const { route, navigate, t, models, overlay, live, editor, editorDirty, setOverlayVisible, info, updateAvailable } = useApp();
  const installedCount = models.filter((m) => m.installed).length;
  const liveActive = live.status !== "idle" && live.status !== "error";

  return (
    <aside className="sidebar">
      <nav className="nav-section" aria-label={t("nav.section.studio")}>
        <div className="nav-section-label">{t("nav.section.studio")}</div>
        {STUDIO_NAV.map((item) => {
          const Icon = item.icon;
          const active = route === item.route;
          return (
            <button
              key={item.route}
              type="button"
              className={`nav-item${active ? " is-active" : ""}`}
              aria-current={active ? "page" : undefined}
              onClick={() => navigate(item.route)}
            >
              <Icon size={17} strokeWidth={1.8} />
              <span>{t(item.labelKey)}</span>
              {item.route === "live" && liveActive ? <span className="nav-item-dot" /> : null}
              {item.route === "editor" && editorDirty ? <span className="nav-item-badge">•</span> : null}
            </button>
          );
        })}
      </nav>

      <nav className="nav-section" aria-label={t("nav.section.system")}>
        <div className="nav-section-label">{t("nav.section.system")}</div>
        {SYSTEM_NAV.map((item) => {
          const Icon = item.icon;
          const active = route === item.route;
          return (
            <button
              key={item.route}
              type="button"
              className={`nav-item${active ? " is-active" : ""}`}
              aria-current={active ? "page" : undefined}
              onClick={() => navigate(item.route)}
            >
              <Icon size={17} strokeWidth={1.8} />
              <span>{t(item.labelKey)}</span>
              {item.route === "models" && installedCount > 0 ? <span className="nav-item-badge is-soft">{installedCount}</span> : null}
              {item.route === "settings" && updateAvailable ? <span className="nav-item-dot" title={t("update.navBadge")} /> : null}
            </button>
          );
        })}
      </nav>

      <div className="sidebar-spacer" />

      <div className="sidebar-card">
        <button type="button" className="sidebar-card-row is-button" onClick={() => navigate("models")}>
          <span className="sidebar-card-icon">
            <Layers size={13} strokeWidth={2} />
          </span>
          <span className="sidebar-card-meta">
            <span className="sidebar-card-title">{t("nav.localNote")}</span>
            <span className="sidebar-card-sub">
              {installedCount > 0 ? t("nav.modelsInstalled", { count: installedCount }) : t("nav.noModels")}
            </span>
          </span>
        </button>
        <button type="button" className="sidebar-card-row is-button" onClick={() => void setOverlayVisible(!overlay.visible)}>
          <span className="sidebar-card-icon is-indigo">
            <MonitorUp size={13} strokeWidth={2} />
          </span>
          <span className="sidebar-card-meta">
            <span className="sidebar-card-title">{t("nav.overlay")}</span>
            <span className="sidebar-card-sub">{overlay.visible ? t("nav.overlayOn") : t("nav.overlayOff")}</span>
          </span>
        </button>
      </div>

      <div className="sidebar-foot">
        <span>v{info.version || "0.2.1"}</span>
        <span>{info.arch}</span>
      </div>
    </aside>
  );
}
