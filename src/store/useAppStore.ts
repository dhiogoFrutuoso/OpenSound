import { create } from "zustand";
import { tauriApi } from "../lib/tauri";
import type {
  AppConfig,
  AppTab,
  AudioDeviceInfo,
  BinaryProgressEvent,
  BinaryStatus,
  SoundItem,
  ToastMessage,
  UpdateSoundPayload,
  VoiceStateEvent,
} from "../types";

interface AppStoreState {
  initialized: boolean;
  activeTab: AppTab;
  config: AppConfig | null;
  items: SoundItem[];
  devices: AudioDeviceInfo[];
  activeDeviceName: string | null;
  voiceState: VoiceStateEvent;
  binaryStatus: BinaryStatus | null;
  binaryProgress: BinaryProgressEvent | null;
  installingBinaries: boolean;
  downloadModalOpen: boolean;
  pendingLibraryDir: string | null;
  changingLibraryDir: boolean;
  toasts: ToastMessage[];

  setActiveTab: (tab: AppTab) => void;
  setDownloadModalOpen: (open: boolean) => void;
  setItemsFromEvent: (items: SoundItem[]) => void;
  setVoiceStateFromEvent: (voiceState: VoiceStateEvent) => void;
  pushToast: (kind: ToastMessage["kind"], text: string) => void;
  dismissToast: (id: string) => void;

  initialize: () => Promise<void>;
  refreshLibrary: () => Promise<void>;
  refreshDevices: () => Promise<void>;
  setOutputDevice: (deviceName: string) => Promise<void>;
  setMasterVolume: (volume: number) => Promise<void>;
  playEffect: (id: string) => Promise<void>;
  toggleSongPreview: (id: string) => Promise<void>;
  seekPreview: (positionMs: number) => Promise<void>;
  stopAll: () => Promise<void>;
  setItemLiveGain: (id: string, gainDb: number) => void;
  updateSound: (payload: UpdateSoundPayload) => Promise<SoundItem | null>;
  setSoundHotkey: (id: string, hotkey: string | null) => Promise<SoundItem | null>;
  deleteSound: (id: string) => Promise<void>;
  pickLibraryDirectory: () => Promise<void>;
  cancelPendingLibraryDir: () => void;
  confirmLibraryDirChange: (moveExisting: boolean) => Promise<void>;
  openLibraryInExplorer: () => Promise<void>;
  checkBinaries: () => Promise<BinaryStatus | null>;
  installBinaries: () => Promise<void>;
}

const emptyVoiceState: VoiceStateEvent = {
  activeIds: [],
  preview: {
    itemId: null,
    remoteUrl: null,
    isPlaying: false,
    positionMs: 0,
    durationMs: 0,
  },
};

export const useAppStore = create<AppStoreState>((set, get) => ({
  initialized: false,
  activeTab: "voicepad",
  config: null,
  items: [],
  devices: [],
  activeDeviceName: null,
  voiceState: emptyVoiceState,
  binaryStatus: null,
  binaryProgress: null,
  installingBinaries: false,
  downloadModalOpen: false,
  pendingLibraryDir: null,
  changingLibraryDir: false,
  toasts: [],

  setActiveTab: (tab) => set({ activeTab: tab }),
  setDownloadModalOpen: (open) => {
    set({ downloadModalOpen: open });
    if (open) {
      void get().checkBinaries();
    }
  },
  setItemsFromEvent: (items) => set({ items }),
  setVoiceStateFromEvent: (voiceState) => set({ voiceState }),

  pushToast: (kind, text) => {
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    set((state) => ({
      toasts: [...state.toasts.slice(-3), { id, kind, text }],
    }));
    window.setTimeout(() => {
      get().dismissToast(id);
    }, 4200);
  },

  dismissToast: (id) =>
    set((state) => ({
      toasts: state.toasts.filter((t) => t.id !== id),
    })),

  initialize: async () => {
    try {
      const [config, items, devices, activeDevice, voiceState, binaryStatus] =
        await Promise.all([
          tauriApi.getConfig(),
          tauriApi.getLibrary(),
          tauriApi.listOutputDevices(),
          tauriApi.getActiveOutputDevice(),
          tauriApi.getVoiceState(),
          tauriApi.checkBinaries(),
        ]);

      set({
        initialized: true,
        config,
        items,
        devices,
        activeDeviceName:
          activeDevice ?? config.outputDevice ?? devices[0]?.name ?? null,
        voiceState,
        binaryStatus,
      });
    } catch (err) {
      set({ initialized: true });
      get().pushToast("error", `Erro ao inicializar OpenSound: ${String(err)}`);
    }
  },

  refreshLibrary: async () => {
    try {
      const items = await tauriApi.refreshLibrary();
      set({ items });
    } catch (err) {
      get().pushToast("error", `Falha ao sincronizar biblioteca: ${String(err)}`);
    }
  },

  refreshDevices: async () => {
    try {
      const [devices, activeDevice] = await Promise.all([
        tauriApi.listOutputDevices(),
        tauriApi.getActiveOutputDevice(),
      ]);
      set({
        devices,
        activeDeviceName: activeDevice ?? devices[0]?.name ?? null,
      });
    } catch (err) {
      get().pushToast("error", `Erro ao listar dispositivos: ${String(err)}`);
    }
  },

  setOutputDevice: async (deviceName) => {
    try {
      const resolved = await tauriApi.setOutputDevice(deviceName);
      set((state) => ({
        activeDeviceName: resolved,
        config: state.config
          ? { ...state.config, outputDevice: resolved }
          : state.config,
      }));
      get().pushToast("success", `Saída alterada para ${resolved}`);
    } catch (err) {
      get().pushToast("error", `Erro ao trocar dispositivo: ${String(err)}`);
    }
  },

  setMasterVolume: async (volume) => {
    const clamped = Math.max(0, Math.min(1.5, volume));
    set((state) => ({
      config: state.config
        ? { ...state.config, masterVolume: clamped }
        : state.config,
    }));
    try {
      await tauriApi.setMasterVolume(clamped);
    } catch (err) {
      get().pushToast("error", `Erro ao ajustar volume master: ${String(err)}`);
    }
  },

  playEffect: async (id) => {
    try {
      await tauriApi.playEffect(id);
    } catch (err) {
      get().pushToast("error", `Erro ao reproduzir efeito: ${String(err)}`);
    }
  },

  toggleSongPreview: async (id) => {
    const { preview } = get().voiceState;
    try {
      if (preview.itemId === id) {
        if (preview.isPlaying) {
          await tauriApi.pausePreview();
        } else {
          await tauriApi.resumePreview();
        }
      } else {
        await tauriApi.playPreview(id);
      }
    } catch (err) {
      get().pushToast("error", `Erro ao reproduzir preview: ${String(err)}`);
    }
  },

  seekPreview: async (positionMs) => {
    try {
      await tauriApi.seekPreview(Math.max(0, Math.floor(positionMs)));
    } catch (err) {
      get().pushToast("error", `Erro ao avançar preview: ${String(err)}`);
    }
  },

  stopAll: async () => {
    try {
      await tauriApi.stopAll();
    } catch (err) {
      get().pushToast("error", `Erro ao parar sons: ${String(err)}`);
    }
  },

  setItemLiveGain: (id, gainDb) => {
    const clamped = Math.max(-24, Math.min(12, gainDb));
    set((state) => ({
      items: state.items.map((item) =>
        item.id === id ? { ...item, gainDb: clamped } : item
      ),
    }));
    void tauriApi.setItemLiveGain(id, clamped);
  },

  updateSound: async (payload) => {
    try {
      const updated = await tauriApi.updateSoundItem(payload);
      set((state) => ({
        items: state.items.map((i) => (i.id === updated.id ? updated : i)),
      }));
      return updated;
    } catch (err) {
      get().pushToast("error", `Erro ao atualizar item: ${String(err)}`);
      return null;
    }
  },

  setSoundHotkey: async (id, hotkey) => {
    try {
      const updated = await tauriApi.setSoundHotkey(id, hotkey);
      set((state) => ({
        items: state.items.map((i) => (i.id === updated.id ? updated : i)),
      }));
      get().pushToast(
        "success",
        hotkey ? `Atalho global registrado: ${hotkey}` : "Atalho global removido."
      );
      return updated;
    } catch (err) {
      get().pushToast("error", String(err));
      return null;
    }
  },

  deleteSound: async (id) => {
    try {
      const items = await tauriApi.deleteSoundItem(id);
      set({ items });
      get().pushToast("info", "Arquivo removido da biblioteca.");
    } catch (err) {
      get().pushToast("error", `Erro ao excluir arquivo: ${String(err)}`);
    }
  },

  pickLibraryDirectory: async () => {
    try {
      const current = get().config?.libraryDir;
      const chosen = await tauriApi.pickFolderDialog(current);
      if (!chosen || chosen === current) return;
      set({ pendingLibraryDir: chosen });
    } catch (err) {
      get().pushToast("error", `Erro ao abrir seletor de pasta: ${String(err)}`);
    }
  },

  cancelPendingLibraryDir: () => set({ pendingLibraryDir: null }),

  confirmLibraryDirChange: async (moveExisting) => {
    const target = get().pendingLibraryDir;
    if (!target) return;
    set({ changingLibraryDir: true });
    try {
      const result = await tauriApi.changeLibraryDir(target, moveExisting);
      set({
        config: result.config,
        items: result.items,
        pendingLibraryDir: null,
        changingLibraryDir: false,
      });
      get().pushToast(
        "success",
        moveExisting
          ? `Biblioteca atualizada (${result.movedFiles} arquivo(s) movido(s)).`
          : "Pasta de biblioteca atualizada para novos downloads."
      );
    } catch (err) {
      set({ changingLibraryDir: false });
      get().pushToast("error", `Falha ao alterar pasta: ${String(err)}`);
    }
  },

  openLibraryInExplorer: async () => {
    try {
      await tauriApi.openLibraryInExplorer();
    } catch (err) {
      get().pushToast("error", `Falha ao abrir pasta: ${String(err)}`);
    }
  },

  checkBinaries: async () => {
    try {
      const binaryStatus = await tauriApi.checkBinaries();
      set({ binaryStatus });
      return binaryStatus;
    } catch (err) {
      get().pushToast("error", `Erro ao verificar binários: ${String(err)}`);
      return null;
    }
  },

  installBinaries: async () => {
    if (get().installingBinaries) return;
    set({
      installingBinaries: true,
      binaryProgress: {
        tool: "system",
        stage: "starting",
        percent: 0,
        message: "Preparando instalação de binários...",
      },
    });
    try {
      const status = await tauriApi.installBinaries((progress) => {
        set({ binaryProgress: progress });
      });
      set({
        binaryStatus: status,
        installingBinaries: false,
        binaryProgress: null,
      });
      get().pushToast(
        "success",
        "yt-dlp.exe e ffmpeg.exe instalados em %APPDATA%\\OpenSound\\bin."
      );
    } catch (err) {
      set({ installingBinaries: false, binaryProgress: null });
      get().pushToast("error", `Falha ao instalar binários: ${String(err)}`);
    }
  },
}));
