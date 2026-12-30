export type AppTab = "mixador" | "voicepad" | "dj" | "configuracoes";

export type AudioCategory = "efeitos" | "sons";

export interface AppConfig {
  libraryDir: string;
  masterVolume: number;
  outputDevice: string | null;
}

export interface HotCue {
  index: number;
  positionMs: number;
  label: string;
  color: string;
}

export interface SoundItem {
  id: string;
  name: string;
  category: AudioCategory;
  relativePath: string;
  hotkey: string | null;
  gainDb: number;
  color: string;
  durationMs: number | null;
  bpm: number | null;
  hotCues: HotCue[];
  createdAt: number;
}

export interface AudioDeviceInfo {
  name: string;
  isDefault: boolean;
}

export interface PreviewState {
  itemId: string | null;
  remoteUrl: string | null;
  isPlaying: boolean;
  positionMs: number;
  durationMs: number;
}

export interface VoiceStateEvent {
  activeIds: string[];
  preview: PreviewState;
}

export interface MeterPayload {
  peakL: number;
  peakR: number;
}

export interface BinaryStatus {
  ytDlpInstalled: boolean;
  ytDlpPath: string | null;
  ffmpegInstalled: boolean;
  ffmpegPath: string | null;
  binDir: string;
}

export interface BinaryProgressEvent {
  tool: string;
  stage: string;
  percent: number;
  message: string;
}

export interface YouTubeSearchResult {
  id: string;
  title: string;
  channel: string;
  durationSeconds: number | null;
  durationText: string;
  thumbnail: string | null;
  url: string;
}

export interface YouTubeDownloadRequest {
  url: string;
  fileName: string;
  category: AudioCategory;
  startTime: string | null;
  endTime: string | null;
}

export interface DownloadProgressEvent {
  source: string;
  percent: number;
  status: string;
  done: boolean;
  error: string | null;
}

export interface MyInstantsResult {
  title: string;
  color: string;
  mp3Url: string;
}

export interface UpdateSoundPayload {
  id: string;
  name?: string;
  gainDb?: number;
  color?: string;
  bpm?: number;
}

export interface ChangeLibraryDirResult {
  config: AppConfig;
  movedFiles: number;
  items: SoundItem[];
}

export interface ToastMessage {
  id: string;
  kind: "info" | "success" | "error";
  text: string;
}
