// Types mirroring the Rust `kotoba-core` and Tauri command payloads (camelCase).

export type UiLanguage = "fr" | "en" | "ja";
export type ThemeMode = "system" | "light" | "dark";

export interface LanguageEntry {
  code: string;
  en: string;
  fr: string;
  ja: string;
  native: string;
  rtl: boolean;
}

export interface FontChoice {
  key: string;
  label: string;
  cssFamily: string;
  assFamily: string;
}

export interface SubtitleStyle {
  fontFamily: string;
  fontSize: number;
  textColor: string;
  outlineColor: string;
  outlineWidth: number;
  backgroundColor: string;
  backgroundOpacity: number;
  backgroundPadding: number;
  backgroundRadius: number;
  position: "top" | "center" | "bottom";
  alignment: "center" | "left";
  maxWidthPct: number;
  showOriginal: boolean;
  showTranslation: boolean;
  translationSizeRatio: number;
  translationColor: string;
  translationFirst: boolean;
  shadow: boolean;
  japaneseScript: "kanji" | "hiragana" | "katakana";
}

export interface LiveSettings {
  hotwords?: string;
  learnTerms?: boolean;
  source: "microphone" | "system";
  inputDevice: string | null;
  language: string;
  targetLanguage: string;
  bilingual: boolean;
  autoDetectSeconds: number;
  partialTranslation: boolean;
  threads: number;
  beam: number;
}

export type TranslationProfile = "fast" | "balanced" | "quality";

export interface TranslationSettings {
  profile: TranslationProfile;
  device: "auto" | "cpu" | "gpu";
  threads: number;
  maxCharsPerChunk: number;
  cacheEnabled: boolean;
}

export interface Shortcuts {
  toggleLive: string;
  toggleOverlay: string;
  toggleClickThrough: string;
  toggleMain: string;
}

export interface AppSettings {
  uiLanguage: UiLanguage;
  theme: ThemeMode;
  subtitleStyle: SubtitleStyle;
  live: LiveSettings;
  translation: TranslationSettings;
  shortcuts: Shortcuts;
  overlayClickThrough: boolean;
  overlayAutoShow: boolean;
  showDiagnostics: boolean;
}

export type ModelCategory = "engine" | "asr" | "translation";

export interface ModelFile {
  url: string;
  path: string;
  gzip: boolean;
  sha256: string;
  sizeBytes: number;
}

export interface ModelPack {
  id: string;
  category: ModelCategory;
  name: string;
  description: string;
  languages: string[];
  sourceLanguage?: string;
  targetLanguage?: string;
  engine?: string;
  note?: string;
  files: ModelFile[];
  runtimeFiles: string[];
  recommended: boolean;
  license: string;
  homepage: string;
  approxRamMb: number;
  tags: string[];
}

export type DownloadState = "downloading" | "verifying" | "extracting" | "installed" | "failed" | "cancelled";

export interface DownloadProgress {
  packId: string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  fileIndex: number;
  fileCount: number;
  currentFile: string;
  bytesPerSec: number;
  etaSecs: number | null;
  state: DownloadState;
  error: string | null;
}

export interface ModelStatus {
  pack: ModelPack;
  installed: boolean;
  installedBytes: number;
  diskBytes: number;
  progress: DownloadProgress | null;
}

export interface Word {
  text: string;
  startMs: number;
  endMs: number;
  join?: boolean;
}

export interface Segment {
  id: string;
  startMs: number;
  endMs: number;
  text: string;
  translation?: string | null;
  words?: Word[];
}

export type SourceKind = "file" | "live";

export interface MediaInfo {
  path: string;
  fileName: string;
  format: string;
  durationMs: number;
  sizeBytes: number;
  hasVideo: boolean;
  videoCodec?: string | null;
  width?: number | null;
  height?: number | null;
  fps?: number | null;
  audioCodec?: string | null;
  sampleRate?: number | null;
  channels?: number | null;
  bitRate?: number | null;
  title?: string | null;
}

export interface TranscriptionStats {
  audioDurationMs: number;
  processingMs: number;
  realTimeFactor: number;
  words: number;
  modelLoadMs?: number | null;
  translationMs?: number | null;
}

export interface Transcript {
  id: string;
  title: string;
  sourceKind: SourceKind;
  mediaPath?: string | null;
  media?: MediaInfo | null;
  language: string;
  detectedLanguage?: string | null;
  languageConfidence?: number | null;
  targetLanguage?: string | null;
  translated: boolean;
  bilingual: boolean;
  segments: Segment[];
  modelId?: string | null;
  translationModels: string[];
  createdAt: string;
  updatedAt: string;
  durationMs: number;
  stats?: TranscriptionStats | null;
}

export interface HistoryItem {
  id: string;
  title: string;
  sourceKind: SourceKind;
  language: string;
  targetLanguage?: string | null;
  translated: boolean;
  bilingual: boolean;
  durationMs: number;
  segmentCount: number;
  createdAt: string;
  updatedAt: string;
  mediaPath?: string | null;
  hasMedia: boolean;
}

export interface HistoryStats {
  total: number;
  totalDurationMs: number;
  liveSessions: number;
  fileTranscripts: number;
}

export type AudioSourceKind = "microphone" | "system";

export interface AudioDeviceInfo {
  id: string;
  name: string;
  isDefault: boolean;
  kind: AudioSourceKind;
}

export interface DeviceLists {
  microphones: AudioDeviceInfo[];
  system: AudioDeviceInfo[];
}

export type LiveStatus = "idle" | "starting" | "detectingLanguage" | "listening" | "stopping" | "error";

export interface LiveSnapshot {
  status: LiveStatus;
  source: AudioSourceKind;
  sessionId: string | null;
  language: string | null;
  detectedLanguage: string | null;
  languageConfidence: number | null;
  targetLanguage: string | null;
  translated: boolean;
  bilingual: boolean;
  segments: Segment[];
  partialText: string;
  partialTranslation: string | null;
  startedAtMs: number | null;
  elapsedMs: number;
  audioSeconds: number;
  level: number;
  modelLoading: boolean;
  pendingTranslations: number;
  translationError: string | null;
  rtf: number | null;
  latencyMs: number | null;
  error: string | null;
}

export interface LiveStartRequest {
  source: AudioSourceKind;
  device: string | null;
  language: string;
  targetLanguage: string;
  bilingual: boolean;
  partialTranslation: boolean;
  beam?: number;
  threads?: number;
}

export interface LiveLevel {
  level: number;
  elapsedMs: number;
  audioSeconds: number;
}

export type JobPhase =
  | "probing"
  | "decodingAudio"
  | "detectingLanguage"
  | "loadingModel"
  | "transcribing"
  | "translating"
  | "encoding"
  | "done"
  | "failed"
  | "cancelled";

export interface JobProgress {
  jobId: string;
  phase: JobPhase;
  progress: number;
  overall: number | null;
  message: string | null;
  detail: string | null;
}

export type ContentMode = "bilingual" | "source" | "translation";
export type ExportFormat = "srt" | "vtt" | "txt" | "json";

export interface TranslationCapabilities {
  gpuBackend: string | null;
  cpuThreads: number;
  runtime: string;
}

export interface FfmpegInfo {
  version: string;
  path: string;
  ffprobePath: string;
}

export interface AppInfo {
  version: string;
  os: string;
  arch: string;
  dataDir: string;
  modelsDir: string;
  recordingsDir: string;
  ffmpeg: FfmpegInfo | null;
  ffmpegError: string | null;
  translation: TranslationCapabilities;
  gpuBackend: string | null;
}

export interface UpdateInfo {
  version: string;
  currentVersion: string;
  date: string | null;
  notes: string | null;
}

export interface UpdateCheck {
  update: UpdateInfo | null;
  canInstall: boolean;
}

export interface UpdateProgress {
  stage: "downloading" | "installing" | "restarting";
  downloaded: number;
  total: number | null;
}

export interface OverlayState {
  visible: boolean;
  clickThrough: boolean;
}

export interface TestFlags {
  liveTestAudio: boolean;
  autostartLive: boolean;
}

export interface Bootstrap {
  info: AppInfo;
  settings: AppSettings;
  languages: LanguageEntry[];
  fonts: FontChoice[];
  translationLanguages: string[];
  models: ModelStatus[];
  historyStats: HistoryStats;
  devices: DeviceLists;
  live: LiveSnapshot;
  overlay: OverlayState;
  startRoute: string | null;
  testFlags: TestFlags;
}

export interface ApiError {
  code: string;
  message: string;
  detail?: Record<string, unknown> | null;
}

export interface TranscribeFileRequest {
  jobId: string;
  path: string;
  language: string;
  targetLanguage: string;
  bilingual: boolean;
  beam: number;
  threads?: number;
  title?: string | null;
  contextPhrases?: string[];
  studioModel?: string;
  whisperModel?: string;
  qwenModel?: string;
  qwenMmproj?: string;
  saveHistory?: boolean;
}

export interface BurnRequest {
  jobId: string;
  inputPath: string;
  outputPath: string;
  transcript: Transcript;
  style?: SubtitleStyle | null;
  contentMode: ContentMode;
  crf: number;
  preset: string;
  hardwareEncoder?: string | null;
  bilingual?: boolean | null;
}

export interface SettingsUpdateResult {
  settings: AppSettings;
  warnings: string[];
}

export type Route = "live" | "import" | "editor" | "history" | "models" | "settings";
