export type AppTab = "mixador" | "voicepad" | "dj" | "configuracoes";

export type AudioCategory = "efeitos" | "sons";

export interface AppConfig {
  libraryDir: string;
  masterVolume: number;
  outputDevice: string | null;
  mixer: MixerConfig;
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

// -----------------------------------------------------------------------------
// Phase 2: Real-Time Windows Mixer Types
// -----------------------------------------------------------------------------

export type MixerBusId = "A1" | "A2" | "A3" | "B1" | "B2";
export type StripKind = "hardware" | "app" | "internal";

export interface EqSettings {
  enabled: boolean;
  lowDb: number;
  midDb: number;
  highDb: number;
}

export interface NoiseGateSettings {
  enabled: boolean;
  thresholdDb: number;
  attackMs: number;
  releaseMs: number;
}

export interface CompressorSettings {
  enabled: boolean;
  thresholdDb: number;
  ratio: number;
  makeupDb: number;
}

export interface RoutingMatrix {
  a1: boolean;
  a2: boolean;
  a3: boolean;
  b1: boolean;
  b2: boolean;
}

export interface StripConfig {
  id: string;
  label: string;
  kind: StripKind;
  deviceId: string | null;
  deviceName: string | null;
  appPid: number | null;
  appName: string | null;
  gainDb: number;
  muted: boolean;
  solo: boolean;
  mono: boolean;
  gate: NoiseGateSettings;
  compressor: CompressorSettings;
  eq: EqSettings;
  routing: RoutingMatrix;
}

export interface MasterBusConfig {
  id: MixerBusId;
  label: string;
  isVirtual: boolean;
  deviceId: string | null;
  deviceName: string | null;
  gainDb: number;
  muted: boolean;
  mono: boolean;
  eq: EqSettings;
}

export interface MixerConfig {
  strips: StripConfig[];
  masters: MasterBusConfig[];
}

export interface MixerDeviceInfo {
  id: string;
  name: string;
  isDefault: boolean;
  isVirtual: boolean;
}

export interface AudioAppSession {
  pid: number;
  processName: string;
  displayName: string;
  isActive: boolean;
}

export interface VirtualCableStatus {
  detected: boolean;
  detectedDevices: string[];
  recommendedUrl: string;
}

export interface MixerDevicesSnapshot {
  captureDevices: MixerDeviceInfo[];
  renderDevices: MixerDeviceInfo[];
  virtualCable: VirtualCableStatus;
}

export interface ChannelMeterLevel {
  id: string;
  peakL: number;
  peakR: number;
  rmsL: number;
  rmsR: number;
  gateOpen: boolean;
  gainReductionDb: number;
}

export interface MixerMeterFrame {
  strips: ChannelMeterLevel[];
  masters: ChannelMeterLevel[];
}

export interface UpdateStripParamsPayload {
  id: string;
  label?: string;
  gainDb?: number;
  muted?: boolean;
  solo?: boolean;
  mono?: boolean;
  gate?: NoiseGateSettings;
  compressor?: CompressorSettings;
  eq?: EqSettings;
  routing?: RoutingMatrix;
}

export interface UpdateMasterParamsPayload {
  id: MixerBusId;
  gainDb?: number;
  muted?: boolean;
  mono?: boolean;
  eq?: EqSettings;
}
