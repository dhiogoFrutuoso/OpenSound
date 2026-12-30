import React from "react";
import { AppWindow, Mic, Radio, SlidersHorizontal, X } from "lucide-react";
import { formatDb } from "../../lib/tauri";
import type {
  AudioAppSession,
  MixerDeviceInfo,
  RoutingMatrix,
  StripConfig,
  UpdateStripParamsPayload,
} from "../../types";
import { StudioFader } from "../studio/StudioFader";
import { VerticalVuMeter } from "../studio/VerticalVuMeter";

interface MixerChannelStripProps {
  strip: StripConfig;
  captureDevices: MixerDeviceInfo[];
  audioSessions: AudioAppSession[];
  canRemove: boolean;
  isSelected: boolean;
  anySoloActive: boolean;
  apoB1AutoExcluded?: boolean;
  onSelect: () => void;
  onUpdate: (payload: UpdateStripParamsPayload, persist: boolean) => void;
  onSelectHardwareDevice: (
    deviceId: string | null,
    deviceName: string | null
  ) => void;
  onSelectAppProcess: (pid: number | null, appName: string | null) => void;
  onRemove?: () => void;
}

const ROUTING_BUSES: Array<{
  key: keyof RoutingMatrix;
  label: string;
  isVirtual: boolean;
}> = [
  { key: "a1", label: "A1", isVirtual: false },
  { key: "a2", label: "A2", isVirtual: false },
  { key: "a3", label: "A3", isVirtual: false },
  { key: "b1", label: "B1", isVirtual: true },
  { key: "b2", label: "B2", isVirtual: true },
];

export const MixerChannelStrip: React.FC<MixerChannelStripProps> = React.memo(
  ({
    strip,
    captureDevices,
    audioSessions,
    canRemove,
    isSelected,
    anySoloActive,
    apoB1AutoExcluded = false,
    onSelect,
    onUpdate,
    onSelectHardwareDevice,
    onSelectAppProcess,
    onRemove,
  }) => {
    const isSilencedBySolo = anySoloActive && !strip.solo;
    const accentColor =
      strip.kind === "hardware"
        ? "#F59E0B"
        : strip.kind === "app"
          ? "#38BDF8"
          : "#22C55E";

    const shortTag =
      strip.kind === "hardware"
        ? strip.id.toUpperCase().replace("-", "")
        : strip.kind === "app"
          ? strip.id.toUpperCase().replace("-", "")
          : "INT";

    const eqModified =
      strip.eq.enabled &&
      (Math.abs(strip.eq.lowDb) > 0.05 ||
        Math.abs(strip.eq.midDb) > 0.05 ||
        Math.abs(strip.eq.highDb) > 0.05);

    const toggleBus = (key: keyof RoutingMatrix) => {
      onUpdate(
        {
          id: strip.id,
          routing: {
            ...strip.routing,
            [key]: !strip.routing[key],
          },
        },
        true
      );
    };

    const handleHardwareChange = (val: string) => {
      if (!val) {
        onSelectHardwareDevice(null, null);
        return;
      }
      if (val === "default") {
        onSelectHardwareDevice("default", "Entrada Padrão do Windows");
        return;
      }
      const found = captureDevices.find((d) => d.id === val);
      onSelectHardwareDevice(val, found?.name ?? null);
    };

    const handleAppChange = (val: string) => {
      if (!val) {
        onSelectAppProcess(null, null);
        return;
      }
      const pid = Number.parseInt(val, 10);
      if (!Number.isFinite(pid) || pid <= 0) return;
      const found = audioSessions.find((s) => s.pid === pid);
      onSelectAppProcess(pid, found?.processName ?? `PID ${pid}`);
    };

    const currentAppStillListed =
      strip.appPid !== null &&
      audioSessions.some((s) => s.pid === strip.appPid);

    return (
      <div
        onClick={onSelect}
        className={`flex-1 min-w-[112px] max-w-[168px] flex flex-col rounded-[3px] bg-chassis-900 border transition-colors duration-75 ${
          isSelected
            ? "border-signal-amber/70 bg-chassis-850"
            : "border-chassis-700"
        }`}
      >
        {/* Top Hardware Color Strip */}
        <div
          className="h-[2px] w-full rounded-t-[2px]"
          style={{ backgroundColor: accentColor }}
        />

        {/* Header & Source Picker */}
        <div className="p-1.5 border-b border-chassis-700 space-y-1">
          <div className="flex items-center justify-between gap-1">
            <div className="flex items-center gap-1 min-w-0">
              {strip.kind === "hardware" && (
                <Mic className="w-3 h-3 text-signal-amber shrink-0" />
              )}
              {strip.kind === "app" && (
                <AppWindow className="w-3 h-3 text-signal-blue shrink-0" />
              )}
              {strip.kind === "internal" && (
                <Radio className="w-3 h-3 text-signal-green shrink-0" />
              )}
              <span className="text-[10.5px] font-semibold text-ink-primary truncate">
                {strip.label}
              </span>
            </div>

            <div className="flex items-center gap-0.5 shrink-0">
              <span className="text-[8.5px] font-mono uppercase px-1 py-px bg-well border border-chassis-700 rounded-[2px] text-ink-muted">
                {shortTag}
              </span>
              {canRemove && onRemove && (
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onRemove();
                  }}
                  title="Remover strip de aplicativo"
                  className="w-4 h-4 rounded-[2px] flex items-center justify-center text-ink-muted hover:text-signal-red hover:bg-well"
                >
                  <X className="w-2.5 h-2.5" />
                </button>
              )}
            </div>
          </div>

          {/* Source Selector */}
          {strip.kind === "hardware" && (
            <select
              value={strip.deviceId ?? ""}
              onClick={(e) => e.stopPropagation()}
              onChange={(e) => handleHardwareChange(e.target.value)}
              aria-label={`Entrada WASAPI para ${strip.label}`}
              className="w-full h-6 px-1 rounded-[2px] bg-well border border-chassis-700 text-[10px] text-ink-primary focus:outline-none focus:border-signal-amber truncate cursor-pointer"
            >
              <option value="" className="bg-chassis-900 text-ink-muted">
                -- Sem entrada --
              </option>
              <option value="default" className="bg-chassis-900">
                Microfone Padrão (Win)
              </option>
              {captureDevices.map((dev) => (
                <option key={dev.id} value={dev.id} className="bg-chassis-900">
                  {dev.isDefault ? `${dev.name} (Padrão)` : dev.name}
                </option>
              ))}
            </select>
          )}

          {strip.kind === "app" && (
            <select
              value={strip.appPid !== null ? String(strip.appPid) : ""}
              onClick={(e) => e.stopPropagation()}
              onChange={(e) => handleAppChange(e.target.value)}
              aria-label={`Aplicativo WASAPI Process Loopback para ${strip.label}`}
              className="w-full h-6 px-1 rounded-[2px] bg-well border border-chassis-700 text-[10px] text-ink-primary focus:outline-none focus:border-signal-blue truncate cursor-pointer"
            >
              <option value="" className="bg-chassis-900 text-ink-muted">
                -- Selecionar App --
              </option>
              {strip.appPid !== null && !currentAppStillListed && (
                <option
                  value={String(strip.appPid)}
                  className="bg-chassis-900 text-ink-secondary"
                >
                  {strip.appName ?? "App"} (PID {strip.appPid})
                </option>
              )}
              {audioSessions.map((sess) => (
                <option
                  key={sess.pid}
                  value={String(sess.pid)}
                  className="bg-chassis-900"
                >
                  {sess.isActive ? "● " : ""}
                  {sess.processName} (PID {sess.pid})
                </option>
              ))}
            </select>
          )}

          {strip.kind === "internal" && (
            <div className="h-6 px-1.5 rounded-[2px] bg-well border border-chassis-700/80 flex items-center justify-between text-[9px] font-mono text-signal-green">
              <span className="truncate">VOICEPAD + DJ</span>
              <span className="text-ink-muted shrink-0">48k</span>
            </div>
          )}
        </div>

        {/* DSP Quick Strip (Gate / Comp / EQ / Inspect) */}
        <div className="px-1.5 py-1 border-b border-chassis-700 bg-chassis-950/60 flex items-center justify-between gap-0.5">
          <div className="flex items-center gap-0.5">
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onUpdate(
                  {
                    id: strip.id,
                    gate: { ...strip.gate, enabled: !strip.gate.enabled },
                  },
                  true
                );
              }}
              title="Ativar/Desativar Noise Gate"
              className={`px-1 py-0.5 rounded-[2px] border text-[8.5px] font-mono font-semibold transition-colors duration-75 ${
                strip.gate.enabled
                  ? "bg-signal-green/15 border-signal-green/60 text-signal-green"
                  : "bg-well border-chassis-700 text-ink-muted hover:text-ink-secondary"
              }`}
            >
              GT
            </button>
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onUpdate(
                  {
                    id: strip.id,
                    compressor: {
                      ...strip.compressor,
                      enabled: !strip.compressor.enabled,
                    },
                  },
                  true
                );
              }}
              title="Ativar/Desativar Compressor"
              className={`px-1 py-0.5 rounded-[2px] border text-[8.5px] font-mono font-semibold transition-colors duration-75 ${
                strip.compressor.enabled
                  ? "bg-signal-amber/15 border-signal-amber/60 text-signal-amber"
                  : "bg-well border-chassis-700 text-ink-muted hover:text-ink-secondary"
              }`}
            >
              CP
            </button>
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onUpdate(
                  {
                    id: strip.id,
                    eq: { ...strip.eq, enabled: !strip.eq.enabled },
                  },
                  true
                );
              }}
              title="Ativar/Desativar EQ de 3 Bandas"
              className={`px-1 py-0.5 rounded-[2px] border text-[8.5px] font-mono font-semibold transition-colors duration-75 ${
                strip.eq.enabled
                  ? eqModified
                    ? "bg-signal-blue/20 border-signal-blue text-signal-blue"
                    : "bg-chassis-800 border-chassis-600 text-ink-secondary"
                  : "bg-well border-chassis-700 text-ink-muted"
              }`}
            >
              EQ
            </button>
          </div>

          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onSelect();
            }}
            title="Abrir rack DSP deste canal"
            className={`flex items-center gap-0.5 px-1 py-0.5 rounded-[2px] border text-[8.5px] font-mono uppercase transition-colors duration-75 ${
              isSelected
                ? "bg-signal-amber text-chassis-950 border-signal-amber font-semibold"
                : "bg-chassis-800 border-chassis-700 text-ink-secondary hover:text-ink-primary"
            }`}
          >
            <SlidersHorizontal className="w-2.5 h-2.5" />
            <span>DSP</span>
          </button>
        </div>

        {/* Routing Matrix (A1 A2 A3 | B1 B2) */}
        <div className="px-1.5 py-1 border-b border-chassis-700 space-y-1">
          <div className="flex items-center justify-between text-[8px] font-mono uppercase tracking-[0.06em] text-ink-muted">
            <span>ROTAS</span>
            <span>OUT</span>
          </div>
          <div className="grid grid-cols-5 gap-0.5">
            {ROUTING_BUSES.map((bus) => {
              const excludedByApo = bus.key === "b1" && apoB1AutoExcluded;
              const active = strip.routing[bus.key] && !excludedByApo;
              const activeStyle = bus.isVirtual
                ? "bg-signal-amber/20 border-signal-amber text-signal-amber font-semibold"
                : "bg-signal-blue/20 border-signal-blue text-signal-blue font-semibold";
              return (
                <button
                  key={bus.key}
                  type="button"
                  aria-pressed={active}
                  disabled={excludedByApo}
                  onClick={(e) => {
                    e.stopPropagation();
                    toggleBus(bus.key);
                  }}
                  title={
                    excludedByApo
                      ? "B1 desativado automaticamente neste microfone no Modo Soma (APO) para impedir voz duplicada / eco"
                      : `Enviar ${strip.label} para barramento ${bus.label}`
                  }
                  className={`h-5 rounded-[2px] border text-[8.5px] font-mono tabular-nums transition-colors duration-75 ${
                    excludedByApo
                      ? "bg-well border-dashed border-signal-amber/40 text-ink-muted/50 line-through cursor-not-allowed"
                      : active
                        ? activeStyle
                        : "bg-well border-chassis-700 text-ink-muted hover:text-ink-secondary hover:border-chassis-600"
                  }`}
                >
                  {bus.label}
                </button>
              );
            })}
          </div>
          {apoB1AutoExcluded && (
            <p className="text-[7.5px] font-mono text-signal-amber/90 leading-tight truncate">
              B1 auto-off (sem eco APO)
            </p>
          )}
        </div>

        {/* Fader + Scale + Stereo Canvas VU Meter */}
        <div className="flex-1 px-1.5 py-2 flex flex-col items-center justify-between gap-1.5 min-h-[188px]">
          <div className="flex items-center justify-center gap-1.5 w-full">
            {/* Calibrated dB silkscreen scale */}
            <div className="h-36 flex flex-col justify-between items-end text-[8px] font-mono tabular-nums text-ink-muted select-none leading-none py-0.5">
              <span>+12</span>
              <span className="text-ink-secondary">0</span>
              <span>-12</span>
              <span>-24</span>
              <span>-48</span>
              <span>-∞</span>
            </div>

            <div onClick={(e) => e.stopPropagation()}>
              <StudioFader
                value={strip.gainDb}
                min={-60}
                max={12}
                step={0.5}
                defaultValue={0}
                unityValue={0}
                orientation="vertical"
                label={`Ganho ${strip.label}`}
                accentColor={
                  strip.muted || isSilencedBySolo
                    ? "#5B6475"
                    : strip.gainDb > 0.1
                      ? "#EAB308"
                      : accentColor
                }
                onChange={(nextDb) =>
                  onUpdate({ id: strip.id, gainDb: nextDb }, false)
                }
                onCommit={(finalDb) =>
                  onUpdate({ id: strip.id, gainDb: finalDb }, true)
                }
              />
            </div>

            <VerticalVuMeter
              channelId={strip.id}
              kind="strip"
              width={14}
              height={144}
              segments={24}
            />
          </div>

          {/* Numeric Gain Readout */}
          <div
            className={`w-full text-center py-0.5 rounded-[2px] bg-well border border-chassis-700 font-mono tabular-nums text-[10px] ${
              strip.muted || isSilencedBySolo
                ? "text-ink-muted"
                : strip.gainDb > 0.1
                  ? "text-signal-yellow"
                  : "text-ink-primary"
            }`}
          >
            {formatDb(strip.gainDb)}
          </div>
        </div>

        {/* Bottom Channel Switches: MUTE / SOLO / MONO */}
        <div className="p-1.5 pt-0 grid grid-cols-3 gap-0.5">
          <button
            type="button"
            aria-pressed={strip.muted}
            onClick={(e) => {
              e.stopPropagation();
              onUpdate({ id: strip.id, muted: !strip.muted }, true);
            }}
            title="Mute (Silenciar canal)"
            className={`h-6 rounded-[2px] border text-[9px] font-mono font-semibold transition-colors duration-75 ${
              strip.muted
                ? "bg-signal-red border-[#ef4444] text-ink-primary"
                : "bg-chassis-800 border-chassis-700 text-ink-secondary hover:text-ink-primary hover:border-chassis-600"
            }`}
          >
            MUTE
          </button>

          <button
            type="button"
            aria-pressed={strip.solo}
            onClick={(e) => {
              e.stopPropagation();
              onUpdate({ id: strip.id, solo: !strip.solo }, true);
            }}
            title="Solo (Isolar este canal nos barramentos)"
            className={`h-6 rounded-[2px] border text-[9px] font-mono font-semibold transition-colors duration-75 ${
              strip.solo
                ? "bg-signal-yellow border-[#facc15] text-chassis-950"
                : "bg-chassis-800 border-chassis-700 text-ink-secondary hover:text-ink-primary hover:border-chassis-600"
            }`}
          >
            SOLO
          </button>

          <button
            type="button"
            aria-pressed={strip.mono}
            onClick={(e) => {
              e.stopPropagation();
              onUpdate({ id: strip.id, mono: !strip.mono }, true);
            }}
            title="Mono (Soma (L + R) * 0.5)"
            className={`h-6 rounded-[2px] border text-[9px] font-mono font-semibold transition-colors duration-75 ${
              strip.mono
                ? "bg-signal-blue/20 border-signal-blue text-signal-blue"
                : "bg-chassis-800 border-chassis-700 text-ink-secondary hover:text-ink-primary hover:border-chassis-600"
            }`}
          >
            MONO
          </button>
        </div>
      </div>
    );
  }
);
MixerChannelStrip.displayName = "MixerChannelStrip";
