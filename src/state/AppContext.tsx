import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useReducer,
  useState,
  type ReactNode,
} from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { BrandMark } from "../components/BrandMark";
import { api } from "../lib/api";
import { describeError, normalizeError } from "../lib/errors";
import { baseLanguage, uid } from "../lib/format";
import { advanceOverlay, type OverlayCue } from "../lib/subtitle";
import { translate } from "../i18n";
import type {
  ApiError,
  AppInfo,
  AppSettings,
  Bootstrap,
  DeviceLists,
  DownloadProgress,
  FontChoice,
  HistoryStats,
  LanguageEntry,
  LiveSnapshot,
  LiveStartRequest,
  ModelStatus,
  OverlayState,
  Route,
  SettingsUpdateResult,
  TestFlags,
  Transcript,
  UiLanguage,
  UpdateInfo,
} from "../lib/types";

export interface Toast {
  id: string;
  kind: "success" | "error" | "info";
  message: string;
}

const EMPTY_DEVICES: DeviceLists = { microphones: [], system: [] };
const ROUTES: Route[] = ["live", "import", "editor", "history", "models", "settings"];

const FALLBACK_INFO: AppInfo = {
  version: "0.2.3",
  os: "linux",
  arch: "x86_64",
  dataDir: "",
  modelsDir: "",
  recordingsDir: "",
  ffmpeg: null,
  ffmpegError: null,
  translation: { gpuBackend: null, cpuThreads: 0, runtime: "" },
  gpuBackend: null,
};

const FALLBACK_STATS: HistoryStats = { total: 0, totalDurationMs: 0, liveSessions: 0, fileTranscripts: 0 };

export interface AppContextValue {
  ready: boolean;
  fatal: ApiError | null;
  retryBootstrap: () => void;
  info: AppInfo;
  settings: AppSettings;
  languages: LanguageEntry[];
  fonts: FontChoice[];
  models: ModelStatus[];
  devices: DeviceLists;
  live: LiveSnapshot;
  overlayCue: OverlayCue;
  overlay: OverlayState;
  historyStats: HistoryStats;
  route: Route;
  navigate: (route: Route) => void;
  updateSettings: (updater: (prev: AppSettings) => AppSettings) => void;
  saveSettingsNow: (updater: (prev: AppSettings) => AppSettings) => Promise<void>;
  installModel: (packId: string) => Promise<boolean>;
  cancelModel: (packId: string) => void;
  removeModel: (packId: string) => Promise<void>;
  refreshModels: () => Promise<void>;
  refreshHistoryStats: () => Promise<void>;
  refreshDevices: () => Promise<void>;
  startLive: (request: LiveStartRequest) => Promise<LiveSnapshot>;
  stopLive: () => Promise<void>;
  setOverlayVisible: (visible: boolean) => Promise<void>;
  setOverlayClickThrough: (enabled: boolean) => Promise<void>;
  resetOverlayPosition: () => Promise<void>;
  editor: Transcript | null;
  editorDirty: boolean;
  openInEditor: (transcript: Transcript) => void;
  updateEditor: (updater: (prev: Transcript) => Transcript, dirty?: boolean) => void;
  setEditorDirty: (dirty: boolean) => void;
  closeEditor: () => void;
  toasts: Toast[];
  toast: (kind: Toast["kind"], message: string) => void;
  dismissToast: (id: string) => void;
  t: (key: string, vars?: Record<string, string | number>) => string;
  translationLanguages: string[];
  locale: UiLanguage;
  modelLabel: (packId: string) => string;
  updateAvailable: UpdateInfo | null;
  setUpdateAvailable: (update: UpdateInfo | null) => void;
}

const AppContext = createContext<AppContextValue | null>(null);

export function useApp(): AppContextValue {
  const ctx = useContext(AppContext);
  if (!ctx) throw new Error("useApp must be used inside AppProvider");
  return ctx;
}

function liveRequestFromSettings(settings: AppSettings): LiveStartRequest {
  const l = settings.live;
  return {
    source: l.source,
    device: l.inputDevice && l.inputDevice.trim() ? l.inputDevice : null,
    language: l.language || "auto",
    targetLanguage: l.targetLanguage || "none",
    bilingual: l.bilingual,
    partialTranslation: l.partialTranslation,
    beam: l.beam,
    threads: l.threads,
  };
}

/** Build the display name of a model pack in the current interface language. */
export function modelDisplayName(pack: ModelStatus["pack"], lang: UiLanguage, languages: LanguageEntry[]): string {
  if (pack.category === "engine") {
    return translate(lang, `models.engine.${pack.id.replace(/^engine-/, "")}.name`);
  }
  if (pack.category === "asr") {
    const names = pack.languages.map((code) => {
      const base = baseLanguage(code);
      const entry = languages.find((l) => l.code.toLowerCase() === base || l.code.toLowerCase() === code.toLowerCase());
      return entry ? entry[lang] : code.toUpperCase();
    });
    const unique = Array.from(new Set(names));
    const shown = unique.slice(0, 3);
    const extra = unique.length - shown.length;
    return `${shown.join(" · ")}${extra > 0 ? ` +${extra}` : ""}`;
  }
  const src = pack.sourceLanguage || "";
  const tgt = pack.targetLanguage || "";
  const nameOf = (code: string) => {
    const entry = languages.find((l) => l.code.toLowerCase() === baseLanguage(code));
    return entry ? entry[lang] : code.toUpperCase();
  };
  if (pack.engine === "m2m100") {
    return `${nameOf(src)} → ${nameOf(tgt)} · M2M100`;
  }
  return `${nameOf(src)} → ${nameOf(tgt)}`;
}

export function AppProvider({ children, overlayMode = false }: { children: ReactNode; overlayMode?: boolean }) {
  const [ready, setReady] = useState(false);
  const [fatal, setFatal] = useState<ApiError | null>(null);
  const [bootNonce, setBootNonce] = useState(0);
  const [info, setInfo] = useState<AppInfo>(FALLBACK_INFO);
  const [settings, setSettingsState] = useState<AppSettings | null>(null);
  const [languages, setLanguages] = useState<LanguageEntry[]>([]);
  const [fonts, setFonts] = useState<FontChoice[]>([]);
  const [models, setModelsState] = useState<ModelStatus[]>([]);
  const [devices, setDevices] = useState<DeviceLists>(EMPTY_DEVICES);
  const [frame, setLive] = useReducer(advanceOverlay, null);
  const live = frame?.snapshot;
  const [overlay, setOverlay] = useState<OverlayState>({ visible: false, clickThrough: false });
  const [historyStats, setHistoryStats] = useState<HistoryStats>(FALLBACK_STATS);
  const [route, setRoute] = useState<Route>("live");
  const [editor, setEditor] = useState<Transcript | null>(null);
  const [editorDirty, setEditorDirtyState] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [testFlags, setTestFlags] = useState<TestFlags>({ liveTestAudio: false, autostartLive: false });
  const [translationLanguages, setTranslationLanguages] = useState<string[]>([]);
  const [bootSettings, setBootSettings] = useState<AppSettings | null>(null);
  const [updateAvailable, setUpdateAvailable] = useState<UpdateInfo | null>(null);

  const settingsRef = useRef<AppSettings | null>(null);
  const languagesRef = useRef<LanguageEntry[]>([]);
  languagesRef.current = languages;
  const modelsRef = useRef<ModelStatus[]>([]);
  const pendingInstallsRef = useRef<Map<string, (ok: boolean) => void>>(new Map());
  const saveTimerRef = useRef<number | null>(null);
  const pendingSaveRef = useRef<AppSettings | null>(null);
  const savingRef = useRef(false);
  const autostartRef = useRef(false);
  const bootRaceRetriesRef = useRef(0);
  const overlayModeRef = useRef(overlayMode);
  overlayModeRef.current = overlayMode;

  const t = useCallback((key: string, vars?: Record<string, string | number>) => {
    return translate(settingsRef.current?.uiLanguage || "fr", key, vars);
  }, []);

  const toast = useCallback((kind: Toast["kind"], message: string) => {
    const id = uid();
    setToasts((prev) => [...prev.slice(-3), { id, kind, message }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, 4200);
  }, []);

  const dismissToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const setSettings = useCallback((next: AppSettings) => {
    settingsRef.current = next;
    setSettingsState(next);
  }, []);

  const setModels = useCallback((updater: (prev: ModelStatus[]) => ModelStatus[]) => {
    setModelsState((prev) => {
      const next = updater(prev);
      modelsRef.current = next;
      return next;
    });
  }, []);

  const refreshModels = useCallback(async () => {
    try {
      const list = await api.modelsList();
      modelsRef.current = list;
      setModelsState(list);
    } catch {
      /* non-fatal */
    }
  }, []);

  const refreshHistoryStats = useCallback(async () => {
    try {
      setHistoryStats(await api.historyStats());
    } catch {
      /* non-fatal */
    }
  }, []);

  const refreshDevices = useCallback(async () => {
    try {
      setDevices(await api.audioListDevices());
    } catch {
      /* non-fatal */
    }
  }, []);

  /* ---------------------------------------------------------------- bootstrap */
  useEffect(() => {
    let cancelled = false;
    setFatal(null);
    api
      .bootstrap()
      .then((boot: Bootstrap) => {
        if (cancelled) return;
        bootRaceRetriesRef.current = 0;
        settingsRef.current = boot.settings;
        setSettingsState(boot.settings);
        setInfo(boot.info);
        setLanguages(boot.languages);
        setFonts(boot.fonts);
        modelsRef.current = boot.models;
        setModelsState(boot.models);
        setDevices(boot.devices);
        setLive(boot.live);
        setOverlay(boot.overlay);
        setHistoryStats(boot.historyStats);
        setTestFlags(boot.testFlags);
        setTranslationLanguages(boot.translationLanguages);
        setBootSettings(boot.settings);
        if (!overlayMode && boot.startRoute && (ROUTES as string[]).includes(boot.startRoute)) {
          setRoute(boot.startRoute as Route);
        } else if (!overlayMode && boot.models.every((m) => !m.installed)) {
          // First launch: open the Models page with the guided quick setup.
          setRoute("models");
        }
        setReady(true);
      })
      .catch((err) => {
        if (cancelled) return;
        const normalized = normalizeError(err);
        // Tauri creates the webview before `setup` registers the managed app state; on a
        // warm WebView2 launch (Windows) the first IPC call can arrive a beat early.
        // Retry briefly instead of showing the fatal error screen.
        if (normalized.message.includes("state not managed") && bootRaceRetriesRef.current < 12) {
          bootRaceRetriesRef.current += 1;
          window.setTimeout(() => {
            if (!cancelled) setBootNonce((n) => n + 1);
          }, 150);
          return;
        }
        bootRaceRetriesRef.current = 0;
        setFatal(normalized);
      });
    return () => {
      cancelled = true;
    };
  }, [bootNonce, overlayMode]);

  const retryBootstrap = useCallback(() => {
    setReady(false);
    setBootNonce((n) => n + 1);
  }, []);

  /* ------------------------------------------------------------- theme + lang */
  useEffect(() => {
    if (!settings) return;
    const root = document.documentElement;
    const apply = () => {
      let mode = settings.theme;
      if (mode === "system") {
        mode = window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
      }
      root.dataset.theme = mode;
    };
    apply();
    root.lang = settings.uiLanguage;
    if (settings.theme === "system") {
      const mq = window.matchMedia("(prefers-color-scheme: dark)");
      mq.addEventListener("change", apply);
      return () => mq.removeEventListener("change", apply);
    }
  }, [settings]);

  /* ------------------------------------------------------------ settings sync */
  const flushSettings = useCallback(async () => {
    if (savingRef.current) return;
    const pending = pendingSaveRef.current;
    if (!pending) return;
    pendingSaveRef.current = null;
    savingRef.current = true;
    try {
      const res: SettingsUpdateResult = await api.settingsUpdate(pending);
      if (!pendingSaveRef.current) {
        // No newer edits while saving: adopt the sanitized server version.
        if (res.settings.uiLanguage !== settingsRef.current?.uiLanguage || res.settings.theme !== settingsRef.current?.theme) {
          setSettings(res.settings);
        } else {
          settingsRef.current = res.settings;
          setSettingsState(res.settings);
        }
      }
      for (const warning of res.warnings) {
        toast("info", warning);
      }
    } catch (err) {
      const desc = describeError(err, t);
      toast("error", `${desc.title} — ${desc.message}`);
      try {
        const fresh = await api.settingsGet();
        setSettings(fresh);
      } catch {
        /* ignore */
      }
    } finally {
      savingRef.current = false;
      if (pendingSaveRef.current) {
        void flushSettings();
      }
    }
  }, [setSettings, t, toast]);

  const updateSettings = useCallback(
    (updater: (prev: AppSettings) => AppSettings) => {
      const prev = settingsRef.current;
      if (!prev) return;
      const next = updater(prev);
      setSettings(next);
      pendingSaveRef.current = next;
      if (saveTimerRef.current) window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = window.setTimeout(() => {
        saveTimerRef.current = null;
        void flushSettings();
      }, 260);
    },
    [flushSettings, setSettings],
  );

  const saveSettingsNow = useCallback(
    async (updater: (prev: AppSettings) => AppSettings) => {
      const prev = settingsRef.current;
      if (!prev) return;
      const next = updater(prev);
      setSettings(next);
      pendingSaveRef.current = next;
      if (saveTimerRef.current) {
        window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }
      await flushSettings();
    },
    [flushSettings, setSettings],
  );

  /* --------------------------------------------------------------- live actions */
  const startLive = useCallback(async (request: LiveStartRequest) => {
    const snap = await api.liveStart(request);
    setLive(snap);
    return snap;
  }, []);

  const stopLive = useCallback(async () => {
    await api.liveStop();
  }, []);

  const setOverlayVisible = useCallback(
    async (visible: boolean) => {
      setOverlay((prev) => ({ ...prev, visible }));
      try {
        await api.overlaySetVisible(visible);
      } catch (err) {
        setOverlay((prev) => ({ ...prev, visible: !visible }));
        const desc = describeError(err, t);
        toast("error", `${desc.title} — ${desc.message}`);
      }
    },
    [t, toast],
  );

  const setOverlayClickThrough = useCallback(
    async (enabled: boolean) => {
      setOverlay((prev) => ({ ...prev, clickThrough: enabled }));
      // Keep settings in sync locally for immediate UI response.
      const prevSettings = settingsRef.current;
      if (prevSettings && prevSettings.overlayClickThrough !== enabled) {
        setSettings({ ...prevSettings, overlayClickThrough: enabled });
      }
      try {
        await api.overlaySetClickThrough(enabled);
      } catch (err) {
        setOverlay((prev) => ({ ...prev, clickThrough: !enabled }));
        if (prevSettings) setSettings(prevSettings);
        const desc = describeError(err, t);
        toast("error", `${desc.title} — ${desc.message}`);
      }
    },
    [setSettings, t, toast],
  );

  const resetOverlayPosition = useCallback(async () => {
    try {
      await api.overlayResetPosition();
    } catch (err) {
      const desc = describeError(err, t);
      toast("error", `${desc.title} — ${desc.message}`);
    }
  }, [t, toast]);

  /* ------------------------------------------------------------- model actions */
  const installModel = useCallback(
    (packId: string): Promise<boolean> => {
      if (modelsRef.current.find((m) => m.pack.id === packId)?.installed) {
        return Promise.resolve(true);
      }
      setModels((prev) =>
        prev.map((m) =>
          m.pack.id === packId
            ? {
                ...m,
                progress: {
                  packId,
                  downloadedBytes: 0,
                  totalBytes: m.pack.files.reduce((acc, f) => acc + f.sizeBytes, 0),
                  percent: 0,
                  fileIndex: 0,
                  fileCount: m.pack.files.length,
                  currentFile: m.pack.files[0]?.path || "",
                  bytesPerSec: 0,
                  etaSecs: null,
                  state: "downloading",
                  error: null,
                },
              }
            : m,
        ),
      );
      return new Promise<boolean>((resolve) => {
        pendingInstallsRef.current.set(packId, resolve);
        api.modelInstall(packId).catch((err) => {
          const pending = pendingInstallsRef.current.get(packId);
          if (pending) {
            pendingInstallsRef.current.delete(packId);
            pending(false);
          }
          const desc = describeError(err, t);
          toast("error", `${desc.title} — ${desc.message}`);
          setModels((prev) => prev.map((m) => (m.pack.id === packId ? { ...m, progress: null } : m)));
        });
      });
    },
    [setModels, t, toast],
  );

  const cancelModel = useCallback((packId: string) => {
    void api.modelCancel(packId).catch(() => {});
  }, []);

  const removeModel = useCallback(
    async (packId: string) => {
      try {
        await api.modelRemove(packId);
        await refreshModels();
        const label = (() => {
          const pack = modelsRef.current.find((m) => m.pack.id === packId)?.pack;
          return pack ? modelDisplayName(pack, settingsRef.current?.uiLanguage || "fr", languagesRef.current) : packId;
        })();
        toast("success", t("models.toast.removed", { name: label }));
      } catch (err) {
        const desc = describeError(err, t);
        toast("error", `${desc.title} — ${desc.message}`);
      }
    },
    [refreshModels, t, toast],
  );

  /* ------------------------------------------------------------ event listeners */
  useEffect(() => {
    if (!ready) return;
    const unlisteners: UnlistenFn[] = [];
    let disposed = false;
    const track = (p: Promise<UnlistenFn>) => {
      p.then((un) => {
        if (disposed) un();
        else unlisteners.push(un);
      }).catch(() => {});
    };

    track(
      listen<LiveSnapshot>("live://snapshot", (e) => {
        setLive(e.payload);
      }),
    );
    track(
      listen<Transcript>("live://finished", () => {
        void refreshHistoryStats();
        if (!overlayModeRef.current) {
          void refreshModels();
        }
      }),
    );
    track(
      listen<OverlayState>("overlay://state", (e) => {
        setOverlay(e.payload);
      }),
    );
    track(
      listen<AppSettings>("settings://changed", (e) => {
        // Ignore echoes while the user is actively editing.
        if (pendingSaveRef.current || saveTimerRef.current) return;
        const next = e.payload;
        const prev = settingsRef.current;
        if (prev && JSON.stringify(prev) === JSON.stringify(next)) return;
        setSettings(next);
      }),
    );
    track(
      listen<DownloadProgress>("model://progress", (e) => {
        const p = e.payload;
        setModels((prev) =>
          prev.map((m) => {
            if (m.pack.id !== p.packId) return m;
            return {
              ...m,
              installed: p.state === "installed" ? true : m.installed,
              progress: p.state === "installed" ? null : p,
            };
          }),
        );
        if (p.state === "installed" || p.state === "failed" || p.state === "cancelled") {
          const pending = pendingInstallsRef.current.get(p.packId);
          if (pending) {
            pendingInstallsRef.current.delete(p.packId);
            pending(p.state === "installed");
          }
          const model = modelsRef.current.find((m) => m.pack.id === p.packId);
          const lang = settingsRef.current?.uiLanguage || "fr";
          const name = model ? modelDisplayName(model.pack, lang, languagesRef.current) : p.packId;
          if (overlayModeRef.current) return;
          if (p.state === "installed") {
            toast("success", translate(lang, "models.toast.installed", { name }));
            void refreshModels();
          } else if (p.state === "failed") {
            const detail = p.error ? ` — ${p.error}` : "";
            toast("error", translate(lang, "models.toast.failed") + detail);
          } else {
            toast("info", translate(lang, "models.toast.cancelled"));
          }
        }
      }),
    );
    track(
      listen<ModelStatus[]>("models://changed", (e) => {
        modelsRef.current = e.payload;
        setModelsState(e.payload);
      }),
    );
    track(
      listen<ApiError>("shortcut://error", (e) => {
        if (overlayModeRef.current) return;
        const lang = settingsRef.current?.uiLanguage || "fr";
        const desc = describeError(e.payload, (key, vars) => translate(lang, key, vars));
        toast("error", `${desc.title} — ${desc.message}`);
      }),
    );

    return () => {
      disposed = true;
      unlisteners.forEach((un) => {
        try {
          un();
        } catch {
          /* ignore */
        }
      });
    };
  }, [ready, refreshHistoryStats, refreshModels, setModels, setSettings, toast]);

  /* ---------------------------------------------------------- autostart (tests) */
  useEffect(() => {
    if (!ready || overlayMode || autostartRef.current) return;
    if (testFlags.autostartLive && bootSettings) {
      autostartRef.current = true;
      const request = liveRequestFromSettings(bootSettings);
      window.setTimeout(() => {
        void startLive(request).catch((err) => {
          const desc = describeError(err, t);
          toast("error", `${desc.title} — ${desc.message}`);
        });
      }, 350);
    }
  }, [ready, overlayMode, testFlags.autostartLive, bootSettings, startLive, t, toast]);

  /* ------------------------------------------------------------ update check */
  useEffect(() => {
    if (!ready || overlayMode) return;
    let cancelled = false;
    // Silent background check shortly after startup; offline users simply see nothing.
    const timer = window.setTimeout(() => {
      api
        .updateCheck()
        .then((res) => {
          if (cancelled || !res.update) return;
          setUpdateAvailable(res.update);
          toast("info", t("update.toastAvailable", { version: res.update.version }));
        })
        .catch(() => {
          /* update feed unreachable: the Settings page offers a manual retry */
        });
    }, 3000);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [ready, overlayMode, toast, t]);

  /* ----------------------------------------------------------------- navigation */
  const navigate = useCallback((next: Route) => {
    setRoute(next);
  }, []);

  const openInEditor = useCallback((transcript: Transcript) => {
    setEditor(transcript);
    setEditorDirtyState(false);
    setRoute("editor");
  }, []);

  const updateEditor = useCallback((updater: (prev: Transcript) => Transcript, dirty = true) => {
    setEditor((prev) => (prev ? updater(prev) : prev));
    if (dirty) setEditorDirtyState(true);
  }, []);

  const setEditorDirty = useCallback((dirty: boolean) => {
    setEditorDirtyState(dirty);
  }, []);

  const closeEditor = useCallback(() => {
    setEditor(null);
    setEditorDirtyState(false);
  }, []);

  const modelLabel = useCallback(
    (packId: string) => {
      const model = modelsRef.current.find((m) => m.pack.id === packId);
      if (!model) return packId;
      return modelDisplayName(model.pack, settingsRef.current?.uiLanguage || "fr", languagesRef.current);
    },
    [],
  );

  const value = useMemo<AppContextValue | null>(() => {
    if (!settings || !frame || !live) return null;
    return {
      ready,
      fatal,
      retryBootstrap,
      info,
      settings,
      languages,
      fonts,
      models,
      devices,
      live,
      overlayCue: frame.cue,
      overlay,
      historyStats,
      route,
      navigate,
      updateSettings,
      saveSettingsNow,
      installModel,
      cancelModel,
      removeModel,
      refreshModels,
      refreshHistoryStats,
      refreshDevices,
      startLive,
      stopLive,
      setOverlayVisible,
      setOverlayClickThrough,
      resetOverlayPosition,
      editor,
      editorDirty,
      openInEditor,
      updateEditor,
      setEditorDirty,
      closeEditor,
      toasts,
      toast,
      dismissToast,
      t,
      translationLanguages,
      locale: settings.uiLanguage,
      modelLabel,
      updateAvailable,
      setUpdateAvailable,
    };
  }, [
    ready,
    fatal,
    retryBootstrap,
    info,
    settings,
    languages,
    fonts,
    models,
    devices,
    live,
    frame,
    overlay,
    historyStats,
    route,
    navigate,
    updateSettings,
    saveSettingsNow,
    installModel,
    cancelModel,
    removeModel,
    refreshModels,
    refreshHistoryStats,
    refreshDevices,
    startLive,
    stopLive,
    setOverlayVisible,
    setOverlayClickThrough,
    resetOverlayPosition,
    editor,
    editorDirty,
    openInEditor,
    updateEditor,
    setEditorDirty,
    closeEditor,
    toasts,
    toast,
    dismissToast,
    t,
    translationLanguages,
    modelLabel,
    updateAvailable,
    setUpdateAvailable,
  ]);

  if (!value) {
    return <SplashScreen fatal={fatal} onRetry={retryBootstrap} />;
  }

  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}

function SplashScreen({ fatal, onRetry }: { fatal: ApiError | null; onRetry: () => void }) {
  return (
    <div
      style={{
        height: "100vh",
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        gap: 14,
        padding: 32,
        textAlign: "center",
      }}
    >
      <div style={{ filter: "drop-shadow(0 18px 30px rgba(32, 35, 52, 0.28))" }}>
        <BrandMark size={72} variant="original" />
      </div>
      <div style={{ fontFamily: "var(--font-display)", fontSize: 22, fontWeight: 600 }}>Kotoba Live</div>
      {fatal ? (
        <>
          <div style={{ fontSize: 13, color: "var(--muted)", maxWidth: 380, lineHeight: 1.55 }}>
            {fatal.code === "internal" && fatal.message ? fatal.message : `${fatal.code}: ${fatal.message}`}
          </div>
          <button type="button" className="btn btn-secondary" onClick={onRetry}>
            {translate("fr", "common.retry")}
          </button>
        </>
      ) : (
        <div style={{ fontSize: 12.5, color: "var(--muted)" }}>{translate("fr", "common.loading")}</div>
      )}
    </div>
  );
}
