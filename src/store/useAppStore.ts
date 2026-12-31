import { create } from "zustand";
import { tauriApi } from "../lib/tauri";
import type {
  ApoInjectionMode,
  ApoStatusSnapshot,
  AppConfig,
  AppTab,
  AudioAppSession,
  AudioDeviceInfo,
  BinaryProgressEvent,
  BinaryStatus,
  DeckId,
  DjConfig,
  DjDeckLoadedPayload,
  MidiDeviceInfo,
  MidiMapping,
  MixerBusId,
  MixerConfig,
  MixerDevicesSnapshot,
  SoundItem,
  ToastMessage,
  UpdateMasterParamsPayload,
  UpdateSoundPayload,
  UpdateStripParamsPayload,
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

  // Phase 2: Mixer state
  mixer: MixerConfig | null;
  mixerDevices: MixerDevicesSnapshot | null;
  audioSessions: AudioAppSession[];
  refreshingMixer: boolean;

  // Phase 3 Block B: Native Windows APO state
  apoStatus: ApoStatusSnapshot | null;
  apoBusy: boolean;

  // Phase 3 Block A: Battle DJ Decks, Config & MIDI state
  djConfig: DjConfig | null;
  djDecks: Record<DeckId, DjDeckLoadedPayload | null>;
  djLoadingDeck: Record<DeckId, boolean>;
  midiDevices: MidiDeviceInfo[];
  sfxLastNonMuteDb: number;

  setActiveTab: (tab: AppTab) => void;
  setDownloadModalOpen: (open: boolean) => void;
  setItemsFromEvent: (items: SoundItem[]) => void;
  setVoiceStateFromEvent: (voiceState: VoiceStateEvent) => void;
  setMixerFromEvent: (mixer: MixerConfig) => void;
  pushToast: (kind: ToastMessage["kind"], text: string) => void;
  dismissToast: (id: string) => void;

  initialize: () => Promise<void>;
  refreshLibrary: () => Promise<void>;
  refreshDevices: () => Promise<void>;
  setOutputDevice: (deviceName: string) => Promise<void>;
  setMasterVolume: (volume: number) => Promise<void>;
  setSfxMasterGain: (gainDb: number, persist: boolean) => void;
  toggleSfxMute: () => void;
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

  // Phase 2: Mixer actions
  refreshMixerHardware: (notifyIfVirtualFound?: boolean) => Promise<void>;
  refreshAudioSessions: () => Promise<void>;
  setStripHardwareDevice: (
    stripId: string,
    deviceId: string | null,
    deviceName: string | null
  ) => Promise<void>;
  setStripAppProcess: (
    stripId: string,
    pid: number | null,
    appName: string | null
  ) => Promise<void>;
  updateStripParams: (
    payload: UpdateStripParamsPayload,
    persist: boolean
  ) => void;
  addAppStrip: () => Promise<void>;
  removeAppStrip: (stripId: string) => Promise<void>;
  setMasterBusDevice: (
    busId: MixerBusId,
    deviceId: string | null
  ) => Promise<void>;
  updateMasterParams: (
    payload: UpdateMasterParamsPayload,
    persist: boolean
  ) => void;
  clearAllSolo: () => void;
  openVbCablePage: () => Promise<void>;

  // Phase 3 Block B: APO actions
  refreshApoStatus: () => Promise<void>;
  installApoMicrophone: (
    endpointId: string,
    friendlyName: string,
    mode: ApoInjectionMode
  ) => Promise<void>;
  uninstallApoMicrophone: (endpointId: string) => Promise<void>;
  setApoMode: (mode: ApoInjectionMode, enabled: boolean) => Promise<void>;
  openApoDebugLog: () => Promise<void>;

  // Phase 3 Block A: DJ & MIDI actions
  loadTrackToDeck: (
    deck: DeckId,
    itemId: string,
    switchToDjTab?: boolean
  ) => Promise<void>;
  unloadDeck: (deck: DeckId) => Promise<void>;
  updateDjConfig: (next: DjConfig) => Promise<void>;
  setDjCueOutput: (deviceId: string | null) => Promise<void>;
  refreshMidiDevices: () => Promise<void>;
  connectMidiDevice: (deviceName: string | null) => Promise<void>;
  saveMidiMappings: (mappings: MidiMapping[]) => Promise<void>;
  syncDeckHotCuesFromLibrary: (items: SoundItem[]) => void;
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
  mixer: null,
  mixerDevices: null,
  audioSessions: [],
  refreshingMixer: false,
  apoStatus: null,
  apoBusy: false,
  djConfig: null,
  djDecks: { A: null, B: null },
  djLoadingDeck: { A: false, B: false },
  midiDevices: [],
  sfxLastNonMuteDb: 0,

  setActiveTab: (tab) => set({ activeTab: tab }),
  setDownloadModalOpen: (open) => {
    set({ downloadModalOpen: open });
    if (open) {
      void get().checkBinaries();
    }
  },
  setItemsFromEvent: (items) => {
    set({ items });
    get().syncDeckHotCuesFromLibrary(items);
  },
  setVoiceStateFromEvent: (voiceState) => set({ voiceState }),
  setMixerFromEvent: (mixer) =>
    set((state) => {
      const a1 = mixer.masters.find((m) => m.id === "A1");
      const a1Name = a1?.deviceName ?? state.activeDeviceName;
      return {
        mixer,
        activeDeviceName: a1Name,
        config: state.config
          ? {
              ...state.config,
              mixer,
              outputDevice: a1Name,
            }
          : state.config,
      };
    }),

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
      const [
        config,
        items,
        devices,
        activeDevice,
        voiceState,
        binaryStatus,
        mixerDevices,
        audioSessions,
        apoStatus,
        midiDevices,
      ] = await Promise.all([
        tauriApi.getConfig(),
        tauriApi.getLibrary(),
        tauriApi.listOutputDevices(),
        tauriApi.getActiveOutputDevice(),
        tauriApi.getVoiceState(),
        tauriApi.checkBinaries(),
        tauriApi.listMixerDevices().catch(() => null),
        tauriApi.listAudioSessions().catch(() => [] as AudioAppSession[]),
        tauriApi.getApoStatus().catch(() => null),
        tauriApi.listMidiDevices().catch(() => [] as MidiDeviceInfo[]),
      ]);

      set({
        initialized: true,
        config,
        mixer: config.mixer,
        djConfig: config.dj,
        sfxLastNonMuteDb:
          config.sfxMasterGainDb > -59.5 ? config.sfxMasterGainDb : 0,
        apoStatus,
        midiDevices,
        mixerDevices,
        audioSessions,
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
      const mixer = await tauriApi.getMixerState().catch(() => get().mixer);
      set((state) => ({
        activeDeviceName: resolved,
        mixer,
        config: state.config
          ? {
              ...state.config,
              outputDevice: resolved,
              mixer: mixer ?? state.config.mixer,
            }
          : state.config,
      }));
      get().pushToast("success", `Saída principal (A1) alterada para ${resolved}`);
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

  setSfxMasterGain: (gainDb, persist) => {
    const clamped = Math.max(-60, Math.min(6, Number(gainDb.toFixed(1))));
    set((state) => ({
      sfxLastNonMuteDb: clamped > -59.5 ? clamped : state.sfxLastNonMuteDb,
      config: state.config
        ? { ...state.config, sfxMasterGainDb: clamped }
        : state.config,
    }));
    void tauriApi.setSfxMasterGain(clamped, persist).catch((err) => {
      if (persist) {
        get().pushToast(
          "error",
          `Erro ao salvar volume do Voicepad (SFX): ${String(err)}`
        );
      }
    });
  },

  toggleSfxMute: () => {
    const current = get().config?.sfxMasterGainDb ?? 0;
    const isMuted = current <= -59.5;
    if (isMuted) {
      const restore = get().sfxLastNonMuteDb;
      get().setSfxMasterGain(restore > -59.5 ? restore : 0, true);
    } else {
      set({ sfxLastNonMuteDb: current });
      get().setSfxMasterGain(-60, true);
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

  refreshMixerHardware: async (notifyIfVirtualFound = false) => {
    set({ refreshingMixer: true });
    try {
      const [mixerDevices, devices, activeDevice] = await Promise.all([
        tauriApi.listMixerDevices(),
        tauriApi.listOutputDevices(),
        tauriApi.getActiveOutputDevice(),
      ]);
      set({
        mixerDevices,
        devices,
        activeDeviceName: activeDevice ?? devices[0]?.name ?? null,
        refreshingMixer: false,
      });
      if (notifyIfVirtualFound) {
        if (mixerDevices.virtualCable.detected) {
          get().pushToast(
            "success",
            `Cabo virtual detectado: ${mixerDevices.virtualCable.detectedDevices[0]}`
          );
        } else {
          get().pushToast(
            "info",
            "Nenhum cabo virtual encontrado. Instale o VB-CABLE e clique em Verificar novamente."
          );
        }
      }
    } catch (err) {
      set({ refreshingMixer: false });
      get().pushToast(
        "error",
        `Erro ao atualizar dispositivos do Mixador: ${String(err)}`
      );
    }
  },

  refreshAudioSessions: async () => {
    try {
      const audioSessions = await tauriApi.listAudioSessions();
      set({ audioSessions });
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao listar sessões de áudio do Windows: ${String(err)}`
      );
    }
  },

  setStripHardwareDevice: async (stripId, deviceId, deviceName) => {
    try {
      const mixer = await tauriApi.setStripHardwareDevice(
        stripId,
        deviceId,
        deviceName
      );
      set((state) => ({
        mixer,
        config: state.config ? { ...state.config, mixer } : state.config,
      }));
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao conectar entrada WASAPI: ${String(err)}`
      );
    }
  },

  setStripAppProcess: async (stripId, pid, appName) => {
    try {
      const mixer = await tauriApi.setStripAppProcess(stripId, pid, appName);
      set((state) => ({
        mixer,
        config: state.config ? { ...state.config, mixer } : state.config,
      }));
      if (pid && appName) {
        get().pushToast(
          "success",
          `Captura isolada ativada: ${appName} (PID ${pid})`
        );
      }
    } catch (err) {
      get().pushToast(
        "error",
        `Falha no Process Loopback do aplicativo: ${String(err)}`
      );
    }
  },

  updateStripParams: (payload, persist) => {
    // Immediate optimistic local update for zero-latency fader/knob feel
    set((state) => {
      if (!state.mixer) return state;
      const nextStrips = state.mixer.strips.map((strip) => {
        if (strip.id !== payload.id) return strip;
        return {
          ...strip,
          label: payload.label ?? strip.label,
          gainDb: payload.gainDb ?? strip.gainDb,
          muted: payload.muted ?? strip.muted,
          solo: payload.solo ?? strip.solo,
          mono: payload.mono ?? strip.mono,
          gate: payload.gate ?? strip.gate,
          compressor: payload.compressor ?? strip.compressor,
          eq: payload.eq ?? strip.eq,
          routing: payload.routing ?? strip.routing,
        };
      });
      const nextMixer = { ...state.mixer, strips: nextStrips };
      return {
        mixer: nextMixer,
        config: state.config
          ? { ...state.config, mixer: nextMixer }
          : state.config,
      };
    });

    void tauriApi.updateStripParams(payload, persist).catch((err) => {
      if (persist) {
        get().pushToast("error", `Erro ao salvar canal: ${String(err)}`);
      }
    });
  },

  addAppStrip: async () => {
    try {
      const mixer = await tauriApi.addAppStrip();
      set((state) => ({
        mixer,
        config: state.config ? { ...state.config, mixer } : state.config,
      }));
    } catch (err) {
      get().pushToast("error", String(err));
    }
  },

  removeAppStrip: async (stripId) => {
    try {
      const mixer = await tauriApi.removeAppStrip(stripId);
      set((state) => ({
        mixer,
        config: state.config ? { ...state.config, mixer } : state.config,
      }));
    } catch (err) {
      get().pushToast("error", String(err));
    }
  },

  setMasterBusDevice: async (busId, deviceId) => {
    try {
      const mixer = await tauriApi.setMasterBusDevice(busId, deviceId);
      const a1Name =
        mixer.masters.find((m) => m.id === "A1")?.deviceName ?? null;
      set((state) => ({
        mixer,
        activeDeviceName: busId === "A1" ? a1Name : state.activeDeviceName,
        config: state.config
          ? {
              ...state.config,
              mixer,
              outputDevice: busId === "A1" ? a1Name : state.config.outputDevice,
            }
          : state.config,
      }));
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao configurar saída ${busId}: ${String(err)}`
      );
    }
  },

  updateMasterParams: (payload, persist) => {
    set((state) => {
      if (!state.mixer) return state;
      const nextMasters = state.mixer.masters.map((master) => {
        if (master.id !== payload.id) return master;
        return {
          ...master,
          gainDb: payload.gainDb ?? master.gainDb,
          muted: payload.muted ?? master.muted,
          mono: payload.mono ?? master.mono,
          eq: payload.eq ?? master.eq,
        };
      });
      const nextMixer = { ...state.mixer, masters: nextMasters };
      return {
        mixer: nextMixer,
        config: state.config
          ? { ...state.config, mixer: nextMixer }
          : state.config,
      };
    });

    void tauriApi.updateMasterParams(payload, persist).catch((err) => {
      if (persist) {
        get().pushToast(
          "error",
          `Erro ao salvar barramento ${payload.id}: ${String(err)}`
        );
      }
    });
  },

  clearAllSolo: () => {
    const mixer = get().mixer;
    if (!mixer) return;
    for (const strip of mixer.strips) {
      if (strip.solo) {
        get().updateStripParams({ id: strip.id, solo: false }, true);
      }
    }
  },

  openVbCablePage: async () => {
    try {
      await tauriApi.openVbCablePage();
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao abrir página do VB-CABLE: ${String(err)}`
      );
    }
  },

  // ---------------------------------------------------------------------------
  // Phase 3 Block B: Native Windows APO Direct Mic Injection Actions
  // ---------------------------------------------------------------------------

  refreshApoStatus: async () => {
    try {
      const apoStatus = await tauriApi.getApoStatus();
      set((state) => ({
        apoStatus,
        config: state.config
          ? { ...state.config, apo: apoStatus.config }
          : state.config,
      }));
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao consultar status do APO no microfone: ${String(err)}`
      );
    }
  },

  installApoMicrophone: async (endpointId, friendlyName, mode) => {
    set({ apoBusy: true });
    try {
      const apoStatus = await tauriApi.installApoMicrophone(
        endpointId,
        friendlyName,
        mode
      );
      const mixer = await tauriApi.getMixerState();
      set((state) => ({
        apoStatus,
        apoBusy: false,
        mixer,
        config: state.config
          ? { ...state.config, apo: apoStatus.config, mixer }
          : state.config,
      }));
      get().pushToast(
        "success",
        `Injeção Direta APO validada e ativa em "${friendlyName}"!`
      );
    } catch (err) {
      set({ apoBusy: false });
      get().pushToast("error", `Falha ao ativar APO: ${String(err)}`);
      void get().refreshApoStatus();
    }
  },

  uninstallApoMicrophone: async (endpointId) => {
    set({ apoBusy: true });
    try {
      const apoStatus = await tauriApi.uninstallApoMicrophone(endpointId);
      const mixer = await tauriApi.getMixerState();
      set((state) => ({
        apoStatus,
        apoBusy: false,
        mixer,
        config: state.config
          ? { ...state.config, apo: apoStatus.config, mixer }
          : state.config,
      }));
      get().pushToast(
        "success",
        "Microfone restaurado para o estado original do Windows."
      );
    } catch (err) {
      set({ apoBusy: false });
      get().pushToast(
        "error",
        `Falha ao desativar/restaurar APO: ${String(err)}`
      );
    }
  },

  setApoMode: async (mode, enabled) => {
    try {
      const apoStatus = await tauriApi.setApoMode(mode, enabled);
      set((state) => ({
        apoStatus,
        config: state.config
          ? { ...state.config, apo: apoStatus.config }
          : state.config,
      }));
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao alterar modo de injeção APO: ${String(err)}`
      );
    }
  },

  openApoDebugLog: async () => {
    try {
      await tauriApi.openApoDebugLog();
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao abrir log de diagnóstico APO: ${String(err)}`
      );
    }
  },

  // ---------------------------------------------------------------------------
  // Phase 3 Block A: Battle DJ Dual-Deck & MIDI Actions
  // ---------------------------------------------------------------------------

  loadTrackToDeck: async (deck, itemId, switchToDjTab = false) => {
    set((state) => ({
      djLoadingDeck: { ...state.djLoadingDeck, [deck]: true },
    }));
    try {
      const payload = await tauriApi.djLoadTrack(deck, itemId);
      set((state) => ({
        djDecks: { ...state.djDecks, [deck]: payload },
        djLoadingDeck: { ...state.djLoadingDeck, [deck]: false },
        activeTab: switchToDjTab ? "dj" : state.activeTab,
      }));
      get().pushToast(
        "success",
        `Deck ${deck}: "${payload.name}" (${payload.bpm.toFixed(1)} BPM)`
      );
    } catch (err) {
      set((state) => ({
        djLoadingDeck: { ...state.djLoadingDeck, [deck]: false },
      }));
      get().pushToast(
        "error",
        `Erro ao carregar beat no Deck ${deck}: ${String(err)}`
      );
    }
  },

  unloadDeck: async (deck) => {
    try {
      await tauriApi.djUnloadTrack(deck);
      set((state) => ({
        djDecks: { ...state.djDecks, [deck]: null },
      }));
    } catch (err) {
      get().pushToast("error", `Erro ao ejetar Deck ${deck}: ${String(err)}`);
    }
  },

  updateDjConfig: async (next) => {
    set((state) => ({
      djConfig: next,
      config: state.config ? { ...state.config, dj: next } : state.config,
    }));
    try {
      const saved = await tauriApi.updateDjConfig(next);
      set((state) => ({
        djConfig: saved,
        config: state.config ? { ...state.config, dj: saved } : state.config,
      }));
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao salvar configurações do Painel DJ: ${String(err)}`
      );
    }
  },

  setDjCueOutput: async (deviceId) => {
    try {
      const djConfig = await tauriApi.djSetCueOutput(deviceId);
      set((state) => ({
        djConfig,
        config: state.config ? { ...state.config, dj: djConfig } : state.config,
      }));
      get().pushToast(
        "success",
        djConfig.cueDeviceName
          ? `Pré-escuta CUE isolada em: ${djConfig.cueDeviceName}`
          : "Pré-escuta CUE roteada exclusivamente para A1 (isolada de B1/B2)."
      );
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao configurar saída de fone CUE: ${String(err)}`
      );
    }
  },

  refreshMidiDevices: async () => {
    try {
      const midiDevices = await tauriApi.listMidiDevices();
      set({ midiDevices });
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao listar controladoras MIDI: ${String(err)}`
      );
    }
  },

  connectMidiDevice: async (deviceName) => {
    try {
      const connected = await tauriApi.connectMidiDevice(deviceName);
      set((state) => {
        const nextDj = state.djConfig
          ? { ...state.djConfig, midiDeviceName: connected }
          : state.djConfig;
        return {
          djConfig: nextDj,
          config:
            state.config && nextDj
              ? { ...state.config, dj: nextDj }
              : state.config,
        };
      });
      get().pushToast(
        "success",
        connected
          ? `Controladora MIDI conectada: ${connected}`
          : "Controladora MIDI desconectada."
      );
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao conectar controladora MIDI: ${String(err)}`
      );
    }
  },

  saveMidiMappings: async (mappings) => {
    try {
      const saved = await tauriApi.saveMidiMappings(mappings);
      set((state) => {
        const nextDj = state.djConfig
          ? { ...state.djConfig, midiMappings: saved }
          : state.djConfig;
        return {
          djConfig: nextDj,
          config:
            state.config && nextDj
              ? { ...state.config, dj: nextDj }
              : state.config,
        };
      });
    } catch (err) {
      get().pushToast(
        "error",
        `Erro ao salvar mapeamento MIDI: ${String(err)}`
      );
    }
  },

  syncDeckHotCuesFromLibrary: (items) => {
    set((state) => {
      const nextA = state.djDecks.A
        ? (() => {
            const match = items.find((i) => i.id === state.djDecks.A?.itemId);
            return match
              ? {
                  ...state.djDecks.A,
                  hotCues: match.hotCues,
                  bpm: match.bpm ?? state.djDecks.A.bpm,
                }
              : state.djDecks.A;
          })()
        : null;
      const nextB = state.djDecks.B
        ? (() => {
            const match = items.find((i) => i.id === state.djDecks.B?.itemId);
            return match
              ? {
                  ...state.djDecks.B,
                  hotCues: match.hotCues,
                  bpm: match.bpm ?? state.djDecks.B.bpm,
                }
              : state.djDecks.B;
          })()
        : null;
      return { djDecks: { A: nextA, B: nextB } };
    });
  },
}));
