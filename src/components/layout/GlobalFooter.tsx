import React, { useRef } from "react";
import { RefreshCw, Speaker, Square, Volume2, VolumeX } from "lucide-react";
import { formatDb, linearToMasterDb } from "../../lib/tauri";
import { useAppStore } from "../../store/useAppStore";
import { CanvasVuMeter } from "../studio/CanvasVuMeter";
import { StudioFader } from "../studio/StudioFader";

export const GlobalFooter: React.FC = () => {
  const masterVolume = useAppStore((s) => s.config?.masterVolume ?? 1.0);
  const devices = useAppStore((s) => s.devices);
  const activeDeviceName = useAppStore((s) => s.activeDeviceName);
  const hasActiveAudio = useAppStore(
    (s) => s.voiceState.activeIds.length > 0 || s.voiceState.preview.isPlaying
  );
  const stopAll = useAppStore((s) => s.stopAll);
  const setMasterVolume = useAppStore((s) => s.setMasterVolume);
  const setOutputDevice = useAppStore((s) => s.setOutputDevice);
  const refreshDevices = useAppStore((s) => s.refreshDevices);

  const prevNonZeroVol = useRef<number>(1.0);
  const masterDb = linearToMasterDb(masterVolume);
  const isMuted = masterVolume <= 0.001;

  const handleToggleMute = () => {
    if (!isMuted) {
      prevNonZeroVol.current = masterVolume;
      void setMasterVolume(0);
    } else {
      void setMasterVolume(prevNonZeroVol.current || 1.0);
    }
  };

  return (
    <footer className="h-14 shrink-0 border-t border-chassis-700 bg-chassis-900 px-3.5 flex items-center justify-between gap-5">
      {/* Left: Hardware Panic Stop All + Engine Spec */}
      <div className="flex items-center gap-3 shrink-0">
        <button
          type="button"
          onPointerDown={(e) => {
            if (e.button === 0) void stopAll();
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              void stopAll();
            }
          }}
          title="Interrompe imediatamente todos os efeitos e previews (com rampa anti-clique)"
          className={`flex items-center gap-2 px-3.5 py-1.5 rounded-[3px] border text-[11px] font-mono font-semibold uppercase tracking-wider transition-colors duration-75 ${
            hasActiveAudio
              ? "bg-signal-red border-[#ef4444] text-ink-primary hover:bg-[#b91c1c]"
              : "bg-chassis-800 border-chassis-600 text-ink-secondary hover:border-signal-red hover:text-ink-primary"
          }`}
        >
          <Square className="w-3 h-3 fill-current" />
          <span>Stop All</span>
        </button>

        <div className="hidden xl:flex items-center gap-1.5 px-2 py-1 bg-well border border-chassis-700 rounded-[2px] text-[10px] font-mono tabular-nums text-ink-muted">
          <span>48.0 kHz</span>
          <span className="text-chassis-600">/</span>
          <span>32f</span>
          <span className="text-chassis-600">/</span>
          <span>ST</span>
        </div>
      </div>

      {/* Center: Master Output Bus (Canvas VU + Mute + StudioFader) */}
      <div className="flex items-center gap-3 flex-1 max-w-xl">
        <CanvasVuMeter width={128} height={18} segments={22} />

        <div className="h-6 w-px bg-chassis-700 shrink-0" />

        <button
          type="button"
          onClick={handleToggleMute}
          title={isMuted ? "Reativar saída Master" : "Silenciar saída Master"}
          aria-pressed={isMuted}
          className={`w-7 h-7 rounded-[3px] border flex items-center justify-center shrink-0 transition-colors duration-75 ${
            isMuted
              ? "bg-signal-red/20 border-signal-red text-signal-red"
              : "bg-chassis-800 border-chassis-700 text-ink-secondary hover:text-ink-primary hover:border-chassis-600"
          }`}
        >
          {isMuted ? (
            <VolumeX className="w-3.5 h-3.5" />
          ) : (
            <Volume2 className="w-3.5 h-3.5" />
          )}
        </button>

        <div className="flex-1 flex flex-col gap-0.5 min-w-[140px]">
          <div className="flex items-center justify-between text-[10px] leading-none">
            <span className="font-mono uppercase tracking-[0.08em] text-ink-muted">
              MASTER OUT
            </span>
            <span className="font-mono tabular-nums text-ink-primary">
              {formatDb(masterDb)}
            </span>
          </div>
          <StudioFader
            value={masterVolume}
            min={0}
            max={1.5}
            step={0.01}
            defaultValue={1.0}
            unityValue={1.0}
            orientation="horizontal"
            label="Volume Master do Voicepad"
            accentColor={masterVolume > 1.02 ? "#EAB308" : "#F59E0B"}
            onChange={(val) => void setMasterVolume(val)}
          />
        </div>
      </div>

      {/* Right: Output Device Routing */}
      <div className="flex items-center gap-1.5 min-w-[240px] max-w-[320px] shrink-0">
        <div className="flex items-center gap-1.5 px-2 h-8 bg-well border border-chassis-700 rounded-[3px] flex-1 min-w-0">
          <Speaker className="w-3.5 h-3.5 text-ink-muted shrink-0" />
          <select
            value={activeDeviceName ?? ""}
            onChange={(e) => void setOutputDevice(e.target.value)}
            aria-label="Dispositivo de saída de áudio"
            className="flex-1 min-w-0 bg-transparent text-[11px] text-ink-primary focus:outline-none truncate cursor-pointer"
          >
            {devices.length === 0 && (
              <option value="" className="bg-chassis-900">
                Nenhum dispositivo detectado
              </option>
            )}
            {devices.map((dev) => (
              <option key={dev.name} value={dev.name} className="bg-chassis-900">
                {dev.isDefault ? `${dev.name} (Padrão)` : dev.name}
              </option>
            ))}
          </select>
        </div>

        <button
          type="button"
          onClick={() => void refreshDevices()}
          title="Recarregar dispositivos de saída"
          className="w-8 h-8 rounded-[3px] border border-chassis-700 bg-chassis-800 text-ink-secondary hover:text-ink-primary hover:border-chassis-600 flex items-center justify-center shrink-0 transition-colors duration-75"
        >
          <RefreshCw className="w-3.5 h-3.5" />
        </button>
      </div>
    </footer>
  );
};
