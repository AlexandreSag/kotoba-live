import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide-react";
import { useApp } from "../state/AppContext";
import { baseLanguage, isMacPlatform, languageName } from "../lib/format";
import { BrandMark } from "./BrandMark";

export function TitleBar() {
  const app = useApp();
  const { info, live, t, languages, locale, route } = app;
  const [maximized, setMaximized] = useState(false);
  const isMac = info.os === "macos" || (info.os === "" && isMacPlatform());

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    const win = getCurrentWindow();
    win
      .isMaximized()
      .then((v) => {
        if (!disposed) setMaximized(v);
      })
      .catch(() => {});
    win
      .onResized(() => {
        win
          .isMaximized()
          .then((v) => {
            if (!disposed) setMaximized(v);
          })
          .catch(() => {});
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

  const minimize = () => void getCurrentWindow().minimize().catch(() => {});
  const toggleMaximize = () => void getCurrentWindow().toggleMaximize().catch(() => {});
  const close = () => void getCurrentWindow().close().catch(() => {});

  const liveActive = live.status !== "idle" && live.status !== "error";
  const statusText = liveActive
    ? (() => {
        const lang = live.language || live.detectedLanguage;
        const langLabel = lang && lang !== "auto" ? languageName(baseLanguage(lang), locale, languages) : null;
        const target = live.targetLanguage && live.targetLanguage !== "none" ? languageName(baseLanguage(live.targetLanguage), locale, languages) : null;
        const stateLabel = t(`live.status.${live.status}`);
        return [stateLabel, langLabel, target && target !== langLabel ? `→ ${target}` : null].filter(Boolean).join(" · ");
      })()
    : null;
  const routeLabel = t(`nav.${route}`);

  return (
    <header className={`titlebar${isMac ? " is-mac" : ""}`}>
      {isMac ? (
        <div className="traffic-lights">
          <button type="button" className="traffic-light is-close" aria-label={t("titlebar.close")} onClick={close}>
            <X size={8} strokeWidth={3} />
          </button>
          <button type="button" className="traffic-light is-min" aria-label={t("titlebar.minimize")} onClick={minimize}>
            <Minus size={8} strokeWidth={3} />
          </button>
          <button
            type="button"
            className="traffic-light is-max"
            aria-label={maximized ? t("titlebar.restore") : t("titlebar.maximize")}
            onClick={toggleMaximize}
          >
            <Square size={6} strokeWidth={3} />
          </button>
        </div>
      ) : null}

      <div className="titlebar-brand" data-tauri-drag-region>
        <span className="titlebar-mark">
          <BrandMark size={24} variant="minimal" />
        </span>
        <span className="titlebar-name" data-tauri-drag-region>
          Kotoba Live
        </span>
        <span className="titlebar-chip">{t("common.local")}</span>
      </div>

      <div className="titlebar-drag" data-tauri-drag-region onDoubleClick={toggleMaximize}>
        <div className={`titlebar-context${liveActive || route !== "live" ? " is-visible" : ""}`} data-tauri-drag-region>
          {liveActive ? (
            <>
              <span className="dot dot-live" />
              <span>{statusText}</span>
            </>
          ) : (
            <span>{routeLabel}</span>
          )}
        </div>
      </div>

      {!isMac ? (
        <div className="titlebar-controls">
          <button type="button" className="win-btn" aria-label={t("titlebar.minimize")} onClick={minimize}>
            <Minus size={16} strokeWidth={1.6} />
          </button>
          <button
            type="button"
            className="win-btn"
            aria-label={maximized ? t("titlebar.restore") : t("titlebar.maximize")}
            onClick={toggleMaximize}
          >
            {maximized ? <Copy size={14} strokeWidth={1.6} /> : <Square size={13} strokeWidth={1.6} />}
          </button>
          <button type="button" className="win-btn is-close" aria-label={t("titlebar.close")} onClick={close}>
            <X size={17} strokeWidth={1.6} />
          </button>
        </div>
      ) : (
        <div style={{ width: 8 }} />
      )}
    </header>
  );
}
