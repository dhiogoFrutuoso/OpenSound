import React, { useEffect, useRef } from "react";
import { RotateCcw, Shield, SlidersHorizontal } from "lucide-react";
import { getStripMeter } from "../../lib/mixerMeters";
import { formatDb } from "../../lib/tauri";
import type {
  MasterBusConfig,
  StripConfig,
  UpdateMasterParamsPayload,
  UpdateStripParamsPayload,
} from "../../types";
import { StudioKnob } from "../studio/StudioKnob";

interface DspInspectorRackProps {
  selectedStrip: StripConfig | null;
  selectedMaster: MasterBusConfig | null;
  onUpdateStrip: (payload: UpdateStripParamsPayload, persist: boolean) => void;
  onUpdateMaster: (payload: UpdateMasterParamsPayload, persist: boolean) => void;
}

/**
 * Hardware DSP Rack Inspector displaying real-time controls for the selected channel:
 * - Input Strip: Noise Gate (threshold/attack/release + live LED), Compressor (threshold/ratio/makeup + live GR),
 *   and 3-Band Biquad EQ (Low 120 Hz, Mid 1 kHz, High 6 kHz).
 * - Master Bus: 3-Band Biquad EQ + tanh Soft Limiter status.
 */
export const DspInspectorRack: React.FC<DspInspectorRackProps> = ({
  selectedStrip,
  selectedMaster,
  onUpdateStrip,
  onUpdateMaster,
}) => {
  const gateLedRef = useRef<HTMLSpanElement | null>(null);
  const grTextRef = useRef<HTMLSpanElement | null>(null);

  // Update Gate LED and Compressor GR readout via rAF with zero React re-renders
  useEffect(() => {
    if (!selectedStrip) return;
    let rafId = 0;
    const stripId = selectedStrip.id;

    const tick = () => {
      const m = getStripMeter(stripId);
      if (gateLedRef.current) {
        const open = m ? m.gateOpen : true;
        gateLedRef.current.style.backgroundColor = open ? "#22C55E" : "#DC2626";
      }
      if (grTextRef.current) {
        const gr = m ? m.gainReductionDb : 0;
        grTextRef.current.textContent =
          gr > 0.1 ? `-${gr.toFixed(1)} dB` : "0.0 dB";
      }
      rafId = window.requestAnimationFrame(tick);
    };

    rafId = window.requestAnimationFrame(tick);
    return () => {
      if (rafId !== 0) window.cancelAnimationFrame(rafId);
    };
  }, [selectedStrip?.id]);

  if (!selectedStrip && !selectedMaster) {
    return null;
  }

  if (selectedMaster) {
    const eq = selectedMaster.eq;
    return (
      <section className="shrink-0 mx-3 mb-2.5 rounded-[3px] bg-chassis-900 border border-chassis-700 px-3 py-2">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <SlidersHorizontal className="w-3.5 h-3.5 text-signal-amber" />
            <span className="text-[10.5px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
              DSP MASTER · {selectedMaster.id} ({selectedMaster.label})
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-4">
            {/* Master 3-Band EQ */}
            <div className="flex items-center gap-3 px-2.5 py-1.5 rounded-[2px] bg-well border border-chassis-700">
              <div className="flex flex-col gap-1 pr-2 border-r border-chassis-700">
                <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-muted">
                  EQ 3-BANDAS
                </span>
                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() =>
                      onUpdateMaster(
                        {
                          id: selectedMaster.id,
                          eq: { ...eq, enabled: !eq.enabled },
                        },
                        true
                      )
                    }
                    className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-semibold ${
                      eq.enabled
                        ? "bg-signal-blue/20 border-signal-blue text-signal-blue"
                        : "bg-chassis-900 border-chassis-700 text-ink-muted"
                    }`}
                  >
                    {eq.enabled ? "ON" : "BYP"}
                  </button>
                  <button
                    type="button"
                    title="Resetar EQ para 0 dB"
                    onClick={() =>
                      onUpdateMaster(
                        {
                          id: selectedMaster.id,
                          eq: { ...eq, lowDb: 0, midDb: 0, highDb: 0 },
                        },
                        true
                      )
                    }
                    className="p-0.5 rounded-[2px] bg-chassis-800 border border-chassis-700 text-ink-muted hover:text-ink-primary"
                  >
                    <RotateCcw className="w-2.5 h-2.5" />
                  </button>
                </div>
              </div>

              {(
                [
                  { key: "lowDb", label: "LOW", sub: "120 Hz", val: eq.lowDb },
                  { key: "midDb", label: "MID", sub: "1.0 kHz", val: eq.midDb },
                  { key: "highDb", label: "HIGH", sub: "6.0 kHz", val: eq.highDb },
                ] as const
              ).map((band) => (
                <div key={band.key} className="flex items-center gap-1.5">
                  <StudioKnob
                    value={band.val}
                    min={-12}
                    max={12}
                    step={0.5}
                    defaultValue={0}
                    bipolarCenter={0}
                    size={34}
                    label={`${selectedMaster.id} EQ ${band.label}`}
                    accentColor="#38BDF8"
                    onChange={(v) =>
                      onUpdateMaster(
                        { id: selectedMaster.id, eq: { ...eq, [band.key]: v } },
                        false
                      )
                    }
                    onCommit={(v) =>
                      onUpdateMaster(
                        { id: selectedMaster.id, eq: { ...eq, [band.key]: v } },
                        true
                      )
                    }
                  />
                  <div className="leading-tight w-12">
                    <div className="text-[9px] font-mono text-ink-secondary">
                      {band.label}
                    </div>
                    <div className="text-[10px] font-mono tabular-nums text-ink-primary">
                      {formatDb(band.val)}
                    </div>
                    <div className="text-[8px] font-mono text-ink-muted">
                      {band.sub}
                    </div>
                  </div>
                </div>
              ))}
            </div>

            {/* Soft Limiter Info */}
            <div className="flex items-center gap-2 px-2.5 py-1.5 rounded-[2px] bg-well border border-chassis-700">
              <Shield className="w-3.5 h-3.5 text-signal-green shrink-0" />
              <div className="leading-tight">
                <div className="text-[9.5px] font-mono font-semibold text-signal-green">
                  SOFT LIMITER (TANH)
                </div>
                <div className="text-[9px] font-mono text-ink-muted">
                  Knee -1.1 dBFS · Teto -0.1 dBFS
                </div>
              </div>
            </div>
          </div>
        </div>
      </section>
    );
  }

  // Selected Input Strip DSP Rack (Noise Gate + Compressor + 3-Band EQ)
  const strip = selectedStrip!;
  const { gate, compressor, eq } = strip;

  return (
    <section className="shrink-0 mx-3 mb-2.5 rounded-[3px] bg-chassis-900 border border-chassis-700 px-3 py-2">
      <div className="flex items-center justify-between gap-2 mb-2">
        <div className="flex items-center gap-2">
          <SlidersHorizontal className="w-3.5 h-3.5 text-signal-amber" />
          <span className="text-[10.5px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
            CADEIA DSP · {strip.label} ({strip.id.toUpperCase()})
          </span>
          <span className="text-[9.5px] font-mono text-ink-muted hidden sm:inline">
            Gate → Compressor → EQ 3-Bandas → Fader
          </span>
        </div>

        <span className="text-[9.5px] font-mono text-ink-muted">
          Duplo clique em qualquer knob reseta · Shift = ajuste fino
        </span>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-3 gap-2">
        {/* Module 1: Noise Gate */}
        <div className="rounded-[2px] bg-well border border-chassis-700 px-2.5 py-1.5 flex items-center justify-between gap-2">
          <div className="flex flex-col gap-1 pr-2 border-r border-chassis-700 min-w-[74px]">
            <div className="flex items-center gap-1.5">
              <span
                ref={gateLedRef}
                className="w-1.5 h-1.5 rounded-full bg-signal-green shrink-0"
                title="Estado do Gate (Verde = Aberto / Vermelho = Fechado)"
              />
              <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-secondary font-semibold">
                GATE
              </span>
            </div>
            <button
              type="button"
              onClick={() =>
                onUpdateStrip(
                  { id: strip.id, gate: { ...gate, enabled: !gate.enabled } },
                  true
                )
              }
              className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-semibold ${
                gate.enabled
                  ? "bg-signal-green/20 border-signal-green text-signal-green"
                  : "bg-chassis-900 border-chassis-700 text-ink-muted"
              }`}
            >
              {gate.enabled ? "ATIVO" : "OFF"}
            </button>
          </div>

          <div className="flex items-center gap-2.5 flex-1 justify-around">
            <div className="flex items-center gap-1.5">
              <StudioKnob
                value={gate.thresholdDb}
                min={-80}
                max={0}
                step={1}
                defaultValue={-45}
                bipolarCenter={-80}
                size={32}
                label="Noise Gate Threshold"
                accentColor="#22C55E"
                onChange={(v) =>
                  onUpdateStrip(
                    { id: strip.id, gate: { ...gate, thresholdDb: v } },
                    false
                  )
                }
                onCommit={(v) =>
                  onUpdateStrip(
                    { id: strip.id, gate: { ...gate, thresholdDb: v } },
                    true
                  )
                }
              />
              <div className="leading-tight">
                <div className="text-[8.5px] font-mono text-ink-muted">
                  THRESH
                </div>
                <div className="text-[10px] font-mono tabular-nums text-ink-primary">
                  {gate.thresholdDb.toFixed(0)} dB
                </div>
              </div>
            </div>

            <div className="flex items-center gap-1.5">
              <StudioKnob
                value={gate.attackMs}
                min={1}
                max={100}
                step={1}
                defaultValue={5}
                bipolarCenter={1}
                size={32}
                label="Noise Gate Attack"
                accentColor="#22C55E"
                onChange={(v) =>
                  onUpdateStrip(
                    { id: strip.id, gate: { ...gate, attackMs: v } },
                    false
                  )
                }
                onCommit={(v) =>
                  onUpdateStrip(
                    { id: strip.id, gate: { ...gate, attackMs: v } },
                    true
                  )
                }
              />
              <div className="leading-tight">
                <div className="text-[8.5px] font-mono text-ink-muted">ATK</div>
                <div className="text-[10px] font-mono tabular-nums text-ink-primary">
                  {gate.attackMs.toFixed(0)} ms
                </div>
              </div>
            </div>

            <div className="flex items-center gap-1.5">
              <StudioKnob
                value={gate.releaseMs}
                min={10}
                max={500}
                step={5}
                defaultValue={80}
                bipolarCenter={10}
                size={32}
                label="Noise Gate Release"
                accentColor="#22C55E"
                onChange={(v) =>
                  onUpdateStrip(
                    { id: strip.id, gate: { ...gate, releaseMs: v } },
                    false
                  )
                }
                onCommit={(v) =>
                  onUpdateStrip(
                    { id: strip.id, gate: { ...gate, releaseMs: v } },
                    true
                  )
                }
              />
              <div className="leading-tight">
                <div className="text-[8.5px] font-mono text-ink-muted">REL</div>
                <div className="text-[10px] font-mono tabular-nums text-ink-primary">
                  {gate.releaseMs.toFixed(0)} ms
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Module 2: Compressor */}
        <div className="rounded-[2px] bg-well border border-chassis-700 px-2.5 py-1.5 flex items-center justify-between gap-2">
          <div className="flex flex-col gap-1 pr-2 border-r border-chassis-700 min-w-[78px]">
            <div className="flex items-center justify-between gap-1">
              <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-secondary font-semibold">
                COMP
              </span>
              <span
                ref={grTextRef}
                className="text-[8.5px] font-mono tabular-nums text-signal-amber"
                title="Redução de ganho (GR)"
              >
                0.0 dB
              </span>
            </div>
            <button
              type="button"
              onClick={() =>
                onUpdateStrip(
                  {
                    id: strip.id,
                    compressor: { ...compressor, enabled: !compressor.enabled },
                  },
                  true
                )
              }
              className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-semibold ${
                compressor.enabled
                  ? "bg-signal-amber/20 border-signal-amber text-signal-amber"
                  : "bg-chassis-900 border-chassis-700 text-ink-muted"
              }`}
            >
              {compressor.enabled ? "ATIVO" : "OFF"}
            </button>
          </div>

          <div className="flex items-center gap-2.5 flex-1 justify-around">
            <div className="flex items-center gap-1.5">
              <StudioKnob
                value={compressor.thresholdDb}
                min={-48}
                max={0}
                step={1}
                defaultValue={-18}
                bipolarCenter={-48}
                size={32}
                label="Compressor Threshold"
                accentColor="#F59E0B"
                onChange={(v) =>
                  onUpdateStrip(
                    {
                      id: strip.id,
                      compressor: { ...compressor, thresholdDb: v },
                    },
                    false
                  )
                }
                onCommit={(v) =>
                  onUpdateStrip(
                    {
                      id: strip.id,
                      compressor: { ...compressor, thresholdDb: v },
                    },
                    true
                  )
                }
              />
              <div className="leading-tight">
                <div className="text-[8.5px] font-mono text-ink-muted">
                  THRESH
                </div>
                <div className="text-[10px] font-mono tabular-nums text-ink-primary">
                  {compressor.thresholdDb.toFixed(0)} dB
                </div>
              </div>
            </div>

            <div className="flex items-center gap-1.5">
              <StudioKnob
                value={compressor.ratio}
                min={1}
                max={12}
                step={0.5}
                defaultValue={3}
                bipolarCenter={1}
                size={32}
                label="Compressor Ratio"
                accentColor="#F59E0B"
                onChange={(v) =>
                  onUpdateStrip(
                    { id: strip.id, compressor: { ...compressor, ratio: v } },
                    false
                  )
                }
                onCommit={(v) =>
                  onUpdateStrip(
                    { id: strip.id, compressor: { ...compressor, ratio: v } },
                    true
                  )
                }
              />
              <div className="leading-tight">
                <div className="text-[8.5px] font-mono text-ink-muted">
                  RATIO
                </div>
                <div className="text-[10px] font-mono tabular-nums text-ink-primary">
                  {compressor.ratio.toFixed(1)}:1
                </div>
              </div>
            </div>

            <div className="flex items-center gap-1.5">
              <StudioKnob
                value={compressor.makeupDb}
                min={0}
                max={18}
                step={0.5}
                defaultValue={0}
                bipolarCenter={0}
                size={32}
                label="Compressor Makeup Gain"
                accentColor="#F59E0B"
                onChange={(v) =>
                  onUpdateStrip(
                    {
                      id: strip.id,
                      compressor: { ...compressor, makeupDb: v },
                    },
                    false
                  )
                }
                onCommit={(v) =>
                  onUpdateStrip(
                    {
                      id: strip.id,
                      compressor: { ...compressor, makeupDb: v },
                    },
                    true
                  )
                }
              />
              <div className="leading-tight">
                <div className="text-[8.5px] font-mono text-ink-muted">
                  MAKEUP
                </div>
                <div className="text-[10px] font-mono tabular-nums text-ink-primary">
                  +{compressor.makeupDb.toFixed(1)} dB
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Module 3: 3-Band Biquad EQ */}
        <div className="rounded-[2px] bg-well border border-chassis-700 px-2.5 py-1.5 flex items-center justify-between gap-2">
          <div className="flex flex-col gap-1 pr-2 border-r border-chassis-700 min-w-[68px]">
            <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-secondary font-semibold">
              3-EQ
            </span>
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() =>
                  onUpdateStrip(
                    { id: strip.id, eq: { ...eq, enabled: !eq.enabled } },
                    true
                  )
                }
                className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-semibold ${
                  eq.enabled
                    ? "bg-signal-blue/20 border-signal-blue text-signal-blue"
                    : "bg-chassis-900 border-chassis-700 text-ink-muted"
                }`}
              >
                {eq.enabled ? "ON" : "BYP"}
              </button>
              <button
                type="button"
                title="Resetar EQ para 0 dB"
                onClick={() =>
                  onUpdateStrip(
                    {
                      id: strip.id,
                      eq: { ...eq, lowDb: 0, midDb: 0, highDb: 0 },
                    },
                    true
                  )
                }
                className="p-0.5 rounded-[2px] bg-chassis-800 border border-chassis-700 text-ink-muted hover:text-ink-primary"
              >
                <RotateCcw className="w-2.5 h-2.5" />
              </button>
            </div>
          </div>

          <div className="flex items-center gap-2 flex-1 justify-around">
            {(
              [
                { key: "lowDb", label: "LOW", val: eq.lowDb },
                { key: "midDb", label: "MID", val: eq.midDb },
                { key: "highDb", label: "HIGH", val: eq.highDb },
              ] as const
            ).map((band) => (
              <div key={band.key} className="flex items-center gap-1">
                <StudioKnob
                  value={band.val}
                  min={-12}
                  max={12}
                  step={0.5}
                  defaultValue={0}
                  bipolarCenter={0}
                  size={32}
                  label={`${strip.label} EQ ${band.label}`}
                  accentColor="#38BDF8"
                  onChange={(v) =>
                    onUpdateStrip(
                      { id: strip.id, eq: { ...eq, [band.key]: v } },
                      false
                    )
                  }
                  onCommit={(v) =>
                    onUpdateStrip(
                      { id: strip.id, eq: { ...eq, [band.key]: v } },
                      true
                    )
                  }
                />
                <div className="leading-tight w-11">
                  <div className="text-[8.5px] font-mono text-ink-muted">
                    {band.label}
                  </div>
                  <div className="text-[10px] font-mono tabular-nums text-ink-primary">
                    {formatDb(band.val)}
                  </div>
                </div>
              </div>
            ))}
          </div>
        </div>
      </div>
    </section>
  );
};
