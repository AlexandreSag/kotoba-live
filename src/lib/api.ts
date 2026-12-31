import { invoke } from "@tauri-apps/api/core";
import { normalizeError } from "./errors";
import type {
  ApiError,
  AppSettings,
  AudioDeviceInfo,
  Bootstrap,
  BurnRequest,
  ContentMode,
  DeviceLists,
  DownloadProgress,
  ExportFormat,
  HistoryItem,
  HistoryStats,
  JobProgress,
  LanguageEntry,
  LiveSnapshot,
  LiveStartRequest,
  MediaInfo,
  ModelStatus,
  OverlayState,
  SettingsUpdateResult,
  SubtitleStyle,
  Transcript,
  TranscribeFileRequest,
  TranslationCapabilities,
  UpdateCheck,
  UpdateInfo,
} from "./types";

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw normalizeError(e) as ApiError;
  }
}

export const api = {
  bootstrap: () => call<Bootstrap>("app_bootstrap"),
  settingsGet: () => call<AppSettings>("settings_get"),
  settingsUpdate: (settings: AppSettings) => call<SettingsUpdateResult>("settings_update", { settings }),

  modelsList: () => call<ModelStatus[]>("models_list"),
  modelInstall: (packId: string) => call<void>("model_install", { packId }),
  modelCancel: (packId: string) => call<void>("model_cancel", { packId }),
  modelRemove: (packId: string) => call<void>("model_remove", { packId }),

  historyList: (query?: string) => call<HistoryItem[]>("history_list", { query: query ?? null }),
  historyGet: (id: string) => call<Transcript | null>("history_get", { id }),
  historyDelete: (id: string) => call<boolean>("history_delete", { id }),
  historyClear: () => call<number>("history_clear"),
  historyStats: () => call<HistoryStats>("history_stats"),
  saveTranscript: (transcript: Transcript) => call<Transcript>("save_transcript", { transcript }),

  probeMedia: (path: string) => call<MediaInfo>("probe_media", { path }),
  transcribeFile: (request: TranscribeFileRequest) => call<Transcript>("transcribe_file", { request }),
  burnSubtitles: (request: BurnRequest) => call<string>("burn_subtitles", { request }),
  cancelJob: (jobId: string) => call<boolean>("cancel_job", { jobId }),
  exportTranscript: (transcript: Transcript, format: ExportFormat, mode: ContentMode, path: string) =>
    call<string>("export_transcript", { request: { transcript, format, mode, path } }),

  liveStart: (request: LiveStartRequest) => call<LiveSnapshot>("live_start", { request }),
  liveStop: () => call<void>("live_stop"),
  liveSnapshot: () => call<LiveSnapshot>("live_snapshot"),
  audioListDevices: () => call<DeviceLists>("audio_list_devices"),
  audioSources: () => call<AudioDeviceInfo[]>("audio_sources"),

  overlaySetVisible: (visible: boolean) => call<void>("overlay_set_visible", { visible }),
  overlaySetClickThrough: (enabled: boolean) => call<void>("overlay_set_click_through", { enabled }),
  overlayGetState: () => call<OverlayState>("overlay_get_state"),
  overlayResetPosition: () => call<void>("overlay_reset_position"),

  translationCapabilities: () => call<TranslationCapabilities>("translation_capabilities"),
  clearTranslationCache: () => call<boolean>("clear_translation_cache"),
  revealInFolder: (path: string) => call<void>("reveal_in_folder", { path }),
  openInBrowser: (url: string) => call<void>("open_in_browser", { url }),
  translationLanguages: () => call<{ code: string; name: string }[]>("translation_languages"),
  uiLanguages: () => call<LanguageEntry[]>("ui_languages"),

  updateCheck: () => call<UpdateCheck>("update_check"),
  updateInstall: () => call<UpdateInfo>("update_install"),
};

export type { DownloadProgress, JobProgress, SubtitleStyle };
