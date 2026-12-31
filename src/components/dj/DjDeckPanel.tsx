import React, { useCallback, useRef, useState } from "react";
import {
  ArrowUpFromLine,
  Disc3,
  Headphones,
  Lock,
  Pause,
  Play,
  Radio,
  RotateCcw,
  Scissors,
  Sparkles,
} from "lucide-react";
import { getDeckTelemetry } from "../../lib/djTelemetry";
import { formatDurationMs, PAD_COLOR_SWATCHES, tauriApi } from "../../lib/tauri";
import type {
  DeckId,
  DjDeckLoadedPayload,
  VinylBrakeSpeed,
} from "../../types";
import { StudioFader } from "../studio/StudioFader";
import { DjJogWheelCanvas } from "./DjJogWheelCanvas";
import { DjWaveformCanvas } from "./DjWaveformCanvas";

const HOT_CUE_COLORS = [
  PAD_COLOR_SWATCHES[0],
  PAD_COLOR_SWATCHES[1],
  PAD_COLOR_SWATCHES[2],
  PAD_COLOR_SWATCHES[3],
  PAD_COLOR_SWATCHES[4],
  PAD_COLOR_SWATCHES[5],
  PAD_COLOR_SWATCHES[6],
  PAD_COLOR_SWATCHES[8],
];

const BEAT_ROLL_STEPS: Array<{ label: string; beats: number }> = [
  { label: "1/4", beats: 0.25 },
  { label: "1/8", beats: 0.125 },
  { label: "1/16", beats: 0.0625 },
  { label: "1/32", beats: 0.03125 },
];

const AUTO_LOOP_STEPS: Array<{ label: string; beats: number }> = [
  { label: "1/2", beats: 0.5 },
  { label: "1", beats: 1 },
  { label: "2", beats: 2 },
  { label: "4", beats: 4 },
  { label: "8", beats: 8 },
];

const PITCH_RANGES = [8, 16, 50] as const;

export interface DeckUiState {
  playing: boolean;
  pitchPercent: number;
  slipEnabled: boolean;
  keyLock: boolean;
  cueEnabled: boolean;
  phoneEnabled: boolean;
  callEnabled: boolean;
  loopBeats: number | null;
  activeRoll: number | null;
  beatCut: boolean;
  reverse: boolean;
  brake: boolean;
  echoOut: boolean;
}

interface DjDeckPanelProps {
  deck: DeckId;
  loaded: DjDeckLoadedPayload | null;
  loading: boolean;
  uiState: DeckUiState;
  brakeSpeed: VinylBrakeSpeed;
  scratchSensitivity: number;
  keyboardMode: boolean;
  cueKeyLabels: [string, string, string, string];
  onUpdateUi: (patch: Partial<DeckUiState>) => void;
  onDropTrackId: (itemId: string) => void;
  onUnload: () => void;
}

export const DjDeckPanel: React.FC<DjDeckPanelProps> = React.memo(
  ({
    deck,
    loaded,
    loading,
    uiState,
    brakeSpeed,
    scratchSensitivity,
    keyboardMode,
    cueKeyLabels,
    onUpdateUi,
    onDropTrackId,
    onUnload,
  }) => {
    const accentColor = deck === "A" ? "#38BDF8" : "#F59E0B";
    const accentText = deck === "A" ? "text-signal-blue" : "text-signal-amber";
    const accentBorder =
      deck === "A" ? "border-signal-blue/60" : "border-signal-amber/60";
    const accentBg =
      deck === "A" ? "bg-signal-blue/15" : "bg-signal-amber/15";

    const [pitchRange, setPitchRange] = useState<8 | 16 | 50>(16);
    const [dragOver, setDragOver] = useState(false);
    const tapTimesRef = useRef<number[]>([]);
    const prevRoutingRef = useRef<{
      phoneEnabled: boolean;
      callEnabled: boolean;
    }>({ phoneEnabled: true, callEnabled: true });

    const isPhoneOnly = uiState.phoneEnabled && !uiState.callEnabled;

    const applyRouting = useCallback(
      (phoneEnabled: boolean, callEnabled: boolean) => {
        onUpdateUi({
          phoneEnabled,
          callEnabled,
          cueEnabled: phoneEnabled && !callEnabled,
        });
        void tauriApi.djSetDeckParams({ deck, phoneEnabled, callEnabled });
      },
      [deck, onUpdateUi]
    );

    const handleTogglePhone = useCallback(() => {
      applyRouting(!uiState.phoneEnabled, uiState.callEnabled);
    }, [uiState.phoneEnabled, uiState.callEnabled, applyRouting]);

    const handleToggleCall = useCallback(() => {
      applyRouting(uiState.phoneEnabled, !uiState.callEnabled);
    }, [uiState.phoneEnabled, uiState.callEnabled, applyRouting]);

    const handleTogglePhoneOnly = useCallback(() => {
      if (isPhoneOnly) {
        const restore = prevRoutingRef.current;
        const nextPhone = restore.phoneEnabled;
        const nextCall = restore.callEnabled || (!restore.phoneEnabled && !restore.callEnabled);
        applyRouting(nextPhone, nextCall);
      } else {
        prevRoutingRef.current = {
          phoneEnabled: uiState.phoneEnabled,
          callEnabled: uiState.callEnabled,
        };
        applyRouting(true, false);
      }
    }, [isPhoneOnly, uiState.phoneEnabled, uiState.callEnabled, applyRouting]);

    const routingStatus = uiState.phoneEnabled
      ? uiState.callEnabled
        ? {
            label: "NO AR + FONE",
            cls: "bg-signal-green/15 border-signal-green/50 text-signal-green",
          }
        : {
            label: "ISOLADO NO FONE",
            cls: "bg-signal-blue/20 border-signal-blue text-signal-blue",
          }
      : uiState.callEnabled
        ? {
            label: "SÓ NA CALL",
            cls: "bg-signal-amber/20 border-signal-amber text-signal-amber",
          }
        : {
            label: "SILENCIADO",
            cls: "bg-well border-chassis-700 text-ink-muted",
          };

    const brakeDurationMs =
      brakeSpeed === "short" ? 260 : brakeSpeed === "long" ? 1450 : 680;

    const handleTogglePlay = useCallback(() => {
      if (!loaded) return;
      const next = !uiState.playing;
      onUpdateUi({ playing: next, brake: false, echoOut: false });
      void tauriApi.djSetPlaying(deck, next);
    }, [deck, loaded, uiState.playing, onUpdateUi]);

    const handleTapTempo = useCallback(() => {
      const now = performance.now();
      const history = tapTimesRef.current;
      if (history.length > 0 && now - history[history.length - 1] > 2200) {
        tapTimesRef.current = [now];
        return;
      }
      history.push(now);
      if (history.length > 6) history.shift();
      if (history.length >= 2) {
        let sum = 0;
        for (let i = 1; i < history.length; i++) {
          sum += history[i] - history[i - 1];
        }
        const avgMs = sum / (history.length - 1);
        const bpm = Math.max(35, Math.min(300, 60000 / avgMs));
        void tauriApi.djSetBpm(deck, loaded?.itemId ?? null, bpm);
      }
    }, [deck, loaded]);

    const handleHotCuePointerDown = useCallback(
      (index: number, e: React.PointerEvent<HTMLButtonElement>) => {
        if (e.button !== 0 || !loaded) return;
        e.preventDefault();
        const existing = loaded.hotCues.find((c) => c.index === index);
        if (existing) {
          onUpdateUi({ playing: true, brake: false, echoOut: false });
          void tauriApi.djJumpHotCue(deck, existing.positionMs);
        } else {
          const tel = getDeckTelemetry(deck);
          const posMs = Math.max(0, Math.round(tel.positionMs));
          const color = HOT_CUE_COLORS[index % HOT_CUE_COLORS.length];
          void tauriApi.djSetHotCue(
            loaded.itemId,
            index,
            posMs,
            `CUE ${index + 1}`,
            color
          );
        }
      },
      [deck, loaded, onUpdateUi]
    );

    const handleHotCueClear = useCallback(
      (index: number, e: React.MouseEvent<HTMLButtonElement>) => {
        e.preventDefault();
        if (!loaded) return;
        void tauriApi.djClearHotCue(loaded.itemId, index);
      },
      [loaded]
    );

    return (
      <section
        onDragOver={(e) => {
          e.preventDefault();
          setDragOver(true);
        }}
        onDragLeave={() => setDragOver(false)}
        onDrop={(e) => {
          e.preventDefault();
          setDragOver(false);
          const itemId = e.dataTransfer.getData("application/x-opensound-item");
          if (itemId) onDropTrackId(itemId);
        }}
        className={`flex-1 min-w-[310px] min-h-0 flex flex-col rounded-[4px] bg-chassis-900 border transition-colors duration-75 overflow-hidden ${
          dragOver ? accentBorder : "border-chassis-700"
        }`}
      >
        {/* Top Deck Rail */}
        <div
          className="h-[2px] w-full shrink-0"
          style={{ backgroundColor: accentColor }}
        />

        {/* Deck Header Bar */}
        <div className="shrink-0 px-2 py-1 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between gap-1.5">
          <div className="flex items-center gap-1.5 min-w-0">
            <span
              className={`px-1.5 py-0.5 rounded-[2px] bg-well border ${accentBorder} ${accentText} text-[9.5px] font-mono font-bold shrink-0`}
            >
              DECK {deck}
            </span>
            <span
              className="text-[11px] font-medium text-ink-primary truncate"
              title={loaded?.name ?? "Sem faixa carregada"}
            >
              {loading
                ? "Decodificando & analisando BPM..."
                : loaded
                  ? loaded.name
                  : "Solte um beat aqui"}
            </span>
          </div>

          <div className="flex items-center gap-1 shrink-0">
            <div className="flex items-center bg-well border border-chassis-700 rounded-[2px] p-px">
              <button
                type="button"
                disabled={!loaded}
                onClick={() => {
                  if (!loaded) return;
                  void tauriApi.djScaleBpm(
                    deck,
                    loaded.itemId,
                    loaded.relativePath,
                    0.5
                  );
                }}
                title="Metade do BPM base (÷2) sem alterar velocidade · recalcula Auto-Loop/Roll e salva em library.json"
                className="px-1 py-0.5 rounded-[1px] hover:bg-chassis-800 text-[9px] font-mono tabular-nums font-semibold text-ink-secondary hover:text-signal-amber disabled:opacity-35"
              >
                ÷2
              </button>
              <span className="w-px h-3 bg-chassis-700" />
              <button
                type="button"
                disabled={!loaded}
                onClick={() => {
                  if (!loaded) return;
                  void tauriApi.djScaleBpm(
                    deck,
                    loaded.itemId,
                    loaded.relativePath,
                    2.0
                  );
                }}
                title="Dobro do BPM base (×2) sem alterar velocidade · recalcula Auto-Loop/Roll e salva em library.json"
                className="px-1 py-0.5 rounded-[1px] hover:bg-chassis-800 text-[9px] font-mono tabular-nums font-semibold text-ink-secondary hover:text-signal-amber disabled:opacity-35"
              >
                ×2
              </button>
            </div>

            <button
              type="button"
              onPointerDown={(e) => {
                if (e.button === 0) handleTapTempo();
              }}
              title="Tap Tempo (clique no ritmo para calibrar o BPM)"
              className="px-1.5 py-0.5 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[9px] font-mono text-ink-secondary hover:text-ink-primary"
            >
              TAP
            </button>

            <button
              type="button"
              disabled={!loaded}
              onClick={() => void tauriApi.djSyncDeck(deck)}
              title="SYNC inteligente: iguala ao múltiplo musical mais próximo do deck oposto"
              className="px-1.5 py-0.5 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[9px] font-mono font-semibold text-signal-green disabled:opacity-40"
            >
              SYNC
            </button>

            <button
              type="button"
              aria-pressed={uiState.slipEnabled}
              onClick={() => {
                const next = !uiState.slipEnabled;
                onUpdateUi({ slipEnabled: next });
                void tauriApi.djSetDeckParams({ deck, slipEnabled: next });
              }}
              title="Slip Mode: mantém o tempo paralelo avançando durante Scratch, Roll, Loop e Reverse"
              className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-semibold transition-colors duration-75 ${
                uiState.slipEnabled
                  ? "bg-signal-green/20 border-signal-green text-signal-green"
                  : "bg-well border-chassis-700 text-ink-muted hover:text-ink-secondary"
              }`}
            >
              SLIP
            </button>

            <button
              type="button"
              aria-pressed={uiState.keyLock}
              onClick={() => {
                const next = !uiState.keyLock;
                onUpdateUi({ keyLock: next });
                void tauriApi.djSetDeckParams({ deck, keyLock: next });
              }}
              title="Key Lock (WSOLA Pure Rust): preserva o tom ao alterar a velocidade (desativa automaticamente durante Scratch)"
              className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-semibold flex items-center gap-0.5 transition-colors duration-75 ${
                uiState.keyLock
                  ? `${accentBg} ${accentBorder} ${accentText}`
                  : "bg-well border-chassis-700 text-ink-muted hover:text-ink-secondary"
              }`}
            >
              <Lock className="w-2.5 h-2.5" />
              <span>KEY</span>
            </button>

            {loaded && (
              <button
                type="button"
                onClick={onUnload}
                title="Ejetar faixa do deck"
                className="p-0.5 rounded-[2px] bg-well border border-chassis-700 text-ink-muted hover:text-signal-red"
              >
                <ArrowUpFromLine className="w-3 h-3" />
              </button>
            )}
          </div>
        </div>

        {/* Independent Dual-Bus Routing Bar (FONE A1 / CALL B1-B2 / SÓ FONE PFL) */}
        <div className="shrink-0 px-2 py-0.5 border-b border-chassis-700 bg-chassis-900/95 flex items-center justify-between gap-1.5">
          <div className="flex items-center gap-1">
            <button
              type="button"
              aria-pressed={uiState.phoneEnabled}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                e.preventDefault();
                handleTogglePhone();
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  handleTogglePhone();
                }
              }}
              title="FONE (A1): liga/desliga o som deste deck nos seus ouvidos"
              className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-bold flex items-center gap-1 select-none transition-colors duration-75 ${
                uiState.phoneEnabled
                  ? "bg-signal-blue/20 border-signal-blue text-signal-blue"
                  : "bg-well border-chassis-700 text-ink-muted hover:text-ink-secondary"
              }`}
            >
              <Headphones className="w-2.5 h-2.5" />
              <span>FONE</span>
            </button>

            <button
              type="button"
              aria-pressed={uiState.callEnabled}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                e.preventDefault();
                handleToggleCall();
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  handleToggleCall();
                }
              }}
              title="CALL / NO AR (B1/B2): liga/desliga o envio deste deck para a call e o mixador"
              className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-bold flex items-center gap-1 select-none transition-colors duration-75 ${
                uiState.callEnabled
                  ? "bg-signal-green/20 border-signal-green text-signal-green"
                  : "bg-well border-chassis-700 text-ink-muted hover:text-ink-secondary"
              }`}
            >
              <Radio className="w-2.5 h-2.5" />
              <span>CALL</span>
            </button>

            <button
              type="button"
              aria-pressed={isPhoneOnly}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                e.preventDefault();
                handleTogglePhoneOnly();
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  handleTogglePhoneOnly();
                }
              }}
              title="Pré-escuta isolada (1 clique): ativa FONE = ON e CALL = OFF em modo PFL (ouve mesmo com Crossfader no outro deck). Clique novamente para restaurar."
              className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-bold select-none transition-colors duration-75 ${
                isPhoneOnly
                  ? "bg-signal-blue text-chassis-950 border-signal-blue"
                  : "bg-chassis-800 border-chassis-600 text-ink-secondary hover:text-signal-blue hover:border-signal-blue/60"
              }`}
            >
              SÓ FONE
            </button>
          </div>

          <div className="flex items-center gap-1.5 shrink-0">
            {loaded && (
              <span
                title="BPM base da faixa (use ÷2 ou ×2 no topo para ajustar a oitava)"
                className="px-1.5 py-0.5 rounded-[2px] bg-well border border-chassis-700 text-[9px] font-mono tabular-nums text-ink-primary"
              >
                {loaded.bpm.toFixed(1)} BPM
              </span>
            )}
            <span
              className={`px-1.5 py-0.5 rounded-[2px] border text-[8.5px] font-mono font-bold tracking-[0.06em] shrink-0 ${routingStatus.cls}`}
            >
              {routingStatus.label}
            </span>
          </div>
        </div>

        {/* Main Deck Body */}
        <div className="p-2 flex-1 min-h-0 flex flex-col justify-between gap-1.5 overflow-y-auto">
          {/* 60 FPS Interactive Waveform */}
          <DjWaveformCanvas
            deck={deck}
            peaks={loaded?.peaks ?? []}
            hotCues={loaded?.hotCues ?? []}
            durationMs={loaded?.durationMs ?? 0}
            accentColor={accentColor}
            onSeek={(ms) => void tauriApi.djSeek(deck, ms)}
          />

          {/* Platter + Transport + Pitch Fader */}
          <div className="flex items-center justify-between gap-2 shrink-0">
            {/* Transport & Vinyl One-Shot Effects */}
            <div className="flex flex-col gap-1 w-[102px] shrink-0">
              <button
                type="button"
                disabled={!loaded}
                onPointerDown={(e) => {
                  if (e.button === 0) handleTogglePlay();
                }}
                className={`h-8 rounded-[3px] border font-mono text-[10.5px] font-bold flex items-center justify-center gap-1.5 transition-colors duration-75 disabled:opacity-40 ${
                  uiState.playing
                    ? "bg-signal-green/20 border-signal-green text-signal-green"
                    : "bg-chassis-800 border-chassis-600 text-ink-primary hover:border-signal-green/60"
                }`}
              >
                {uiState.playing ? (
                  <>
                    <Pause className="w-3.5 h-3.5 fill-current" />
                    <span>PLAY</span>
                  </>
                ) : (
                  <>
                    <Play className="w-3.5 h-3.5 fill-current" />
                    <span>PLAY</span>
                  </>
                )}
              </button>

              {/* Beat Cut / Transform (Momentary 2ms mute) */}
              <button
                type="button"
                disabled={!loaded}
                onPointerDown={(e) => {
                  if (e.button !== 0) return;
                  e.preventDefault();
                  e.currentTarget.setPointerCapture(e.pointerId);
                  onUpdateUi({ beatCut: true });
                  void tauriApi.djSetBeatCut(deck, true);
                }}
                onPointerUp={() => {
                  onUpdateUi({ beatCut: false });
                  void tauriApi.djSetBeatCut(deck, false);
                }}
                onPointerCancel={() => {
                  onUpdateUi({ beatCut: false });
                  void tauriApi.djSetBeatCut(deck, false);
                }}
                title="Beat Cut / Transform: corte seco momentâneo para punchline"
                className={`h-6 rounded-[2px] border font-mono text-[9px] font-bold flex items-center justify-center gap-1 select-none disabled:opacity-40 ${
                  uiState.beatCut
                    ? "bg-signal-red border-[#ef4444] text-ink-primary"
                    : "bg-chassis-800 border-chassis-600 text-ink-primary hover:border-signal-red/60"
                }`}
              >
                <Scissors className="w-3 h-3" />
                <span>BEAT CUT</span>
              </button>

              {/* Vinyl FX Grid: Backspin / Brake / Reverse / Echo Out */}
              <div className="grid grid-cols-2 gap-1">
                <button
                  type="button"
                  disabled={!loaded}
                  onPointerDown={(e) => {
                    if (e.button !== 0) return;
                    e.preventDefault();
                    void tauriApi.djTriggerBackspin(deck);
                  }}
                  title="Backspin (vinil girando rápido para trás)"
                  className="h-[22px] rounded-[2px] bg-well hover:bg-chassis-800 border border-chassis-700 hover:border-chassis-600 text-[8.5px] font-mono font-semibold text-ink-secondary hover:text-ink-primary disabled:opacity-40"
                >
                  SPIN
                </button>

                <button
                  type="button"
                  disabled={!loaded}
                  onPointerDown={(e) => {
                    if (e.button !== 0) return;
                    e.preventDefault();
                    e.currentTarget.setPointerCapture(e.pointerId);
                    onUpdateUi({ brake: true });
                    void tauriApi.djSetVinylBrake(deck, true, brakeDurationMs);
                  }}
                  onPointerUp={() => {
                    onUpdateUi({ brake: false });
                    void tauriApi.djSetVinylBrake(deck, false, brakeDurationMs);
                  }}
                  onPointerCancel={() => {
                    onUpdateUi({ brake: false });
                    void tauriApi.djSetVinylBrake(deck, false, brakeDurationMs);
                  }}
                  title="Vinyl Brake: freia o prato até 0.0x e retoma ao soltar"
                  className={`h-[22px] rounded-[2px] border text-[8.5px] font-mono font-semibold disabled:opacity-40 ${
                    uiState.brake
                      ? "bg-signal-amber text-chassis-950 border-signal-amber"
                      : "bg-well border-chassis-700 text-ink-secondary hover:text-ink-primary"
                  }`}
                >
                  BRAKE
                </button>

                <button
                  type="button"
                  disabled={!loaded}
                  onPointerDown={(e) => {
                    if (e.button !== 0) return;
                    e.preventDefault();
                    e.currentTarget.setPointerCapture(e.pointerId);
                    onUpdateUi({ reverse: true });
                    void tauriApi.djSetReverse(deck, true);
                  }}
                  onPointerUp={() => {
                    onUpdateUi({ reverse: false });
                    void tauriApi.djSetReverse(deck, false);
                  }}
                  onPointerCancel={() => {
                    onUpdateUi({ reverse: false });
                    void tauriApi.djSetReverse(deck, false);
                  }}
                  title="Reverse Momentâneo (-1.0x)"
                  className={`h-[22px] rounded-[2px] border text-[8.5px] font-mono font-semibold flex items-center justify-center gap-0.5 disabled:opacity-40 ${
                    uiState.reverse
                      ? "bg-signal-red/25 border-signal-red text-signal-red"
                      : "bg-well border-chassis-700 text-ink-secondary hover:text-ink-primary"
                  }`}
                >
                  <RotateCcw className="w-2.5 h-2.5" />
                  <span>REV</span>
                </button>

                <button
                  type="button"
                  disabled={!loaded}
                  onPointerDown={(e) => {
                    if (e.button !== 0) return;
                    e.preventDefault();
                    onUpdateUi({ echoOut: !uiState.echoOut });
                    void tauriApi.djTriggerEchoOut(deck);
                  }}
                  title="Echo Out: corta o deck deixando a cauda do eco sincronizada no BPM"
                  className={`h-[22px] rounded-[2px] border text-[8.5px] font-mono font-semibold flex items-center justify-center gap-0.5 disabled:opacity-40 ${
                    uiState.echoOut
                      ? `${accentBg} ${accentBorder} ${accentText}`
                      : "bg-well border-chassis-700 text-ink-secondary hover:text-ink-primary"
                  }`}
                >
                  <Sparkles className="w-2.5 h-2.5" />
                  <span>ECHO</span>
                </button>
              </div>
            </div>

            {/* Interactive 60 FPS Vinyl Jog Wheel (33 1/3 RPM Spring-Damper Physics) */}
            <div className="flex flex-col items-center justify-center">
              <DjJogWheelCanvas
                deck={deck}
                accentColor={accentColor}
                responsive
                scratchSensitivity={scratchSensitivity}
                onPlatterTouch={(active) =>
                  void tauriApi.djPlatterTouch(deck, active)
                }
                onPlatterDelta={(deltaSamples) =>
                  void tauriApi.djPlatterDelta(deck, deltaSamples)
                }
                onJogNudge={(delta) => void tauriApi.djJogNudge(deck, delta)}
              />
            </div>

            {/* Pitch Tempo Fader (±8% / ±16% / ±50%) */}
            <div className="flex flex-col items-center gap-0.5 w-[56px] shrink-0 self-stretch">
              <button
                type="button"
                onClick={() => {
                  const idx = PITCH_RANGES.indexOf(pitchRange);
                  setPitchRange(PITCH_RANGES[(idx + 1) % PITCH_RANGES.length]);
                }}
                title="Alterar alcance do Pitch (±8%, ±16%, ±50%)"
                className="w-full py-0.5 rounded-[2px] bg-well border border-chassis-700 text-[8.5px] font-mono tabular-nums text-ink-secondary hover:text-ink-primary"
              >
                ±{pitchRange}%
              </button>

              <StudioFader
                value={uiState.pitchPercent}
                min={-pitchRange}
                max={pitchRange}
                step={0.1}
                defaultValue={0}
                unityValue={0}
                orientation="vertical"
                label={`Pitch Deck ${deck}`}
                accentColor={accentColor}
                className="flex-1 min-h-[68px]"
                onChange={(val) => {
                  onUpdateUi({ pitchPercent: val });
                  void tauriApi.djSetDeckParams({ deck, pitchPercent: val });
                }}
              />

              <span className="text-[8.5px] font-mono tabular-nums text-ink-secondary leading-none">
                {uiState.pitchPercent >= 0 ? "+" : ""}
                {uiState.pitchPercent.toFixed(1)}%
              </span>
            </div>
          </div>

          {/* Beat Roll (Momentary Stutter) + Auto-Loop Row */}
          <div className="grid grid-cols-2 gap-1.5 shrink-0">
            {/* Beat Roll */}
            <div className="rounded-[3px] bg-well border border-chassis-700 p-1 space-y-0.5">
              <div className="flex items-center justify-between text-[8px] font-mono uppercase tracking-[0.06em] text-ink-muted leading-none">
                <span>BEAT ROLL</span>
                <span className={accentText}>STUTTER</span>
              </div>
              <div className="grid grid-cols-4 gap-0.5">
                {BEAT_ROLL_STEPS.map((st) => {
                  const active = uiState.activeRoll === st.beats;
                  return (
                    <button
                      key={st.label}
                      type="button"
                      disabled={!loaded}
                      onPointerDown={(e) => {
                        if (e.button !== 0) return;
                        e.preventDefault();
                        e.currentTarget.setPointerCapture(e.pointerId);
                        onUpdateUi({ activeRoll: st.beats });
                        void tauriApi.djSetBeatRoll(deck, true, st.beats);
                      }}
                      onPointerUp={() => {
                        onUpdateUi({ activeRoll: null });
                        void tauriApi.djSetBeatRoll(deck, false, st.beats);
                      }}
                      onPointerCancel={() => {
                        onUpdateUi({ activeRoll: null });
                        void tauriApi.djSetBeatRoll(deck, false, st.beats);
                      }}
                      className={`h-[22px] rounded-[2px] border text-[9px] font-mono tabular-nums font-semibold select-none disabled:opacity-40 ${
                        active
                          ? "bg-signal-amber text-chassis-950 border-signal-amber"
                          : "bg-chassis-800 border-chassis-700 text-ink-secondary hover:text-ink-primary hover:border-chassis-600"
                      }`}
                    >
                      {st.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Auto-Loop + /2 / x2 */}
            <div className="rounded-[3px] bg-well border border-chassis-700 p-1 space-y-0.5">
              <div className="flex items-center justify-between text-[8px] font-mono uppercase tracking-[0.06em] text-ink-muted leading-none">
                <span>AUTO-LOOP</span>
                <div className="flex items-center gap-0.5">
                  <button
                    type="button"
                    disabled={!loaded}
                    onClick={() => void tauriApi.djScaleLoop(deck, 0.5)}
                    className="px-1 bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 rounded-[2px] text-ink-primary disabled:opacity-40"
                  >
                    /2
                  </button>
                  <button
                    type="button"
                    disabled={!loaded}
                    onClick={() => void tauriApi.djScaleLoop(deck, 2.0)}
                    className="px-1 bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 rounded-[2px] text-ink-primary disabled:opacity-40"
                  >
                    x2
                  </button>
                  <button
                    type="button"
                    disabled={!loaded || uiState.loopBeats === null}
                    onClick={() => {
                      onUpdateUi({ loopBeats: null });
                      void tauriApi.djClearLoop(deck);
                    }}
                    className="px-1 bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 rounded-[2px] text-signal-red disabled:opacity-35"
                  >
                    OFF
                  </button>
                </div>
              </div>
              <div className="grid grid-cols-5 gap-0.5">
                {AUTO_LOOP_STEPS.map((lp) => {
                  const active = uiState.loopBeats === lp.beats;
                  return (
                    <button
                      key={lp.label}
                      type="button"
                      disabled={!loaded}
                      onClick={() => {
                        const next = active ? null : lp.beats;
                        onUpdateUi({ loopBeats: next });
                        void tauriApi.djSetAutoLoop(deck, lp.beats);
                      }}
                      className={`h-[22px] rounded-[2px] border text-[9px] font-mono tabular-nums font-semibold disabled:opacity-40 ${
                        active
                          ? "bg-signal-green/25 border-signal-green text-signal-green"
                          : "bg-chassis-800 border-chassis-700 text-ink-secondary hover:text-ink-primary hover:border-chassis-600"
                      }`}
                    >
                      {lp.label}
                    </button>
                  );
                })}
              </div>
            </div>
          </div>

          {/* 8 Hot Cue Performance Pads (2x4) — Left-click mark/jump, Right-click clear */}
          <div className="space-y-1 shrink-0">
            <div className="flex items-center justify-between text-[8px] font-mono uppercase tracking-[0.06em] text-ink-muted leading-none">
              <span className="flex items-center gap-1">
                <Disc3 className="w-2.5 h-2.5" />
                HOT CUES (1–8)
              </span>
              <span>ESQ: MARCAR/DISPARAR · DIR: APAGAR</span>
            </div>
            <div className="grid grid-cols-4 gap-1">
              {Array.from({ length: 8 }, (_, idx) => {
                const cue = loaded?.hotCues.find((c) => c.index === idx);
                const padColor =
                  cue?.color ?? HOT_CUE_COLORS[idx % HOT_CUE_COLORS.length];
                const keyBadge =
                  keyboardMode && idx < 4 ? cueKeyLabels[idx] : null;
                return (
                  <button
                    key={idx}
                    type="button"
                    disabled={!loaded}
                    onPointerDown={(e) => handleHotCuePointerDown(idx, e)}
                    onContextMenu={(e) => handleHotCueClear(idx, e)}
                    style={{
                      borderColor: cue ? padColor : undefined,
                    }}
                    className={`relative h-7 xl:h-8 rounded-[3px] border px-1.5 flex flex-col justify-between py-0.5 text-left select-none disabled:opacity-35 transition-colors duration-75 ${
                      cue
                        ? "bg-chassis-800 hover:bg-chassis-700"
                        : "bg-well border-chassis-700 hover:border-chassis-600"
                    }`}
                  >
                    <div
                      className="absolute top-0 left-0 right-0 h-[2px] rounded-t-[2px]"
                      style={{
                        backgroundColor: padColor,
                        opacity: cue ? 1 : 0.25,
                      }}
                    />
                    <div className="flex items-center justify-between w-full leading-none pt-0.5">
                      <span className="text-[8.5px] font-mono tabular-nums font-bold text-ink-primary">
                        {idx + 1}
                      </span>
                      {keyBadge && (
                        <span className="text-[7.5px] font-mono px-1 bg-chassis-950 border border-chassis-600 rounded-[1px] text-signal-amber">
                          {keyBadge}
                        </span>
                      )}
                    </div>
                    <span className="text-[8.5px] font-mono tabular-nums text-ink-secondary leading-none truncate">
                      {cue ? formatDurationMs(cue.positionMs) : "---"}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      </section>
    );
  }
);
DjDeckPanel.displayName = "DjDeckPanel";
