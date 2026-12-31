export type AppTab = "mixador" | "voicepad" | "dj" | "configuracoes";

export type AudioCategory = "efeitos" | "sons";

export interface AppConfig {
  libraryDir: string;
  masterVolume: number;
  sfxMasterGainDb: number;
  outputDevice: string | null;
  mixer: MixerConfig;
  apo: ApoConfig;
  dj: DjConfig;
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

// -----------------------------------------------------------------------------
// Phase 3 (Block B): Native Windows APO Direct Microphone Injection Types
// -----------------------------------------------------------------------------

export type ApoInjectionMode = "passThrough" | "mixAdditive" | "replaceWithBus";

export type ApoEndpointStatus =
  | "active"
  | "waitingAudio"
  | "notInstalled"
  | "enhancementsDisabled"
  | "needsReapply";

export interface ApoMicInfo {
  endpointId: string;
  name: string;
  isDefault: boolean;
  status: ApoEndpointStatus;
}

export interface ApoConfig {
  enabled: boolean;
  mode: ApoInjectionMode;
  targetEndpointId: string | null;
  targetEndpointName: string | null;
}

export interface ApoDiagnosticsInfo {
  installedDllPath: string;
  dllInstalled: boolean;
  dllBuildStatus: string;
  sharedMemPath: string;
  sharedMemReady: boolean;
  framesProcessed: number;
  apoHeartbeatMs: number;
  appHeartbeatMs: number;
  debugLogPath: string;
  lastLogLine: string | null;
}

export interface ApoStatusSnapshot {
  dllAvailable: boolean;
  sharedMemGlobal: boolean;
  apoFlowing: boolean;
  micSampleRate: number;
  micChannels: number;
  anyInstalled: boolean;
  config: ApoConfig;
  microphones: ApoMicInfo[];
  diagnostics: ApoDiagnosticsInfo;
}

// -----------------------------------------------------------------------------
// Phase 3 (Block A): Live Battle DJ Dual-Deck, FX Rack, Keyboard & MIDI Types
// -----------------------------------------------------------------------------

export type DeckId = "A" | "B";
export type CrossfaderCurve = "smooth" | "scratchCut";
export type VinylBrakeSpeed = "short" | "medium" | "long";
export type DjFxType = "echo" | "reverb" | "flanger" | "gater";
export type DjFxTarget = "deckA" | "deckB" | "master";

export interface WaveformPeak {
  peak: number;
  low: number;
  high: number;
}

export interface DjDeckLoadedPayload {
  deck: DeckId;
  itemId: string;
  name: string;
  relativePath: string;
  durationMs: number;
  bpm: number;
  hotCues: HotCue[];
  peaks: WaveformPeak[];
}

export interface DjDeckTelemetry {
  loaded: boolean;
  playing: boolean;
  positionMs: number;
  slipPositionMs: number;
  durationMs: number;
  effectiveBpm: number;
  baseBpm: number;
  pitchPercent: number;
  speed: number;
  platterAngleRad: number;
  slipEnabled: boolean;
  slipActive: boolean;
  keyLock: boolean;
  cueEnabled: boolean;
  phoneEnabled: boolean;
  callEnabled: boolean;
  platterTouched: boolean;
  loopActive: boolean;
  loopStartMs: number;
  loopEndMs: number;
  loopBeats: number;
  rollActive: boolean;
  beatCutActive: boolean;
  reverseActive: boolean;
  echoOutActive: boolean;
  peakL: number;
  peakR: number;
}

export interface DjTelemetryFrame {
  deckA: DjDeckTelemetry;
  deckB: DjDeckTelemetry;
  crossfader: number;
  masterPeakL: number;
  masterPeakR: number;
  cuePeakL: number;
  cuePeakR: number;
}

export interface DjDeckParamsPayload {
  deck: DeckId;
  gainDb?: number;
  pitchPercent?: number;
  eqLowDb?: number;
  eqMidDb?: number;
  eqHighDb?: number;
  killLow?: boolean;
  killMid?: boolean;
  killHigh?: boolean;
  filter?: number;
  slipEnabled?: boolean;
  keyLock?: boolean;
  cueEnabled?: boolean;
  phoneEnabled?: boolean;
  callEnabled?: boolean;
}

export interface DjKeyboardBindings {
  deckACues: [string, string, string, string];
  deckBCues: [string, string, string, string];
  deckABeatCut: string;
  deckBBeatCut: string;
  deckARoll8: string;
  deckARoll16: string;
  deckBRoll8: string;
  deckBRoll16: string;
  deckABackspin: string;
  deckBBackspin: string;
  deckABrake: string;
  deckBBrake: string;
  deckAReverse: string;
  deckBReverse: string;
  crossfaderLeft: string;
  crossfaderCenter: string;
  crossfaderRight: string;
  miniDockKeys: [string, string, string, string, string, string];
}

export interface MidiMapping {
  id: string;
  statusType: number;
  channel: number;
  control: number;
  action: string;
}

export interface MidiDeviceInfo {
  index: number;
  name: string;
}

export interface MidiLearnEvent {
  statusType: number;
  channel: number;
  control: number;
  value: number;
  label: string;
}

export interface DjConfig {
  crossfaderCurve: CrossfaderCurve;
  eqKillMomentary: boolean;
  brakeSpeed: VinylBrakeSpeed;
  cueDeviceId: string | null;
  cueDeviceName: string | null;
  cueMix: number;
  cueVolume: number;
  scratchSensitivity: number;
  keyboardModeEnabled: boolean;
  keybindings: DjKeyboardBindings;
  miniDockIds: string[];
  midiDeviceName: string | null;
  midiMappings: MidiMapping[];
}
