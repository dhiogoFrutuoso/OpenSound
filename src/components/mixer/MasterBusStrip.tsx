import React from "react";
import { Cable, Shield, SlidersHorizontal, Speaker } from "lucide-react";
import { formatDb } from "../../lib/tauri";
import type {
  MasterBusConfig,
  MixerDeviceInfo,
  UpdateMasterParamsPayload,
} from "../../types";
import { StudioFader } from "../studio/StudioFader";
import { VerticalVuMeter } from "../studio/VerticalVuMeter";

interface MasterBusStripProps {
  master: MasterBusConfig;
  renderDevices: MixerDeviceInfo[];
  isSelected: boolean;
  onSelect: () => void;
  onSelectDevice: (deviceId: string | null) => void;
  onUpdate: (payload: UpdateMasterParamsPayload, persist: boolean) => void;
}

export const MasterBusStrip: React.FC<MasterBusStripProps> = React.memo(
  ({
    master,
    renderDevices,
    isSelected,
    onSelect,
    onSelectDevice,
    onUpdate,
  }) => {
    const accentColor = master.isVirtual ? "#F59E0B" : "#38BDF8";
    const eqModified =
      master.eq.enabled &&
      (Math.abs(master.eq.lowDb) > 0.05 ||
        Math.abs(master.eq.midDb) > 0.05 ||
        Math.abs(master.eq.highDb) > 0.05);

    const orderedDevices = master.isVirtual
      ? [...renderDevices].sort(
          (a, b) => Number(b.isVirtual) - Number(a.isVirtual)
        )
      : renderDevices;

    return (
      <div
        onClick={onSelect}
        className={`w-[146px] shrink-0 flex flex-col rounded-[3px] bg-chassis-950 border transition-colors duration-75 ${
          isSelected
            ? "border-signal-amber/70 bg-chassis-900"
            : "border-chassis-700"
        }`}
      >
        {/* Top Master Accent Rail */}
        <div
          className="h-[2px] w-full rounded-t-[2px]"
          style={{ backgroundColor: accentColor }}
        />

        {/* Bus Header & WASAPI Render Selector */}
        <div className="p-2 border-b border-chassis-700 space-y-1.5">
          <div className="flex items-center justify-between gap-1">
            <div className="flex items-center gap-1.5 min-w-0">
              {master.isVirtual ? (
                <Cable className="w-3 h-3 text-signal-amber shrink-0" />
              ) : (
                <Speaker className="w-3 h-3 text-signal-blue shrink-0" />
              )}
              <span
                className={`text-[11px] font-mono font-bold ${
                  master.isVirtual ? "text-signal-amber" : "text-signal-blue"
                }`}
              >
                {master.id}
              </span>
              <span className="text-[10.5px] text-ink-secondary truncate">
                {master.label}
              </span>
            </div>
          </div>

          <select
            value={master.deviceId ?? (master.id === "A1" ? "default" : "")}
            onClick={(e) => e.stopPropagation()}
            onChange={(e) => {
              const val = e.target.value;
              onSelectDevice(val ? val : null);
            }}
            aria-label={`Dispositivo de saída WASAPI para ${master.id}`}
            className="w-full h-6 px-1.5 rounded-[2px] bg-well border border-chassis-700 text-[10px] text-ink-primary focus:outline-none focus:border-signal-amber truncate cursor-pointer"
          >
            {master.id === "A1" ? (
              <option value="default" className="bg-chassis-900">
                Saída Padrão (Win)
              </option>
            ) : (
              <option value="" className="bg-chassis-900 text-ink-muted">
                -- Desconectado --
              </option>
            )}
            {orderedDevices.map((dev) => (
              <option key={dev.id} value={dev.id} className="bg-chassis-900">
                {dev.isVirtual ? "[CABO] " : ""}
                {dev.isDefault ? `${dev.name} (Padrão)` : dev.name}
              </option>
            ))}
          </select>
        </div>

        {/* Master EQ & Soft Limiter Indicator */}
        <div className="px-2 py-1.5 border-b border-chassis-700 bg-chassis-900/60 flex items-center justify-between gap-1">
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onUpdate(
                  {
                    id: master.id,
                    eq: { ...master.eq, enabled: !master.eq.enabled },
                  },
                  true
                );
              }}
              title={`Ativar/Desativar EQ Master ${master.id}`}
              className={`px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono font-semibold transition-colors duration-75 ${
                master.eq.enabled
                  ? eqModified
                    ? "bg-signal-blue/20 border-signal-blue text-signal-blue"
                    : "bg-chassis-800 border-chassis-600 text-ink-secondary"
                  : "bg-well border-chassis-700 text-ink-muted"
              }`}
            >
              EQ
            </button>

            <span
              title="Soft Limiter (tanh) ativo para prevenção de clipping"
              className="flex items-center gap-0.5 px-1 py-0.5 rounded-[2px] bg-well border border-chassis-700 text-[8.5px] font-mono text-signal-green"
            >
              <Shield className="w-2.5 h-2.5" />
              LIM
            </span>
          </div>

          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onSelect();
            }}
            title={`Abrir EQ Master ${master.id}`}
            className={`flex items-center gap-0.5 px-1.5 py-0.5 rounded-[2px] border text-[9px] font-mono uppercase transition-colors duration-75 ${
              isSelected
                ? "bg-signal-amber text-chassis-950 border-signal-amber font-semibold"
                : "bg-chassis-800 border-chassis-700 text-ink-secondary hover:text-ink-primary"
            }`}
          >
            <SlidersHorizontal className="w-2.5 h-2.5" />
            <span>EQ</span>
          </button>
        </div>

        {/* Fader + Scale + Stereo VU Meter */}
        <div className="flex-1 px-2 py-2.5 flex flex-col items-center justify-between gap-2 min-h-[196px]">
          <div className="flex items-center justify-center gap-2 w-full">
            <div className="h-36 flex flex-col justify-between items-end text-[8.5px] font-mono tabular-nums text-ink-muted select-none leading-none py-0.5">
              <span>+12</span>
              <span className="text-ink-secondary">0</span>
              <span>-12</span>
              <span>-24</span>
              <span>-48</span>
              <span>-∞</span>
            </div>

            <div onClick={(e) => e.stopPropagation()}>
              <StudioFader
                value={master.gainDb}
                min={-60}
                max={12}
                step={0.5}
                defaultValue={0}
                unityValue={0}
                orientation="vertical"
                label={`Master ${master.id}`}
                accentColor={
                  master.muted
                    ? "#5B6475"
                    : master.gainDb > 0.1
                      ? "#EAB308"
                      : accentColor
                }
                onChange={(nextDb) =>
                  onUpdate({ id: master.id, gainDb: nextDb }, false)
                }
                onCommit={(finalDb) =>
                  onUpdate({ id: master.id, gainDb: finalDb }, true)
                }
              />
            </div>

            <VerticalVuMeter
              channelId={master.id}
              kind="master"
              width={16}
              height={144}
              segments={24}
            />
          </div>

          <div
            className={`w-full text-center py-0.5 rounded-[2px] bg-well border border-chassis-700 font-mono tabular-nums text-[10.5px] ${
              master.muted
                ? "text-ink-muted"
                : master.gainDb > 0.1
                  ? "text-signal-yellow"
                  : "text-ink-primary"
            }`}
          >
            {formatDb(master.gainDb)}
          </div>
        </div>

        {/* Bottom Switches: MUTE / MONO */}
        <div className="p-2 pt-0 grid grid-cols-2 gap-1">
          <button
            type="button"
            aria-pressed={master.muted}
            onClick={(e) => {
              e.stopPropagation();
              onUpdate({ id: master.id, muted: !master.muted }, true);
            }}
            className={`h-6 rounded-[2px] border text-[10px] font-mono font-semibold transition-colors duration-75 ${
              master.muted
                ? "bg-signal-red border-[#ef4444] text-ink-primary"
                : "bg-chassis-800 border-chassis-700 text-ink-secondary hover:text-ink-primary hover:border-chassis-600"
            }`}
          >
            MUTE
          </button>

          <button
            type="button"
            aria-pressed={master.mono}
            onClick={(e) => {
              e.stopPropagation();
              onUpdate({ id: master.id, mono: !master.mono }, true);
            }}
            className={`h-6 rounded-[2px] border text-[10px] font-mono font-semibold transition-colors duration-75 ${
              master.mono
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
MasterBusStrip.displayName = "MasterBusStrip";
