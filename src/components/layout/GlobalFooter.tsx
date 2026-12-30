import React, { useRef } from "react";
import { RefreshCw, Speaker, Square, Volume2, VolumeX } from "lucide-react";
import { useAppStore } from "../../store/useAppStore";

export const GlobalFooter: React.FC = () => {
  const config = useAppStore((s) => s.config);
  const devices = useAppStore((s) => s.devices);
  const activeDeviceName = useAppStore((s) => s.activeDeviceName);
  const voiceState = useAppStore((s) => s.voiceState);
  const stopAll = useAppStore((s) => s.stopAll);
  const setMasterVolume = useAppStore((s) => s.setMasterVolume);
  const setOutputDevice = useAppStore((s) => s.setOutputDevice);
  const refreshDevices = useAppStore((s) => s.refreshDevices);

  const prevNonZeroVol = useRef<number>(1.0);
  const masterVolume = config?.masterVolume ?? 1.0;
  const masterPercent = Math.round(masterVolume * 100);
  const hasActiveAudio =
    voiceState.activeIds.length > 0 || voiceState.preview.isPlaying;

  const handleToggleMute = () => {
    if (masterVolume > 0.001) {
      prevNonZeroVol.current = masterVolume;
      void setMasterVolume(0);
    } else {
      void setMasterVolume(prevNonZeroVol.current || 1.0);
    }
  };

  return (
    <footer className="h-16 shrink-0 border-t border-white/10 bg-studio-900/95 backdrop-blur px-5 flex items-center justify-between gap-6">
      {/* Left: Stop All emergency panic button */}
      <div className="flex items-center gap-3">
        <button
          type="button"
          onClick={() => void stopAll()}
          title="Interromper imediatamente todos os sons e previews"
          className={`flex items-center gap-2 px-4 py-2 rounded-lg font-semibold text-xs tracking-wide uppercase transition-all ${
            hasActiveAudio
              ? "bg-rose-600 hover:bg-rose-500 text-white shadow-lg shadow-rose-950/70 ring-1 ring-rose-400/50"
              : "bg-rose-600/85 hover:bg-rose-500 text-white"
          }`}
        >
          <Square className="w-3.5 h-3.5 fill-current" />
          <span>Stop All</span>
        </button>
        <span className="hidden lg:inline text-[11px] text-zinc-500 font-mono">
          48 kHz • 32f • Stereo
        </span>
      </div>

      {/* Center: Voicepad Master Volume slider */}
      <div className="flex items-center gap-3 flex-1 max-w-md">
        <button
          type="button"
          onClick={handleToggleMute}
          title={masterVolume === 0 ? "Reativar som" : "Silenciar Master"}
          className="p-1.5 rounded-md text-zinc-400 hover:text-zinc-100 hover:bg-white/5 transition-colors"
        >
          {masterVolume === 0 ? (
            <VolumeX className="w-4 h-4 text-rose-400" />
          ) : (
            <Volume2 className="w-4 h-4 text-indigo-400" />
          )}
        </button>

        <div className="flex-1 flex flex-col gap-1">
          <div className="flex items-center justify-between text-[11px]">
            <span className="text-zinc-400 font-medium">
              Volume Master (Voicepad)
            </span>
            <span className="font-mono text-zinc-300 tabular-nums">
              {masterPercent}%
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={150}
            step={1}
            value={masterPercent}
            onChange={(e) => void setMasterVolume(Number(e.target.value) / 100)}
            aria-label="Volume Master do Voicepad"
            className="studio-slider w-full"
          />
        </div>
      </div>

      {/* Right: Audio Output Device Selector */}
      <div className="flex items-center gap-2 min-w-[260px] max-w-[340px]">
        <Speaker className="w-4 h-4 text-zinc-400 shrink-0" />
        <select
          value={activeDeviceName ?? ""}
          onChange={(e) => void setOutputDevice(e.target.value)}
          aria-label="Dispositivo de saída de áudio"
          className="flex-1 min-w-0 bg-studio-950 border border-white/10 rounded-lg px-2.5 py-1.5 text-xs text-zinc-200 focus:outline-none focus:border-indigo-500/70 truncate"
        >
          {devices.length === 0 && (
            <option value="">Nenhum dispositivo detectado</option>
          )}
          {devices.map((dev) => (
            <option key={dev.name} value={dev.name}>
              {dev.isDefault ? `★ ${dev.name} (Padrão)` : dev.name}
            </option>
          ))}
        </select>
        <button
          type="button"
          onClick={() => void refreshDevices()}
          title="Recarregar dispositivos de áudio"
          className="p-1.5 rounded-lg border border-white/10 bg-studio-950 text-zinc-400 hover:text-zinc-100 hover:border-white/20 transition-colors"
        >
          <RefreshCw className="w-3.5 h-3.5" />
        </button>
      </div>
    </footer>
  );
};
