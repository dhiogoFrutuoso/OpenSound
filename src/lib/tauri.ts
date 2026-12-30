import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppConfig,
  AudioCategory,
  AudioDeviceInfo,
  BinaryStatus,
  ChangeLibraryDirResult,
  MyInstantsResult,
  PreviewState,
  SoundItem,
  UpdateSoundPayload,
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

  playEffect: (id: string) => invoke<void>("play_effect", { id }),
  playPreview: (id: string) => invoke<PreviewState>("play_preview", { id }),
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
  deleteSoundItem: (id: string) => invoke<SoundItem[]>("delete_sound_item", { id }),

  checkBinaries: () => invoke<BinaryStatus>("check_binaries"),
  installBinaries: () => invoke<BinaryStatus>("install_binaries"),

  searchYoutube: (query: string) =>
    invoke<YouTubeSearchResult[]>("search_youtube", { query }),
  downloadYoutubeAudio: (request: YouTubeDownloadRequest) =>
    invoke<SoundItem[]>("download_youtube_audio", { request }),

  searchMyinstants: (query: string) =>
    invoke<MyInstantsResult[]>("search_myinstants", { query }),
  previewRemoteAudio: (url: string) =>
    invoke<PreviewState>("preview_remote_audio", { url }),
  downloadMyinstantsSound: (
    title: string,
    mp3Url: string,
    category: AudioCategory
  ) =>
    invoke<SoundItem[]>("download_myinstants_sound", {
      title,
      mp3Url,
      category,
    }),

  importLocalFiles: (paths: string[], category: AudioCategory) =>
    invoke<SoundItem[]>("import_local_files", { paths, category }),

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
  if (Math.abs(db) < 0.05) return "0.0 dB";
  return `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`;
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

/** Formats Tauri shortcut strings nicely for UI badges (e.g. `Control+KeyA` -> `Ctrl + A`). */
export function formatShortcutLabel(shortcut: string): string {
  return shortcut
    .split("+")
    .map((part) => {
      if (part === "Control" || part === "CommandOrControl") return "Ctrl";
      if (part.startsWith("Key")) return part.slice(3);
      if (part.startsWith("Digit")) return part.slice(5);
      if (part.startsWith("Numpad")) return `Num ${part.slice(6)}`;
      return part;
    })
    .join(" + ");
}

export const PAD_COLOR_SWATCHES = [
  "#6366f1",
  "#8b5cf6",
  "#ec4899",
  "#f43f5e",
  "#f97316",
  "#eab308",
  "#10b981",
  "#14b8a6",
  "#06b6d4",
  "#3b82f6",
];
