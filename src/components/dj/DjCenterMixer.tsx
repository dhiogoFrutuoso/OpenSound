import React, { useEffect, useRef } from "react";
import { Headphones, Sliders, Sparkles } from "lucide-react";
import { djTelemetryRef } from "../../lib/djTelemetry";
import { formatDb } from "../../lib/tauri";
import type {
  CrossfaderCurve,
  DeckId,
  DjFxTarget,
  DjFxType,
  MixerDeviceInfo,
} from "../../types";
import { StudioFader } from "../studio/StudioFader";
import { StudioKnob } from "../studio/StudioKnob";

export interface DeckMixerChannelState {
  gainDb: number;
  eqLowDb: number;
  eqMidDb: number;
  eqHighDb: number;
  killLow: boolean;
  killMid: boolean;
  killHigh: boolean;
  filter: number;
}

export interface DjFxState {
  fxType: DjFxType;
  target: DjFxTarget;
  enabled: boolean;
  dryWet: number;
  beatDivision: number;
}

interface DjCenterMixerProps {
  channelA: DeckMixerChannelState;
  channelB: DeckMixerChannelState;
  eqKillMomentary: boolean;
  crossfader: number;
  crossfaderCurve: CrossfaderCurve;
  fx: DjFxState;
  cueMix: number;
  cueVolume: number;
  cueDeviceId: string | null;
  renderDevices: MixerDeviceInfo[];
  onUpdateChannel: (
    deck: DeckId,
    patch: Partial<DeckMixerChannelState>
  ) => void;
  onChangeCrossfader: (value: number) => void;
  onChangeCurve: (curve: CrossfaderCurve) => void;
  onUpdateFx: (patch: Partial<DjFxState>) => void;
  onChangeCueMix: (mix: number, vol: number, persist: boolean) => void;
  onChangeCueDevice: (deviceId: string | null) => void;
}

const FX_TYPES: Array<{ id: DjFxType; label: string }> = [
  { id: "echo", label: "ECHO" },
  { id: "reverb", label: "REV" },
  { id: "flanger", label: "FLNG" },
  { id: "gater", label: "GATE" },
];

const FX_TARGETS: Array<{ id: DjFxTarget; label: string }> = [
  { id: "deckA", label: "A" },
  { id: "master", label: "MST" },
  { id: "deckB", label: "B" },
];

const FX_DIVS: Array<{ label: string; value: number }> = [
  { label: "1/4", value: 0.25 },
  { label: "1/2", value: 0.5 },
  { label: "3/4", value: 0.75 },
  { label: "1", value: 1.0 },
];

/** Compact 60 FPS Canvas Stereo VU meter reading directly from `djTelemetryRef`. */
const DjMiniVuCanvas: React.FC<{ source: "A" | "B" | "master" }> = React.memo(
  ({ source }) => {
    const ref = useRef<HTMLCanvasElement | null>(null);

    useEffect(() => {
      let raf = 0;
      let holdL = 0;
      let holdR = 0;

      const draw = () => {
        const canvas = ref.current;
        if (canvas) {
          const ctx = canvas.getContext("2d");
          if (ctx) {
            const f = djTelemetryRef.frame;
            const rawL =
              source === "A"
                ? f.deckA.peakL
                : source === "B"
                  ? f.deckB.peakL
                  : f.masterPeakL;
            const rawR =
              source === "A"
                ? f.deckA.peakR
                : source === "B"
                  ? f.deckB.peakR
                  : f.masterPeakR;

            holdL = rawL > holdL ? rawL : holdL * 0.88;
            holdR = rawR > holdR ? rawR : holdR * 0.88;

            const rect = canvas.getBoundingClientRect();
            const w = Math.max(12, Math.floor(rect.width || 14));
            const h = Math.max(64, Math.floor(rect.height || 88));
            if (canvas.width !== w || canvas.height !== h) {
              canvas.width = w;
              canvas.height = h;
            }
            ctx.fillStyle = "#07080A";
            ctx.fillRect(0, 0, w, h);

            const segs = 16;
            const segH = (h - 2) / segs;
            const drawBar = (val: number, x: number, barW: number) => {
              const lit = Math.round(Math.min(1, val) * segs);
              for (let i = 0; i < segs; i++) {
                const y = h - 1 - (i + 1) * segH;
                if (i < lit) {
                  ctx.fillStyle =
                    i >= segs - 2
                      ? "#DC2626"
                      : i >= segs - 5
                        ? "#EAB308"
                        : "#22C55E";
                } else {
                  ctx.fillStyle = "#181B22";
                }
                ctx.fillRect(x, y + 0.5, barW, Math.max(1, segH - 1.2));
              }
            };

            drawBar(holdL, 1, w / 2 - 2);
            drawBar(holdR, w / 2 + 1, w / 2 - 2);
          }
        }
        raf = window.requestAnimationFrame(draw);
      };

      raf = window.requestAnimationFrame(draw);
      return () => window.cancelAnimationFrame(raf);
    }, [source]);

    return (
      <canvas
        ref={ref}
        width={14}
        height={88}
        className="w-[14px] h-full min-h-[76px] rounded-[2px] border border-chassis-700 shrink-0"
      />
    );
  }
);
DjMiniVuCanvas.displayName = "DjMiniVuCanvas";

export const DjCenterMixer: React.FC<DjCenterMixerProps> = React.memo(
  ({
    channelA,
    channelB,
    eqKillMomentary,
    crossfader,
    crossfaderCurve,
    fx,
    cueMix,
    cueVolume,
    cueDeviceId,
    renderDevices,
    onUpdateChannel,
    onChangeCrossfader,
    onChangeCurve,
    onUpdateFx,
    onChangeCueMix,
    onChangeCueDevice,
  }) => {
    const renderEqColumn = (
      deck: DeckId,
      ch: DeckMixerChannelState,
      accent: string
    ) => {
      const bindKill = (
        band: "killLow" | "killMid" | "killHigh",
        active: boolean
      ) => ({
        onPointerDown: (e: React.PointerEvent<HTMLButtonElement>) => {
          if (e.button !== 0) return;
          e.preventDefault();
          if (eqKillMomentary) {
            e.currentTarget.setPointerCapture(e.pointerId);
            onUpdateChannel(deck, { [band]: true });
          } else {
            onUpdateChannel(deck, { [band]: !active });
          }
        },
        onPointerUp: () => {
          if (eqKillMomentary) {
            onUpdateChannel(deck, { [band]: false });
          }
        },
        onPointerCancel: () => {
          if (eqKillMomentary) {
            onUpdateChannel(deck, { [band]: false });
          }
        },
      });

      const bands: Array<{
        label: string;
        valKey: "eqHighDb" | "eqMidDb" | "eqLowDb";
        killKey: "killHigh" | "killMid" | "killLow";
        val: number;
        killed: boolean;
      }> = [
        {
          label: "HI",
          valKey: "eqHighDb",
          killKey: "killHigh",
          val: ch.eqHighDb,
          killed: ch.killHigh,
        },
        {
          label: "MID",
          valKey: "eqMidDb",
          killKey: "killMid",
          val: ch.eqMidDb,
          killed: ch.killMid,
        },
        {
          label: "LOW",
          valKey: "eqLowDb",
          killKey: "killLow",
          val: ch.eqLowDb,
          killed: ch.killLow,
        },
      ];

      return (
        <div className="flex-1 min-h-0 flex flex-col items-center gap-1 bg-chassis-950/70 rounded-[3px] border border-chassis-700 px-1 py-1">
          <span
            className="text-[8.5px] font-mono font-bold tracking-[0.08em] leading-none shrink-0"
            style={{ color: accent }}
          >
            CH {deck}
          </span>

          {/* 3-Band Isolator EQ + Kill */}
          {bands.map((b) => (
            <div key={b.label} className="flex items-center gap-1 shrink-0">
              <StudioKnob
                value={b.val}
                min={-24}
                max={12}
                step={0.5}
                defaultValue={0}
                bipolarCenter={0}
                size={24}
                accentColor={accent}
                label={`${b.label} Deck ${deck}`}
                onChange={(v) => onUpdateChannel(deck, { [b.valKey]: v })}
              />
              <div className="flex flex-col items-center gap-0.5 w-7">
                <span className="text-[7.5px] font-mono text-ink-muted leading-none">
                  {b.label}
                </span>
                <button
                  type="button"
                  {...bindKill(b.killKey, b.killed)}
                  title={`Kill ${b.label} (${eqKillMomentary ? "Momentâneo" : "Trava"})`}
                  className={`w-full py-px rounded-[2px] border text-[7px] font-mono font-bold select-none leading-tight ${
                    b.killed
                      ? "bg-signal-red border-[#ef4444] text-ink-primary"
                      : "bg-well border-chassis-700 text-ink-muted hover:text-ink-primary"
                  }`}
                >
                  KILL
                </button>
              </div>
            </div>
          ))}

          {/* Bipolar LPF/HPF Color Filter */}
          <div className="w-full pt-1 border-t border-chassis-700/80 flex items-center justify-center gap-1 shrink-0">
            <StudioKnob
              value={ch.filter}
              min={-1}
              max={1}
              step={0.02}
              defaultValue={0}
              bipolarCenter={0}
              size={24}
              accentColor={ch.filter >= 0 ? "#F59E0B" : "#38BDF8"}
              label={`Filter Bipolar Deck ${deck} (LPF / HPF)`}
              onChange={(v) => onUpdateChannel(deck, { filter: v })}
            />
            <span className="text-[7.5px] font-mono tabular-nums text-ink-muted leading-tight w-10 truncate">
              {Math.abs(ch.filter) < 0.03
                ? "FILTER"
                : ch.filter < 0
                  ? `LP ${Math.round(-ch.filter * 100)}%`
                  : `HP ${Math.round(ch.filter * 100)}%`}
            </span>
          </div>

          {/* Adaptive Channel Level Fader + Stereo VU */}
          <div className="flex-1 min-h-[76px] w-full flex items-stretch justify-center gap-1 pt-0.5">
            <StudioFader
              value={ch.gainDb}
              min={-60}
              max={6}
              step={0.5}
              defaultValue={0}
              unityValue={0}
              orientation="vertical"
              label={`Volume Deck ${deck}`}
              accentColor={accent}
              className="h-full min-h-[76px]"
              onChange={(v) => onUpdateChannel(deck, { gainDb: v })}
            />
            <DjMiniVuCanvas source={deck} />
          </div>
          <span className="text-[8px] font-mono tabular-nums text-ink-muted leading-none shrink-0">
            {formatDb(ch.gainDb)}
          </span>
        </div>
      );
    };

    const physicalRenders = renderDevices.filter((d) => !d.isVirtual);

    return (
      <section className="w-[264px] xl:w-[288px] shrink-0 h-full min-h-0 rounded-[4px] bg-chassis-900 border border-chassis-700 flex flex-col overflow-hidden">
        {/* Mixer Center Header */}
        <div className="shrink-0 px-2 py-1 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between">
          <div className="flex items-center gap-1.5">
            <Sliders className="w-3 h-3 text-signal-amber" />
            <span className="text-[9.5px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
              BATTLE MIXER
            </span>
          </div>
          <span className="text-[8.5px] font-mono text-ink-muted">
            PURE RUST DSP
          </span>
        </div>

        {/* Flexible Upper Bay: Dual Channel Strips + Compact 2-Row FX Rack */}
        <div className="p-1.5 flex-1 min-h-0 flex flex-col gap-1.5 overflow-y-auto">
          {/* Dual Channel Strips (EQ + Filter + Adaptive Faders) */}
          <div className="flex-1 min-h-0 flex gap-1.5">
            {renderEqColumn("A", channelA, "#38BDF8")}
            {renderEqColumn("B", channelB, "#F59E0B")}
          </div>

          {/* Compact 2-Row Pure Rust FX Rack */}
          <div className="shrink-0 rounded-[3px] bg-chassis-950 border border-chassis-700 p-1.5 space-y-1">
            {/* Row 1: FX Types + Target Bus */}
            <div className="flex items-center gap-1">
              <Sparkles className="w-2.5 h-2.5 text-signal-amber shrink-0" />
              <div className="flex-1 grid grid-cols-4 gap-0.5">
                {FX_TYPES.map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => onUpdateFx({ fxType: t.id })}
                    className={`py-0.5 rounded-[2px] border text-[8px] font-mono font-semibold ${
                      fx.fxType === t.id
                        ? "bg-signal-blue/20 border-signal-blue text-signal-blue"
                        : "bg-well border-chassis-700 text-ink-muted hover:text-ink-primary"
                    }`}
                  >
                    {t.label}
                  </button>
                ))}
              </div>
              <div className="flex items-center gap-0.5 shrink-0">
                {FX_TARGETS.map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => onUpdateFx({ target: t.id })}
                    className={`px-1 py-0.5 rounded-[2px] border text-[8px] font-mono font-semibold ${
                      fx.target === t.id
                        ? "bg-chassis-800 border-signal-amber text-signal-amber"
                        : "bg-well border-chassis-700 text-ink-muted hover:text-ink-primary"
                    }`}
                  >
                    {t.label}
                  </button>
                ))}
              </div>
            </div>

            {/* Row 2: Dry/Wet Knob + Beat Division + Power Toggle */}
            <div className="flex items-center justify-between gap-1.5">
              <div className="flex items-center gap-1">
                <StudioKnob
                  value={fx.dryWet}
                  min={0}
                  max={1}
                  step={0.02}
                  defaultValue={0.35}
                  bipolarCenter={0}
                  size={22}
                  accentColor="#F59E0B"
                  label="FX Dry/Wet"
                  onChange={(v) => onUpdateFx({ dryWet: v })}
                />
                <span className="text-[8.5px] font-mono tabular-nums text-ink-primary w-7">
                  {Math.round(fx.dryWet * 100)}%
                </span>
              </div>

              <div className="flex items-center gap-0.5">
                {FX_DIVS.map((d) => (
                  <button
                    key={d.label}
                    type="button"
                    onClick={() => onUpdateFx({ beatDivision: d.value })}
                    className={`px-1 py-0.5 rounded-[2px] border text-[8px] font-mono tabular-nums ${
                      Math.abs(fx.beatDivision - d.value) < 0.01
                        ? "bg-chassis-800 border-chassis-500 text-ink-primary"
                        : "bg-well border-chassis-700 text-ink-muted"
                    }`}
                  >
                    {d.label}
                  </button>
                ))}
              </div>

              <button
                type="button"
                aria-pressed={fx.enabled}
                onClick={() => onUpdateFx({ enabled: !fx.enabled })}
                className={`px-2 py-0.5 rounded-[2px] border text-[8.5px] font-mono font-bold ${
                  fx.enabled
                    ? "bg-signal-amber text-chassis-950 border-signal-amber"
                    : "bg-chassis-800 border-chassis-600 text-ink-secondary hover:text-ink-primary"
                }`}
              >
                {fx.enabled ? "ON" : "OFF"}
              </button>
            </div>
          </div>
        </div>

        {/* Pinned Bottom Bay: CUE FONE + Crossfader (NEVER clipped or pushed off-screen) */}
        <div className="shrink-0 px-1.5 pb-1.5 pt-1 border-t border-chassis-700/70 bg-chassis-900 flex flex-col gap-1.5">
          {/* Isolated DJ Phone Monitor Bus (`dj_phone_bus`) */}
          <div className="shrink-0 rounded-[3px] bg-chassis-950 border border-chassis-700 px-1.5 py-1 space-y-1">
            <div className="flex items-center justify-between leading-none">
              <span className="flex items-center gap-1 text-[8.5px] font-mono uppercase tracking-[0.06em] text-signal-blue font-semibold">
                <Headphones className="w-2.5 h-2.5" />
                CUE FONE (DJ)
              </span>
              <span className="text-[7.5px] font-mono text-signal-green">
                ISOLADO B1/B2
              </span>
            </div>

            <div className="flex items-center gap-1.5">
              <select
                value={cueDeviceId ?? "a1"}
                onChange={(e) =>
                  onChangeCueDevice(
                    e.target.value === "a1" ? null : e.target.value
                  )
                }
                aria-label="Saída de pré-escuta CUE no fone"
                className="flex-1 min-w-0 h-5 px-1 rounded-[2px] bg-well border border-chassis-700 text-[9px] text-ink-primary focus:outline-none focus:border-signal-amber truncate cursor-pointer"
              >
                <option value="a1" className="bg-chassis-900">
                  Fone A1 (Isolado)
                </option>
                {physicalRenders.map((d) => (
                  <option key={d.id} value={d.id} className="bg-chassis-900">
                    {d.name}
                  </option>
                ))}
              </select>

              <div className="flex items-center gap-0.5 shrink-0">
                <StudioKnob
                  value={cueMix}
                  min={0}
                  max={1}
                  step={0.05}
                  defaultValue={0}
                  bipolarCenter={0.5}
                  size={20}
                  accentColor="#F59E0B"
                  label="Cue / Master Mix"
                  onChange={(v) => onChangeCueMix(v, cueVolume, false)}
                  onCommit={(v) => onChangeCueMix(v, cueVolume, true)}
                />
                <span className="text-[7.5px] font-mono text-ink-muted">MIX</span>
              </div>

              <div className="flex items-center gap-0.5 shrink-0">
                <StudioKnob
                  value={cueVolume}
                  min={0}
                  max={1.5}
                  step={0.05}
                  defaultValue={0.85}
                  bipolarCenter={0}
                  size={20}
                  accentColor="#22C55E"
                  label="Volume Fone CUE"
                  onChange={(v) => onChangeCueMix(cueMix, v, false)}
                  onCommit={(v) => onChangeCueMix(cueMix, v, true)}
                />
                <span className="text-[7.5px] font-mono text-ink-muted">VOL</span>
              </div>
            </div>
          </div>

          {/* Crossfader Bay */}
          <div className="shrink-0 rounded-[3px] bg-chassis-950 border border-chassis-700 px-1.5 py-1 space-y-0.5">
            <div className="flex items-center justify-between text-[8px] font-mono">
              <button
                type="button"
                onClick={() => onChangeCrossfader(-1)}
                className="text-signal-blue font-bold hover:underline"
              >
                &lt; A
              </button>

              <div className="flex items-center bg-well border border-chassis-700 rounded-[2px] p-px">
                <button
                  type="button"
                  onClick={() => onChangeCurve("smooth")}
                  className={`px-1.5 py-px rounded-[1px] text-[7.5px] font-mono ${
                    crossfaderCurve === "smooth"
                      ? "bg-chassis-800 text-ink-primary font-semibold"
                      : "text-ink-muted"
                  }`}
                >
                  SMOOTH
                </button>
                <button
                  type="button"
                  onClick={() => onChangeCurve("scratchCut")}
                  className={`px-1.5 py-px rounded-[1px] text-[7.5px] font-mono ${
                    crossfaderCurve === "scratchCut"
                      ? "bg-signal-amber text-chassis-950 font-bold"
                      : "text-ink-muted"
                  }`}
                >
                  CUT 5%
                </button>
              </div>

              <button
                type="button"
                onClick={() => onChangeCrossfader(1)}
                className="text-signal-amber font-bold hover:underline"
              >
                B &gt;
              </button>
            </div>

            <StudioFader
              value={crossfader}
              min={-1}
              max={1}
              step={0.01}
              defaultValue={0}
              unityValue={0}
              orientation="horizontal"
              label="Crossfader Deck A / Deck B"
              accentColor={
                crossfader < -0.05
                  ? "#38BDF8"
                  : crossfader > 0.05
                    ? "#F59E0B"
                    : "#9BA3B4"
              }
              onChange={onChangeCrossfader}
            />
          </div>
        </div>
      </section>
    );
  }
);
DjCenterMixer.displayName = "DjCenterMixer";
