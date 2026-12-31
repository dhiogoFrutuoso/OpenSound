import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  Disc3,
  Keyboard,
  RefreshCw,
  SlidersHorizontal,
  Trash2,
  Usb,
  X,
} from "lucide-react";
import {
  clearDjTelemetry,
  getDeckTelemetry,
  ingestDjTelemetryFrame,
} from "../../lib/djTelemetry";
import { tauriApi } from "../../lib/tauri";
import { useAppStore } from "../../store/useAppStore";
import type {
  CrossfaderCurve,
  DeckId,
  DjConfig,
  MidiLearnEvent,
  VinylBrakeSpeed,
} from "../../types";
import { DjBottomDock } from "../dj/DjBottomDock";
import {
  type DeckMixerChannelState,
  DjCenterMixer,
  type DjFxState,
} from "../dj/DjCenterMixer";
import { type DeckUiState, DjDeckPanel } from "../dj/DjDeckPanel";

const DEFAULT_DECK_UI = (): DeckUiState => ({
  playing: false,
  pitchPercent: 0,
  slipEnabled: false,
  keyLock: false,
  cueEnabled: false,
  phoneEnabled: true,
  callEnabled: true,
  loopBeats: null,
  activeRoll: null,
  beatCut: false,
  reverse: false,
  brake: false,
  echoOut: false,
});

const SCRATCH_SENSITIVITY_STEPS = [0.5, 1.0, 1.5, 2.0] as const;

const DEFAULT_CHANNEL = (): DeckMixerChannelState => ({
  gainDb: 0,
  eqLowDb: 0,
  eqMidDb: 0,
  eqHighDb: 0,
  killLow: false,
  killMid: false,
  killHigh: false,
  filter: 0,
});

const MIDI_LEARN_ACTIONS: Array<{ id: string; label: string }> = [
  { id: "crossfader", label: "Crossfader (A <-> B)" },
  { id: "deckA.play", label: "Deck A · Play/Pause" },
  { id: "deckB.play", label: "Deck B · Play/Pause" },
  { id: "deckA.sync", label: "Deck A · Sync" },
  { id: "deckB.sync", label: "Deck B · Sync" },
  { id: "deckA.gain", label: "Deck A · Volume Fader" },
  { id: "deckB.gain", label: "Deck B · Volume Fader" },
  { id: "deckA.pitch", label: "Deck A · Pitch" },
  { id: "deckB.pitch", label: "Deck B · Pitch" },
  { id: "deckA.eqLow", label: "Deck A · EQ Grave" },
  { id: "deckA.eqMid", label: "Deck A · EQ Médio" },
  { id: "deckA.eqHigh", label: "Deck A · EQ Agudo" },
  { id: "deckA.filter", label: "Deck A · Filter Bipolar" },
  { id: "deckB.eqLow", label: "Deck B · EQ Grave" },
  { id: "deckB.eqMid", label: "Deck B · EQ Médio" },
  { id: "deckB.eqHigh", label: "Deck B · EQ Agudo" },
  { id: "deckB.filter", label: "Deck B · Filter Bipolar" },
  { id: "deckA.beatCut", label: "Deck A · Beat Cut" },
  { id: "deckB.beatCut", label: "Deck B · Beat Cut" },
  { id: "deckA.backspin", label: "Deck A · Backspin" },
  { id: "deckB.backspin", label: "Deck B · Backspin" },
  { id: "deckA.brake", label: "Deck A · Vinyl Brake" },
  { id: "deckB.brake", label: "Deck B · Vinyl Brake" },
  { id: "deckA.reverse", label: "Deck A · Reverse" },
  { id: "deckB.reverse", label: "Deck B · Reverse" },
  { id: "deckA.phone", label: "Deck A · Fone (A1)" },
  { id: "deckB.phone", label: "Deck B · Fone (A1)" },
  { id: "deckA.call", label: "Deck A · Call / No Ar (B1/B2)" },
  { id: "deckB.call", label: "Deck B · Call / No Ar (B1/B2)" },
  { id: "deckA.cue.0", label: "Deck A · Hot Cue 1" },
  { id: "deckA.cue.1", label: "Deck A · Hot Cue 2" },
  { id: "deckB.cue.0", label: "Deck B · Hot Cue 1" },
  { id: "deckB.cue.1", label: "Deck B · Hot Cue 2" },
  { id: "fx.dryWet", label: "FX Rack · Dry/Wet" },
  { id: "fx.toggle", label: "FX Rack · Ligar/Desligar" },
  { id: "cue.mix", label: "Fone · Cue/Master Mix" },
  { id: "cue.volume", label: "Fone · Volume" },
];

function shortKeyLabel(code: string): string {
  if (code.startsWith("Digit")) return code.slice(5);
  if (code.startsWith("Key")) return code.slice(3);
  if (code === "ArrowLeft") return "←";
  if (code === "ArrowRight") return "→";
  if (code === "ArrowDown") return "↓";
  return code;
}

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return (
    tag === "INPUT" ||
    tag === "TEXTAREA" ||
    tag === "SELECT" ||
    target.isContentEditable
  );
}

export const DjPanelTab: React.FC = () => {
  const items = useAppStore((s) => s.items);
  const activeEffectIds = useAppStore((s) => s.voiceState.activeIds);
  const djConfig = useAppStore((s) => s.djConfig);
  const djDecks = useAppStore((s) => s.djDecks);
  const djLoadingDeck = useAppStore((s) => s.djLoadingDeck);
  const mixerDevices = useAppStore((s) => s.mixerDevices);
  const midiDevices = useAppStore((s) => s.midiDevices);
  const downloadModalOpen = useAppStore((s) => s.downloadModalOpen);
  const pendingLibraryDir = useAppStore((s) => s.pendingLibraryDir);

  const loadTrackToDeck = useAppStore((s) => s.loadTrackToDeck);
  const unloadDeck = useAppStore((s) => s.unloadDeck);
  const updateDjConfig = useAppStore((s) => s.updateDjConfig);
  const setDjCueOutput = useAppStore((s) => s.setDjCueOutput);
  const playEffect = useAppStore((s) => s.playEffect);
  const refreshMidiDevices = useAppStore((s) => s.refreshMidiDevices);
  const connectMidiDevice = useAppStore((s) => s.connectMidiDevice);
  const saveMidiMappings = useAppStore((s) => s.saveMidiMappings);
  const pushToast = useAppStore((s) => s.pushToast);

  const [deckUi, setDeckUi] = useState<Record<DeckId, DeckUiState>>({
    A: DEFAULT_DECK_UI(),
    B: DEFAULT_DECK_UI(),
  });
  const [channels, setChannels] = useState<
    Record<DeckId, DeckMixerChannelState>
  >({
    A: DEFAULT_CHANNEL(),
    B: DEFAULT_CHANNEL(),
  });
  const [crossfader, setCrossfader] = useState(0);
  const [fx, setFx] = useState<DjFxState>({
    fxType: "echo",
    target: "master",
    enabled: false,
    dryWet: 0.35,
    beatDivision: 0.5,
  });
  const [cueMix, setCueMix] = useState(djConfig?.cueMix ?? 0);
  const [cueVolume, setCueVolume] = useState(djConfig?.cueVolume ?? 0.85);
  const [midiModalOpen, setMidiModalOpen] = useState(false);
  const [learningAction, setLearningAction] = useState<string | null>(null);

  const effects = useMemo(
    () => items.filter((i) => i.category === "efeitos"),
    [items]
  );
  const songs = useMemo(
    () => items.filter((i) => i.category === "sons"),
    [items]
  );

  // Keep local cue mix/vol synced when config arrives
  useEffect(() => {
    if (djConfig) {
      setCueMix(djConfig.cueMix);
      setCueVolume(djConfig.cueVolume);
    }
  }, [djConfig]);

  // Subscribe to 60 FPS lock-free DJ Telemetry Channel while DJ tab is mounted
  useEffect(() => {
    void tauriApi.subscribeDjTelemetry((frame) => {
      ingestDjTelemetryFrame(frame);
    });
    return () => {
      void tauriApi.unsubscribeDjTelemetry();
      clearDjTelemetry();
    };
  }, []);

  // Sync occasional play/stop state transitions from RT telemetry (e.g. end-of-track, MIDI Play)
  useEffect(() => {
    const id = window.setInterval(() => {
      const a = getDeckTelemetry("A");
      const b = getDeckTelemetry("B");
      setDeckUi((prev) => {
        if (
          prev.A.playing === a.playing &&
          prev.B.playing === b.playing &&
          prev.A.phoneEnabled === a.phoneEnabled &&
          prev.B.phoneEnabled === b.phoneEnabled &&
          prev.A.callEnabled === a.callEnabled &&
          prev.B.callEnabled === b.callEnabled &&
          Math.abs(prev.A.pitchPercent - a.pitchPercent) < 0.05 &&
          Math.abs(prev.B.pitchPercent - b.pitchPercent) < 0.05
        ) {
          return prev;
        }
        return {
          A: {
            ...prev.A,
            playing: a.playing,
            phoneEnabled: a.phoneEnabled,
            callEnabled: a.callEnabled,
            cueEnabled: a.phoneEnabled && !a.callEnabled,
            pitchPercent: Number(a.pitchPercent.toFixed(1)),
          },
          B: {
            ...prev.B,
            playing: b.playing,
            phoneEnabled: b.phoneEnabled,
            callEnabled: b.callEnabled,
            cueEnabled: b.phoneEnabled && !b.callEnabled,
            pitchPercent: Number(b.pitchPercent.toFixed(1)),
          },
        };
      });
    }, 180);
    return () => window.clearInterval(id);
  }, []);

  // Listen to MIDI hot-cue trigger events & MIDI Learn capture events
  useEffect(() => {
    const unlistenCue = listen<[DeckId, number]>(
      "dj:midi-cue-trigger",
      (ev) => {
        const [deck, idx] = ev.payload;
        const loaded = useAppStore.getState().djDecks[deck];
        if (!loaded) return;
        const cue = loaded.hotCues.find((c) => c.index === idx);
        if (cue) {
          void tauriApi.djJumpHotCue(deck, cue.positionMs);
        }
      }
    );

    const unlistenLearn = listen<MidiLearnEvent>("dj:midi-learn", (ev) => {
      if (!learningAction) return;
      const cfg = useAppStore.getState().djConfig;
      if (!cfg) return;
      const payload = ev.payload;
      const filtered = cfg.midiMappings.filter(
        (m) => m.action !== learningAction
      );
      const next = [
        ...filtered,
        {
          id: `${payload.statusType}-${payload.channel}-${payload.control}-${learningAction}`,
          statusType: payload.statusType,
          channel: payload.channel,
          control: payload.control,
          action: learningAction,
        },
      ];
      void saveMidiMappings(next);
      void tauriApi.setMidiLearn(false);
      setLearningAction(null);
      pushToast(
        "success",
        `MIDI mapeado: ${payload.label} -> ${learningAction}`
      );
    });

    return () => {
      void unlistenCue.then((fn) => fn());
      void unlistenLearn.then((fn) => fn());
    };
  }, [learningAction, saveMidiMappings, pushToast]);

  const updateDeckUi = useCallback(
    (deck: DeckId, patch: Partial<DeckUiState>) => {
      setDeckUi((prev) => ({ ...prev, [deck]: { ...prev[deck], ...patch } }));
    },
    []
  );

  const handleUpdateChannel = useCallback(
    (deck: DeckId, patch: Partial<DeckMixerChannelState>) => {
      setChannels((prev) => ({
        ...prev,
        [deck]: { ...prev[deck], ...patch },
      }));
      void tauriApi.djSetDeckParams({ deck, ...patch });
    },
    []
  );

  const handleChangeCrossfader = useCallback((value: number) => {
    setCrossfader(value);
    void tauriApi.djSetCrossfader(value);
  }, []);

  const handleChangeCurve = useCallback(
    (curve: CrossfaderCurve) => {
      void tauriApi.djSetCrossfader(crossfader, curve);
      if (djConfig) {
        void updateDjConfig({ ...djConfig, crossfaderCurve: curve });
      }
    },
    [crossfader, djConfig, updateDjConfig]
  );

  const handleUpdateFx = useCallback((patch: Partial<DjFxState>) => {
    setFx((prev) => {
      const next = { ...prev, ...patch };
      void tauriApi.djSetFx(
        next.fxType,
        next.target,
        next.enabled,
        next.dryWet,
        next.beatDivision
      );
      return next;
    });
  }, []);

  const handleChangeCueMix = useCallback(
    (mix: number, vol: number, persist: boolean) => {
      setCueMix(mix);
      setCueVolume(vol);
      void tauriApi.djSetCueMix(mix, vol, persist);
    },
    []
  );

  // Release all momentary controls safely (used on window.blur or disabling keyboard mode)
  const releaseAllMomentary = useCallback(() => {
    for (const d of ["A", "B"] as DeckId[]) {
      void tauriApi.djSetBeatCut(d, false);
      void tauriApi.djSetBeatRoll(d, false, 0.125);
      void tauriApi.djSetReverse(d, false);
      void tauriApi.djSetVinylBrake(d, false, 680);
    }
    setDeckUi((prev) => ({
      A: {
        ...prev.A,
        beatCut: false,
        activeRoll: null,
        reverse: false,
        brake: false,
      },
      B: {
        ...prev.B,
        beatCut: false,
        activeRoll: null,
        reverse: false,
        brake: false,
      },
    }));
  }, []);

  const brakeSpeed: VinylBrakeSpeed = djConfig?.brakeSpeed ?? "medium";
  const scratchSensitivity = djConfig?.scratchSensitivity ?? 1.0;
  const brakeDurationMs =
    brakeSpeed === "short" ? 260 : brakeSpeed === "long" ? 1450 : 680;
  const keyboardMode = djConfig?.keyboardModeEnabled ?? true;

  // Refs for fresh state inside high-speed keyboard performance listener
  const djConfigRef = useRef<DjConfig | null>(djConfig);
  djConfigRef.current = djConfig;
  const djDecksRef = useRef(djDecks);
  djDecksRef.current = djDecks;
  const effectsRef = useRef(effects);
  effectsRef.current = effects;

  // DJ Performance Keyboard Mode (ignores e.repeat, disabled in inputs/modals, releases on blur)
  useEffect(() => {
    if (!keyboardMode || downloadModalOpen || pendingLibraryDir || midiModalOpen) {
      return;
    }

    const triggerDeckCue = (deck: DeckId, idx: number) => {
      const loaded = djDecksRef.current[deck];
      if (!loaded) return;
      const cue = loaded.hotCues.find((c) => c.index === idx);
      if (cue) {
        updateDeckUi(deck, { playing: true, brake: false, echoOut: false });
        void tauriApi.djJumpHotCue(deck, cue.positionMs);
      } else {
        const pos = Math.round(getDeckTelemetry(deck).positionMs);
        void tauriApi.djSetHotCue(
          loaded.itemId,
          idx,
          pos,
          `CUE ${idx + 1}`,
          deck === "A" ? "#38BDF8" : "#F59E0B"
        );
      }
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.repeat ||
        isEditableElement(e.target) ||
        isEditableElement(document.activeElement) ||
        document.querySelector('[role="dialog"], [aria-modal="true"]') !== null
      ) {
        return;
      }
      const kb = djConfigRef.current?.keybindings;
      if (!kb) return;
      const code = e.code;

      // Deck A Hot Cues 1-4
      const cueA = kb.deckACues.indexOf(code);
      if (cueA !== -1) {
        e.preventDefault();
        triggerDeckCue("A", cueA);
        return;
      }
      // Deck B Hot Cues 1-4
      const cueB = kb.deckBCues.indexOf(code);
      if (cueB !== -1) {
        e.preventDefault();
        triggerDeckCue("B", cueB);
        return;
      }

      // Mini-Dock Voicepad F1-F6
      const dockIdx = kb.miniDockKeys.indexOf(code);
      if (dockIdx !== -1) {
        e.preventDefault();
        const pinned = djConfigRef.current?.miniDockIds ?? [];
        const effs = effectsRef.current;
        const targetId =
          pinned[dockIdx] || (pinned.length === 0 ? effs[dockIdx]?.id : "");
        if (targetId) void playEffect(targetId);
        return;
      }

      // Momentary & Battle controls
      if (code === kb.deckABeatCut) {
        e.preventDefault();
        updateDeckUi("A", { beatCut: true });
        void tauriApi.djSetBeatCut("A", true);
      } else if (code === kb.deckBBeatCut) {
        e.preventDefault();
        updateDeckUi("B", { beatCut: true });
        void tauriApi.djSetBeatCut("B", true);
      } else if (code === kb.deckARoll8) {
        e.preventDefault();
        updateDeckUi("A", { activeRoll: 0.125 });
        void tauriApi.djSetBeatRoll("A", true, 0.125);
      } else if (code === kb.deckARoll16) {
        e.preventDefault();
        updateDeckUi("A", { activeRoll: 0.0625 });
        void tauriApi.djSetBeatRoll("A", true, 0.0625);
      } else if (code === kb.deckBRoll8) {
        e.preventDefault();
        updateDeckUi("B", { activeRoll: 0.125 });
        void tauriApi.djSetBeatRoll("B", true, 0.125);
      } else if (code === kb.deckBRoll16) {
        e.preventDefault();
        updateDeckUi("B", { activeRoll: 0.0625 });
        void tauriApi.djSetBeatRoll("B", true, 0.0625);
      } else if (code === kb.deckABackspin) {
        e.preventDefault();
        void tauriApi.djTriggerBackspin("A");
      } else if (code === kb.deckBBackspin) {
        e.preventDefault();
        void tauriApi.djTriggerBackspin("B");
      } else if (code === kb.deckABrake) {
        e.preventDefault();
        updateDeckUi("A", { brake: true });
        void tauriApi.djSetVinylBrake("A", true, brakeDurationMs);
      } else if (code === kb.deckBBrake) {
        e.preventDefault();
        updateDeckUi("B", { brake: true });
        void tauriApi.djSetVinylBrake("B", true, brakeDurationMs);
      } else if (code === kb.deckAReverse) {
        e.preventDefault();
        updateDeckUi("A", { reverse: true });
        void tauriApi.djSetReverse("A", true);
      } else if (code === kb.deckBReverse) {
        e.preventDefault();
        updateDeckUi("B", { reverse: true });
        void tauriApi.djSetReverse("B", true);
      } else if (code === kb.crossfaderLeft) {
        e.preventDefault();
        handleChangeCrossfader(-1);
      } else if (code === kb.crossfaderCenter) {
        e.preventDefault();
        handleChangeCrossfader(0);
      } else if (code === kb.crossfaderRight) {
        e.preventDefault();
        handleChangeCrossfader(1);
      }
    };

    const onKeyUp = (e: KeyboardEvent) => {
      const kb = djConfigRef.current?.keybindings;
      if (!kb) return;
      const code = e.code;

      if (code === kb.deckABeatCut) {
        updateDeckUi("A", { beatCut: false });
        void tauriApi.djSetBeatCut("A", false);
      } else if (code === kb.deckBBeatCut) {
        updateDeckUi("B", { beatCut: false });
        void tauriApi.djSetBeatCut("B", false);
      } else if (code === kb.deckARoll8 || code === kb.deckARoll16) {
        updateDeckUi("A", { activeRoll: null });
        void tauriApi.djSetBeatRoll("A", false, 0.125);
      } else if (code === kb.deckBRoll8 || code === kb.deckBRoll16) {
        updateDeckUi("B", { activeRoll: null });
        void tauriApi.djSetBeatRoll("B", false, 0.125);
      } else if (code === kb.deckABrake) {
        updateDeckUi("A", { brake: false });
        void tauriApi.djSetVinylBrake("A", false, brakeDurationMs);
      } else if (code === kb.deckBBrake) {
        updateDeckUi("B", { brake: false });
        void tauriApi.djSetVinylBrake("B", false, brakeDurationMs);
      } else if (code === kb.deckAReverse) {
        updateDeckUi("A", { reverse: false });
        void tauriApi.djSetReverse("A", false);
      } else if (code === kb.deckBReverse) {
        updateDeckUi("B", { reverse: false });
        void tauriApi.djSetReverse("B", false);
      }
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", releaseAllMomentary);

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", releaseAllMomentary);
      releaseAllMomentary();
    };
  }, [
    keyboardMode,
    downloadModalOpen,
    pendingLibraryDir,
    midiModalOpen,
    brakeDurationMs,
    handleChangeCrossfader,
    playEffect,
    releaseAllMomentary,
    updateDeckUi,
  ]);

  const kb = djConfig?.keybindings;
  const deckACueLabels: [string, string, string, string] = kb
    ? [
        shortKeyLabel(kb.deckACues[0]),
        shortKeyLabel(kb.deckACues[1]),
        shortKeyLabel(kb.deckACues[2]),
        shortKeyLabel(kb.deckACues[3]),
      ]
    : ["1", "2", "3", "4"];
  const deckBCueLabels: [string, string, string, string] = kb
    ? [
        shortKeyLabel(kb.deckBCues[0]),
        shortKeyLabel(kb.deckBCues[1]),
        shortKeyLabel(kb.deckBCues[2]),
        shortKeyLabel(kb.deckBCues[3]),
      ]
    : ["5", "6", "7", "8"];
  const miniDockKeys: [string, string, string, string, string, string] = kb
    ? [
        shortKeyLabel(kb.miniDockKeys[0]),
        shortKeyLabel(kb.miniDockKeys[1]),
        shortKeyLabel(kb.miniDockKeys[2]),
        shortKeyLabel(kb.miniDockKeys[3]),
        shortKeyLabel(kb.miniDockKeys[4]),
        shortKeyLabel(kb.miniDockKeys[5]),
      ]
    : ["F1", "F2", "F3", "F4", "F5", "F6"];

  return (
    <div className="h-full min-h-0 flex flex-col bg-chassis-950 overflow-hidden">
      {/* Top DJ Battle Console Bar */}
      <div className="shrink-0 h-8 px-2.5 border-b border-chassis-700 bg-chassis-900 flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <Disc3 className="w-3.5 h-3.5 text-signal-amber shrink-0" />
          <span className="text-[10.5px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold truncate">
            PAINEL DJ · BATALHA DE RIMA &amp; PERFORMANCE AO VIVO
          </span>

          {/* Scratch Sensitivity Selector (0.5x .. 2.0x) */}
          <div className="hidden lg:flex items-center gap-1 bg-well border border-chassis-700 rounded-[2px] px-1.5 py-0.5 text-[9.5px] font-mono tabular-nums">
            <span className="text-ink-muted mr-0.5">SCRATCH:</span>
            {SCRATCH_SENSITIVITY_STEPS.map((sens) => (
              <button
                key={sens}
                type="button"
                onClick={() => {
                  if (djConfig) {
                    void updateDjConfig({
                      ...djConfig,
                      scratchSensitivity: sens,
                    });
                  }
                }}
                title={`Sensibilidade do Scratch no prato vinil (${sens.toFixed(1)}x)`}
                className={`px-1 rounded-[1px] ${
                  Math.abs(scratchSensitivity - sens) < 0.05
                    ? "bg-chassis-800 text-signal-blue font-bold"
                    : "text-ink-muted hover:text-ink-primary"
                }`}
              >
                {sens.toFixed(1)}x
              </button>
            ))}
          </div>

          {/* Vinyl Brake Speed Selector */}
          <div className="hidden xl:flex items-center gap-1 bg-well border border-chassis-700 rounded-[2px] px-1.5 py-0.5 text-[9.5px] font-mono">
            <span className="text-ink-muted mr-0.5">BRAKE:</span>
            {(["short", "medium", "long"] as VinylBrakeSpeed[]).map((spd) => (
              <button
                key={spd}
                type="button"
                onClick={() => {
                  if (djConfig) {
                    void updateDjConfig({ ...djConfig, brakeSpeed: spd });
                  }
                }}
                className={`px-1 rounded-[1px] uppercase ${
                  brakeSpeed === spd
                    ? "bg-chassis-800 text-signal-amber font-bold"
                    : "text-ink-muted hover:text-ink-primary"
                }`}
              >
                {spd === "short" ? "CURTO" : spd === "medium" ? "MÉD" : "LONGO"}
              </button>
            ))}
          </div>

          {/* EQ Kill Momentary Toggle */}
          <button
            type="button"
            onClick={() => {
              if (djConfig) {
                void updateDjConfig({
                  ...djConfig,
                  eqKillMomentary: !djConfig.eqKillMomentary,
                });
              }
            }}
            title="Alterna botões KILL do EQ entre Trava (clique) e Momentâneo (segurar)"
            className="hidden 2xl:flex items-center gap-1 px-2 py-0.5 rounded-[2px] bg-well border border-chassis-700 text-[9.5px] font-mono text-ink-secondary hover:text-ink-primary"
          >
            <SlidersHorizontal className="w-2.5 h-2.5 text-signal-blue" />
            <span>
              EQ KILL: {djConfig?.eqKillMomentary ? "MOMENTÂNEO" : "TRAVA"}
            </span>
          </button>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {/* DJ Performance Keyboard Mode Toggle */}
          <button
            type="button"
            aria-pressed={keyboardMode}
            onClick={() => {
              if (djConfig) {
                void updateDjConfig({
                  ...djConfig,
                  keyboardModeEnabled: !djConfig.keyboardModeEnabled,
                });
              }
            }}
            title="Modo Teclado DJ: 1-8 Hot Cues · Q/P Beat Cut · W/E/I/O Roll · A/L Spin · S/K Brake · D/J Rev · Setas Crossfader · F1-F6 Mini-Dock"
            className={`flex items-center gap-1.5 px-2 py-0.5 rounded-[2px] border text-[10px] font-mono font-semibold transition-colors duration-75 ${
              keyboardMode
                ? "bg-signal-amber text-chassis-950 border-signal-amber"
                : "bg-chassis-800 border-chassis-600 text-ink-secondary hover:text-ink-primary"
            }`}
          >
            <Keyboard className="w-3 h-3" />
            <span>TECLADO DJ: {keyboardMode ? "ON" : "OFF"}</span>
          </button>

          {/* MIDI Controller & Learn Button */}
          <button
            type="button"
            onClick={() => {
              void refreshMidiDevices();
              setMidiModalOpen(true);
            }}
            className={`flex items-center gap-1.5 px-2 py-0.5 rounded-[2px] border text-[10px] font-mono font-semibold transition-colors duration-75 ${
              djConfig?.midiDeviceName
                ? "bg-signal-green/15 border-signal-green/60 text-signal-green"
                : "bg-chassis-800 border-chassis-600 text-ink-secondary hover:text-ink-primary"
            }`}
          >
            <Usb className="w-3 h-3" />
            <span className="max-w-[140px] truncate">
              {djConfig?.midiDeviceName ?? "MIDI / LEARN"}
            </span>
          </button>
        </div>
      </div>

      {/* Main Dual-Deck + Center Battle Mixer Bay */}
      <div className="flex-1 min-h-0 flex items-stretch gap-2 p-2 overflow-x-auto overflow-y-hidden">
        <DjDeckPanel
          deck="A"
          loaded={djDecks.A}
          loading={djLoadingDeck.A}
          uiState={deckUi.A}
          brakeSpeed={brakeSpeed}
          scratchSensitivity={scratchSensitivity}
          keyboardMode={keyboardMode}
          cueKeyLabels={deckACueLabels}
          onUpdateUi={(patch) => updateDeckUi("A", patch)}
          onDropTrackId={(itemId) => void loadTrackToDeck("A", itemId)}
          onUnload={() => void unloadDeck("A")}
        />

        <DjCenterMixer
          channelA={channels.A}
          channelB={channels.B}
          eqKillMomentary={djConfig?.eqKillMomentary ?? false}
          crossfader={crossfader}
          crossfaderCurve={djConfig?.crossfaderCurve ?? "smooth"}
          fx={fx}
          cueMix={cueMix}
          cueVolume={cueVolume}
          cueDeviceId={djConfig?.cueDeviceId ?? null}
          renderDevices={mixerDevices?.renderDevices ?? []}
          onUpdateChannel={handleUpdateChannel}
          onChangeCrossfader={handleChangeCrossfader}
          onChangeCurve={handleChangeCurve}
          onUpdateFx={handleUpdateFx}
          onChangeCueMix={handleChangeCueMix}
          onChangeCueDevice={(devId) => void setDjCueOutput(devId)}
        />

        <DjDeckPanel
          deck="B"
          loaded={djDecks.B}
          loading={djLoadingDeck.B}
          uiState={deckUi.B}
          brakeSpeed={brakeSpeed}
          scratchSensitivity={scratchSensitivity}
          keyboardMode={keyboardMode}
          cueKeyLabels={deckBCueLabels}
          onUpdateUi={(patch) => updateDeckUi("B", patch)}
          onDropTrackId={(itemId) => void loadTrackToDeck("B", itemId)}
          onUnload={() => void unloadDeck("B")}
        />
      </div>

      {/* Fixed Battle Mini-Dock (6 SFX Pads) + Collapsible Beats Crate */}
      <DjBottomDock
        effects={effects}
        songs={songs}
        activeEffectIds={activeEffectIds}
        miniDockIds={djConfig?.miniDockIds ?? []}
        keyboardMode={keyboardMode}
        miniDockKeys={miniDockKeys}
        onTriggerEffect={(id) => void playEffect(id)}
        onUpdateMiniDock={(ids) => {
          if (djConfig) {
            void updateDjConfig({ ...djConfig, miniDockIds: ids });
          }
        }}
        onLoadTrack={(deck, itemId) => void loadTrackToDeck(deck, itemId)}
      />

      {/* MIDI Controller & MIDI Learn Modal */}
      {midiModalOpen && (
        <div
          role="dialog"
          aria-modal="true"
          className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-4"
        >
          <div className="w-full max-w-xl rounded-[4px] bg-chassis-900 border border-chassis-600 overflow-hidden">
            <div className="px-4 py-2.5 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Usb className="w-4 h-4 text-signal-amber" />
                <h2 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                  Controladora DJ USB &amp; MIDI Learn (config.json)
                </h2>
              </div>
              <button
                type="button"
                onClick={() => {
                  setLearningAction(null);
                  void tauriApi.setMidiLearn(false);
                  setMidiModalOpen(false);
                }}
                className="p-1 rounded-[2px] text-ink-muted hover:text-ink-primary hover:bg-chassis-800"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="p-4 space-y-3 max-h-[75vh] overflow-y-auto">
              {/* Device Picker */}
              <div className="flex items-center gap-2">
                <select
                  value={djConfig?.midiDeviceName ?? ""}
                  onChange={(e) =>
                    void connectMidiDevice(e.target.value || null)
                  }
                  aria-label="Selecionar controladora MIDI USB"
                  className="flex-1 h-8 px-2.5 rounded-[3px] bg-well border border-chassis-700 text-[12px] text-ink-primary focus:outline-none focus:border-signal-amber"
                >
                  <option value="" className="bg-chassis-900">
                    -- Desconectado --
                  </option>
                  {midiDevices.map((d) => (
                    <option
                      key={d.index}
                      value={d.name}
                      className="bg-chassis-900"
                    >
                      {d.name}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  onClick={() => void refreshMidiDevices()}
                  className="h-8 px-2.5 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[11px] text-ink-primary flex items-center gap-1.5"
                >
                  <RefreshCw className="w-3.5 h-3.5" />
                  <span>Detectar</span>
                </button>
              </div>

              {learningAction && (
                <div className="p-2.5 rounded-[3px] bg-well border border-signal-amber text-[11px] font-mono text-signal-amber flex items-center justify-between">
                  <span>
                    AGUARDANDO MOVIMENTO MIDI PARA: {learningAction} ...
                  </span>
                  <button
                    type="button"
                    onClick={() => {
                      setLearningAction(null);
                      void tauriApi.setMidiLearn(false);
                    }}
                    className="px-2 py-0.5 rounded-[2px] bg-chassis-800 text-ink-primary"
                  >
                    Cancelar
                  </button>
                </div>
              )}

              {/* Action Mapping Table */}
              <div className="rounded-[3px] border border-chassis-700 bg-well divide-y divide-chassis-700/70">
                {MIDI_LEARN_ACTIONS.map((act) => {
                  const mapped = djConfig?.midiMappings.find(
                    (m) => m.action === act.id
                  );
                  const isLearning = learningAction === act.id;
                  return (
                    <div
                      key={act.id}
                      className="px-3 py-1.5 flex items-center justify-between gap-2 text-[11px]"
                    >
                      <span className="text-ink-primary">{act.label}</span>
                      <div className="flex items-center gap-1.5">
                        {mapped ? (
                          <span className="px-1.5 py-0.5 rounded-[2px] bg-chassis-900 border border-signal-green/40 text-signal-green font-mono text-[10px]">
                            CH{mapped.channel + 1}{" "}
                            {mapped.statusType === 0xb0 ? "CC" : "NOTE"} #
                            {mapped.control}
                          </span>
                        ) : (
                          <span className="text-[10px] font-mono text-ink-muted">
                            ---
                          </span>
                        )}
                        <button
                          type="button"
                          onClick={() => {
                            const next = isLearning ? null : act.id;
                            setLearningAction(next);
                            void tauriApi.setMidiLearn(next !== null);
                          }}
                          className={`px-2 py-0.5 rounded-[2px] border text-[10px] font-mono font-semibold ${
                            isLearning
                              ? "bg-signal-amber text-chassis-950 border-signal-amber"
                              : "bg-chassis-800 border-chassis-600 text-ink-secondary hover:text-ink-primary"
                          }`}
                        >
                          {isLearning ? "OUVINDO..." : "LEARN"}
                        </button>
                        {mapped && (
                          <button
                            type="button"
                            onClick={() => {
                              if (!djConfig) return;
                              void saveMidiMappings(
                                djConfig.midiMappings.filter(
                                  (m) => m.action !== act.id
                                )
                              );
                            }}
                            title="Remover mapeamento"
                            className="p-1 rounded-[2px] text-ink-muted hover:text-signal-red"
                          >
                            <Trash2 className="w-3 h-3" />
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
