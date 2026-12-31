import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/inter";
import "./styles/index.css";
import { App } from "./App";
import { OverlayView } from "./OverlayApp";
import { AppProvider } from "./state/AppContext";

function currentWindowLabel(): string {
  try {
    // Present in Tauri webviews; absent in plain browsers.
    const internals = (window as unknown as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } }).__TAURI_INTERNALS__;
    const label = internals?.metadata?.currentWindow?.label;
    if (typeof label === "string" && label) return label;
  } catch {
    /* ignore */
  }
  try {
    const params = new URLSearchParams(window.location.search);
    if (params.get("window") === "overlay") return "overlay";
  } catch {
    /* ignore */
  }
  return "main";
}

const label = currentWindowLabel();
const isOverlay = label === "overlay";

if (isOverlay) {
  document.documentElement.classList.add("overlay-document");
}

const container = document.getElementById("root");
if (container) {
  const root = createRoot(container);
  if (isOverlay) {
    root.render(
      <StrictMode>
        <AppProvider overlayMode>
          <OverlayView />
        </AppProvider>
      </StrictMode>,
    );
  } else {
    root.render(
      <StrictMode>
        <App />
      </StrictMode>,
    );
  }
}
