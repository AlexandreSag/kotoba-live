import { useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { GripHorizontal } from "lucide-react";
import { SubtitleStage } from "./components/SubtitleStage";
import { useApp } from "./state/AppContext";
import { formatShortcut } from "./lib/format";
import { resolveOverlayCue, sampleCue } from "./lib/subtitle";

/**
 * Transparent subtitle window. Renders the live cue (or a sample preview when no session is
 * running) with the exact style configured in Settings. The whole window is a drag region
 * unless click-through is enabled.
 */
export function OverlayView() {
  const { settings, live, fonts, overlay, t, locale } = useApp();
  const style = settings.subtitleStyle;
  const [flash, setFlash] = useState(false);
  const prevClickThrough = useRef(overlay.clickThrough);
  const flashTimer = useRef<number | null>(null);

  useEffect(() => {
    if (prevClickThrough.current !== overlay.clickThrough) {
      prevClickThrough.current = overlay.clickThrough;
      setFlash(true);
      if (flashTimer.current) window.clearTimeout(flashTimer.current);
      flashTimer.current = window.setTimeout(() => setFlash(false), 2600);
    }
    return () => {
      if (flashTimer.current) window.clearTimeout(flashTimer.current);
    };
  }, [overlay.clickThrough]);

  const activeSession = live.status === "starting" || live.status === "detectingLanguage" || live.status === "listening" || live.status === "stopping";
  const cue = useMemo(() => resolveOverlayCue(live), [live]);
  const preview = useMemo(() => {
    const key = settings.live.targetLanguage && settings.live.targetLanguage !== "none" ? settings.live.targetLanguage : settings.uiLanguage;
    return sampleCue(key, settings.uiLanguage);
  }, [settings.live.targetLanguage, settings.uiLanguage]);

  const hintText = overlay.clickThrough
    ? t("overlay.clickThroughHint", { shortcut: formatShortcut(settings.shortcuts.toggleClickThrough) })
    : t("overlay.dragHint", { shortcut: formatShortcut(settings.shortcuts.toggleClickThrough) });

  const onMouseDown = (e: React.MouseEvent) => {
    if (e.button !== 0 || overlay.clickThrough) return;
    void getCurrentWindow().startDragging().catch(() => {});
  };

  const statusText =
    live.status === "detectingLanguage"
      ? t("overlay.detecting")
      : live.status === "starting"
        ? t("live.starting")
        : live.status === "stopping"
          ? t("live.stopping")
          : t("overlay.listening");

  return (
    <div
      className={`overlay-root${overlay.clickThrough ? " is-locked" : ""}`}
      onMouseDown={onMouseDown}
      aria-live="polite"
      lang={locale}
    >
      <div className="overlay-stage">
        {activeSession ? (
          cue.active ? (
            <SubtitleStage
              key={`${cue.original}|${cue.translation || ""}`}
              className="overlay-cue"
              style={style}
              fonts={fonts}
              cue={{ original: cue.original, translation: cue.translation }}
            />
          ) : (
            <div className="overlay-status" style={{ bottom: "auto", top: "50%", transform: "translate(-50%, -50%)" }}>
              <span className="overlay-status-dot" />
              <span>{statusText}</span>
            </div>
          )
        ) : (
          <>
            <span className="overlay-preview-tag">{t("overlay.preview")}</span>
            <SubtitleStage
              key={`preview-${preview.translation}`}
              style={style}
              fonts={fonts}
              cue={{ original: preview.original, translation: preview.translation }}
            />
          </>
        )}
      </div>

      <div className={`overlay-hint${flash ? " is-visible" : ""}`}>
        <GripHorizontal size={13} />
        <span>{hintText}</span>
      </div>
    </div>
  );
}
