import { Channel, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  ApoInjectionMode,
  ApoStatusSnapshot,
  AppConfig,
  AudioAppSession,
  AudioCategory,
  AudioDeviceInfo,
  BinaryProgressEvent,
  BinaryStatus,
  ChangeLibraryDirResult,
  CrossfaderCurve,
  DeckId,
  DjConfig,
  DjDeckLoadedPayload,
  DjDeckParamsPayload,
  DjFxTarget,
  DjFxType,
  DjTelemetryFrame,
  DownloadProgressEvent,
  HotCue,
  MidiDeviceInfo,
  MidiMapping,
  MixerBusId,
  MixerConfig,
  MixerDevicesSnapshot,
  MixerMeterFrame,
  MyInstantsResult,
  PreviewState,
  SoundItem,
  UpdateMasterParamsPayload,
  UpdateSoundPayload,
  UpdateStripParamsPayload,
  VoiceStateEvent,
  YouTubeDownloadRequest,
  YouTubeSearchResult,
} from "../types";

export const tauriApi = {
  getConfig: () => invoke<AppConfig>("get_config"),
  getLibrary: () => invoke<SoundItem[]>("get_library"),
  refreshLibrary: () => invoke<SoundItem[]>("refresh_library"),
  changeLibraryDir: (newDir: string, moveExisting: boolean) =>
    invoke<ChangeLibraryDirResult>("change_library_dir", {
      newDir,
      moveExisting,
    }),
  openLibraryInExplorer: () => invoke<void>("open_library_in_explorer"),

  listOutputDevices: () => invoke<AudioDeviceInfo[]>("list_output_devices"),
  getActiveOutputDevice: () =>
    invoke<string | null>("get_active_output_device"),
  setOutputDevice: (deviceName: string | null) =>
    invoke<string>("set_output_device", { deviceName }),
  setMasterVolume: (volume: number) =>
    invoke<number>("set_master_volume", { volume }),
  setSfxMasterGain: (gainDb: number, persist: boolean) =>
    invoke<number>("set_sfx_master_gain", { gainDb, persist }),

  playEffect: (id: string) => invoke<void>("play_effect", { id }),
  playPreview: (id: string) => invoke<PreviewState>("play_preview", { id }),
  setItemLiveGain: (id: string, gainDb: number) =>
    invoke<void>("set_item_live_gain", { id, gainDb }),
  pausePreview: () => invoke<void>("pause_preview"),
  resumePreview: () => invoke<void>("resume_preview"),
  seekPreview: (positionMs: number) =>
    invoke<void>("seek_preview", { positionMs }),
  stopPreview: () => invoke<void>("stop_preview"),
  stopAll: () => invoke<void>("stop_all"),
  getVoiceState: () => invoke<VoiceStateEvent>("get_voice_state"),

  updateSoundItem: (payload: UpdateSoundPayload) =>
    invoke<SoundItem>("update_sound_item", { payload }),
  setSoundHotkey: (id: string, hotkey: string | null) =>
    invoke<SoundItem>("set_sound_hotkey", { id, hotkey }),
  deleteSoundItem: (id: string) =>
    invoke<SoundItem[]>("delete_sound_item", { id }),

  checkBinaries: () => invoke<BinaryStatus>("check_binaries"),
  installBinaries: (onProgress: (ev: BinaryProgressEvent) => void) => {
    const channel = new Channel<BinaryProgressEvent>();
    channel.onmessage = onProgress;
    return invoke<BinaryStatus>("install_binaries", { onProgress: channel });
  },

  searchYoutube: (query: string) =>
    invoke<YouTubeSearchResult[]>("search_youtube", { query }),
  downloadYoutubeAudio: (
    request: YouTubeDownloadRequest,
    onProgress: (ev: DownloadProgressEvent) => void
  ) => {
    const channel = new Channel<DownloadProgressEvent>();
    channel.onmessage = onProgress;
    return invoke<SoundItem[]>("download_youtube_audio", {
      request,
      onProgress: channel,
    });
  },

  searchMyinstants: (query: string) =>
    invoke<MyInstantsResult[]>("search_myinstants", { query }),
  previewRemoteAudio: (url: string) =>
    invoke<PreviewState>("preview_remote_audio", { url }),
  downloadMyinstantsSound: (
    title: string,
    mp3Url: string,
    category: AudioCategory,
    onProgress: (ev: DownloadProgressEvent) => void
  ) => {
    const channel = new Channel<DownloadProgressEvent>();
    channel.onmessage = onProgress;
    return invoke<SoundItem[]>("download_myinstants_sound", {
      title,
      mp3Url,
      category,
      onProgress: channel,
    });
  },

  importLocalFiles: (paths: string[], category: AudioCategory) =>
    invoke<SoundItem[]>("import_local_files", { paths, category }),

  // Phase 2: Real-Time Windows Mixer API
  getMixerState: () => invoke<MixerConfig>("get_mixer_state"),
  listMixerDevices: () => invoke<MixerDevicesSnapshot>("list_mixer_devices"),
  listAudioSessions: () => invoke<AudioAppSession[]>("list_audio_sessions"),
  setStripHardwareDevice: (
    stripId: string,
    deviceId: string | null,
    deviceName: string | null
  ) =>
    invoke<MixerConfig>("set_strip_hardware_device", {
      stripId,
      deviceId,
      deviceName,
    }),
  setStripAppProcess: (
    stripId: string,
    pid: number | null,
    appName: string | null
  ) =>
    invoke<MixerConfig>("set_strip_app_process", {
      stripId,
      pid,
      appName,
    }),
  updateStripParams: (payload: UpdateStripParamsPayload, persist: boolean) =>
    invoke<MixerConfig>("update_strip_params", { payload, persist }),
  addAppStrip: () => invoke<MixerConfig>("add_app_strip"),
  removeAppStrip: (stripId: string) =>
    invoke<MixerConfig>("remove_app_strip", { stripId }),
  setMasterBusDevice: (busId: MixerBusId, deviceId: string | null) =>
    invoke<MixerConfig>("set_master_bus_device", { busId, deviceId }),
  updateMasterParams: (payload: UpdateMasterParamsPayload, persist: boolean) =>
    invoke<MixerConfig>("update_master_params", { payload, persist }),
  subscribeMixerMeters: (onFrame: (frame: MixerMeterFrame) => void) => {
    const channel = new Channel<MixerMeterFrame>();
    channel.onmessage = onFrame;
    return invoke<void>("subscribe_mixer_meters", { onMeter: channel });
  },
  unsubscribeMixerMeters: () => invoke<void>("unsubscribe_mixer_meters"),
  openVbCablePage: () => invoke<void>("open_vb_cable_page"),

  // Phase 3 Block B: Native Windows APO Direct Mic Injection
  getApoStatus: () => invoke<ApoStatusSnapshot>("get_apo_status"),
  installApoMicrophone: (
    endpointId: string,
    friendlyName: string,
    mode: ApoInjectionMode
  ) =>
    invoke<ApoStatusSnapshot>("install_apo_microphone", {
      endpointId,
      friendlyName,
      mode,
    }),
  uninstallApoMicrophone: (endpointId: string) =>
    invoke<ApoStatusSnapshot>("uninstall_apo_microphone", { endpointId }),
  setApoMode: (mode: ApoInjectionMode, enabled: boolean) =>
    invoke<ApoStatusSnapshot>("set_apo_mode", { mode, enabled }),
  openApoDebugLog: () => invoke<void>("open_apo_debug_log"),
  reinitializeAudioStreams: () => invoke<void>("reinitialize_audio_streams"),

  // Phase 3 Block A: Live Battle DJ Dual-Deck, FX Rack, CUE & MIDI
  getDjConfig: () => invoke<DjConfig>("get_dj_config"),
  updateDjConfig: (config: DjConfig) =>
    invoke<DjConfig>("update_dj_config", { config }),
  djLoadTrack: (deck: DeckId, itemId: string) =>
    invoke<DjDeckLoadedPayload>("dj_load_track", { deck, itemId }),
  djUnloadTrack: (deck: DeckId) => invoke<void>("dj_unload_track", { deck }),
  djSetPlaying: (deck: DeckId, playing: boolean) =>
    invoke<void>("dj_set_playing", { deck, playing }),
  djSeek: (deck: DeckId, positionMs: number) =>
    invoke<void>("dj_seek", { deck, positionMs }),
  djJumpHotCue: (deck: DeckId, positionMs: number) =>
    invoke<void>("dj_jump_hot_cue", { deck, positionMs }),
  djSetHotCue: (
    itemId: string,
    index: number,
    positionMs: number,
    label: string,
    color: string
  ) =>
    invoke<HotCue[]>("dj_set_hot_cue", {
      itemId,
      index,
      positionMs,
      label,
      color,
    }),
  djClearHotCue: (itemId: string, index: number) =>
    invoke<HotCue[]>("dj_clear_hot_cue", { itemId, index }),
  djSetBpm: (deck: DeckId, itemId: string | null, bpm: number) =>
    invoke<number>("dj_set_bpm", { deck, itemId, bpm }),
  djScaleBpm: (
    deck: DeckId,
    itemId: string | null,
    relativePath: string | null,
    factor: number
  ) =>
    invoke<number>("dj_scale_bpm", {
      deck,
      itemId,
      relativePath,
      factor,
    }),
  djSetDeckParams: (payload: DjDeckParamsPayload) =>
    invoke<void>("dj_set_deck_params", { payload }),
  djPlatterTouch: (deck: DeckId, active: boolean) =>
    invoke<void>("dj_platter_touch", { deck, active }),
  djPlatterDelta: (deck: DeckId, deltaSamples: number) =>
    invoke<void>("dj_platter_delta", { deck, deltaSamples }),
  djJogTouch: (deck: DeckId, active: boolean) =>
    invoke<void>("dj_jog_touch", { deck, active }),
  djJogVelocity: (deck: DeckId, velocity: number) =>
    invoke<void>("dj_jog_velocity", { deck, velocity }),
  djJogNudge: (deck: DeckId, delta: number) =>
    invoke<void>("dj_jog_nudge", { deck, delta }),
  djTriggerBackspin: (deck: DeckId) =>
    invoke<void>("dj_trigger_backspin", { deck }),
  djSetVinylBrake: (deck: DeckId, active: boolean, durationMs: number) =>
    invoke<void>("dj_set_vinyl_brake", { deck, active, durationMs }),
  djSetReverse: (deck: DeckId, active: boolean) =>
    invoke<void>("dj_set_reverse", { deck, active }),
  djSetBeatCut: (deck: DeckId, active: boolean) =>
    invoke<void>("dj_set_beat_cut", { deck, active }),
  djSetBeatRoll: (deck: DeckId, active: boolean, beats: number) =>
    invoke<void>("dj_set_beat_roll", { deck, active, beats }),
  djSetAutoLoop: (deck: DeckId, beats: number) =>
    invoke<void>("dj_set_auto_loop", { deck, beats }),
  djScaleLoop: (deck: DeckId, factor: number) =>
    invoke<void>("dj_scale_loop", { deck, factor }),
  djClearLoop: (deck: DeckId) => invoke<void>("dj_clear_loop", { deck }),
  djSyncDeck: (deck: DeckId) => invoke<void>("dj_sync_deck", { deck }),
  djSetCrossfader: (value: number, curve?: CrossfaderCurve) =>
    invoke<void>("dj_set_crossfader", { value, curve: curve ?? null }),
  djSetCueOutput: (deviceId: string | null) =>
    invoke<DjConfig>("dj_set_cue_output", { deviceId }),
  djSetCueMix: (cueMix: number, cueVolume: number, persist: boolean) =>
    invoke<void>("dj_set_cue_mix", { cueMix, cueVolume, persist }),
  djSetFx: (
    fxType: DjFxType,
    target: DjFxTarget,
    enabled: boolean,
    dryWet: number,
    beatDivision: number
  ) =>
    invoke<void>("dj_set_fx", {
      fxType,
      target,
      enabled,
      dryWet,
      beatDivision,
    }),
  djTriggerEchoOut: (deck: DeckId) =>
    invoke<void>("dj_trigger_echo_out", { deck }),
  subscribeDjTelemetry: (onFrame: (frame: DjTelemetryFrame) => void) => {
    const channel = new Channel<DjTelemetryFrame>();
    channel.onmessage = onFrame;
    return invoke<void>("subscribe_dj_telemetry", { onFrame: channel });
  },
  unsubscribeDjTelemetry: () => invoke<void>("unsubscribe_dj_telemetry"),

  listMidiDevices: () => invoke<MidiDeviceInfo[]>("list_midi_devices"),
  connectMidiDevice: (deviceName: string | null) =>
    invoke<string | null>("connect_midi_device", { deviceName }),
  setMidiLearn: (enabled: boolean) =>
    invoke<void>("set_midi_learn", { enabled }),
  saveMidiMappings: (mappings: MidiMapping[]) =>
    invoke<MidiMapping[]>("save_midi_mappings", { mappings }),

  pickFolderDialog: async (defaultPath?: string): Promise<string | null> => {
    const selected = await open({
      directory: true,
      multiple: false,
      defaultPath,
      title: "Escolher pasta da Biblioteca OpenSound",
    });
    return typeof selected === "string" ? selected : null;
  },

  pickAudioFilesDialog: async (): Promise<string[]> => {
    const selected = await open({
      directory: false,
      multiple: true,
      title: "Selecionar arquivos de áudio",
      filters: [
        {
          name: "Arquivos de Áudio",
          extensions: ["mp3", "wav", "ogg", "flac"],
        },
      ],
    });
    if (Array.isArray(selected)) {
      return selected.filter((p): p is string => typeof p === "string");
    }
    if (typeof selected === "string") {
      return [selected];
    }
    return [];
  },
};

export function formatDurationMs(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || Number.isNaN(ms) || ms <= 0) {
    return "0:00";
  }
  const totalSec = Math.floor(ms / 1000);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${mins}:${secs.toString().padStart(2, "0")}`;
}

export function formatDb(db: number): string {
  if (!Number.isFinite(db) || db <= -59.5) return "-∞ dB";
  if (Math.abs(db) < 0.05) return "0.0 dB";
  return `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`;
}

export function linearToMasterDb(linear: number): number {
  if (!Number.isFinite(linear) || linear <= 0.001) return -60;
  return Math.max(-60, 20 * Math.log10(linear));
}

/**
 * Converts a browser KeyboardEvent into a valid `tauri-plugin-global-shortcut`
 * accelerator string (e.g. `Control+Shift+KeyA`, `Alt+Digit1`, `F8`).
 */
export function keyboardEventToShortcut(e: KeyboardEvent): string | null {
  const ignoredCodes = new Set([
    "ControlLeft",
    "ControlRight",
    "ShiftLeft",
    "ShiftRight",
    "AltLeft",
    "AltRight",
    "MetaLeft",
    "MetaRight",
    "CapsLock",
    "NumLock",
    "ScrollLock",
    "Escape",
  ]);
  if (ignoredCodes.has(e.code)) {
    return null;
  }

  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Control");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Super");

  const keyCode = mapEventCodeToAccelerator(e.code);
  if (!keyCode) return null;

  parts.push(keyCode);
  return parts.join("+");
}

function mapEventCodeToAccelerator(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code;
  if (/^Digit[0-9]$/.test(code)) return code;
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  if (/^Numpad[0-9]$/.test(code)) return code;

  const specialMap: Record<string, string> = {
    Space: "Space",
    Enter: "Enter",
    Backspace: "Backspace",
    Delete: "Delete",
    Insert: "Insert",
    Home: "Home",
    End: "End",
    PageUp: "PageUp",
    PageDown: "PageDown",
    ArrowUp: "ArrowUp",
    ArrowDown: "ArrowDown",
    ArrowLeft: "ArrowLeft",
    ArrowRight: "ArrowRight",
    Minus: "Minus",
    Equal: "Equal",
    BracketLeft: "BracketLeft",
    BracketRight: "BracketRight",
    Backslash: "Backslash",
    Semicolon: "Semicolon",
    Quote: "Quote",
    Comma: "Comma",
    Period: "Period",
    Slash: "Slash",
    Backquote: "Backquote",
    NumpadAdd: "NumpadAdd",
    NumpadSubtract: "NumpadSubtract",
    NumpadMultiply: "NumpadMultiply",
    NumpadDivide: "NumpadDivide",
    NumpadDecimal: "NumpadDecimal",
    NumpadEnter: "NumpadEnter",
  };

  return specialMap[code] ?? null;
}

/** Formats Tauri shortcut strings cleanly for hardware keycap badges. */
export function formatShortcutLabel(shortcut: string): string {
  return shortcut
    .split("+")
    .map((part) => {
      if (part === "Control" || part === "CommandOrControl") return "CTRL";
      if (part === "Alt") return "ALT";
      if (part === "Shift") return "SHIFT";
      if (part === "Super") return "WIN";
      if (part.startsWith("Key")) return part.slice(3);
      if (part.startsWith("Digit")) return part.slice(5);
      if (part.startsWith("Numpad")) return `NUM ${part.slice(6)}`;
      return part.toUpperCase();
    })
    .join("+");
}

/** Calibrated studio hardware pad color swatches (synced with Rust `STUDIO_PAD_PALETTE`). */
export const PAD_COLOR_SWATCHES = [
  "#F59E0B",
  "#38BDF8",
  "#22C55E",
  "#EF4444",
  "#FB923C",
  "#14B8A6",
  "#EAB308",
  "#60A5FA",
  "#F43F5E",
  "#84CC16",
] as const;
