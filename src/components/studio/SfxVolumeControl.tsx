import React from "react";
import { Volume2, VolumeX } from "lucide-react";
import { formatDb } from "../../lib/tauri";
import { useAppStore } from "../../store/useAppStore";
import { StudioFader } from "./StudioFader";

interface SfxVolumeControlProps {
  compact?: boolean;
}

/**
 * Dedicated lock-free Voicepad & Mini-Dock SFX master volume bar (`-60 dB` = silence to `+6 dB`).
 * Synchronized via Zustand between the Voicepad toolbar and the DJ Panel Mini-Dock.
 * Does not affect DJ Decks A and B.
 */
export const SfxVolumeControl: React.FC<SfxVolumeControlProps> = React.memo(
  ({ compact = false }) => {
    const sfxMasterGainDb = useAppStore(
      (s) => s.config?.sfxMasterGainDb ?? 0
    );
    const setSfxMasterGain = useAppStore((s) => s.setSfxMasterGain);
    const toggleSfxMute = useAppStore((s) => s.toggleSfxMute);

    const isMuted = sfxMasterGainDb <= -59.5;

    return (
      <div
        className={`flex items-center rounded-[3px] bg-well border border-chassis-700 shrink-0 ${
          compact ? "h-9 px-2 gap-1.5" : "h-8 px-2.5 gap-2"
        }`}
        title="Volume Mestre exclusivo dos efeitos (Voicepad & Mini-Dock · não altera Decks A/B · Duplo clique reseta para 0.0 dB)"
      >
        <button
          type="button"
          aria-pressed={isMuted}
          aria-label={isMuted ? "Desmutar efeitos SFX" : "Mutar efeitos SFX"}
          onPointerDown={(e) => {
            if (e.button !== 0) return;
            e.preventDefault();
            toggleSfxMute();
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              toggleSfxMute();
            }
          }}
          title={
            isMuted
              ? "Reativar volume dos efeitos (SFX)"
              : "Mutar efeitos (SFX) instantaneamente"
          }
          className={`w-6 h-6 rounded-[2px] border flex items-center justify-center shrink-0 transition-colors duration-75 ${
            isMuted
              ? "bg-signal-red/20 border-signal-red text-signal-red"
              : "bg-chassis-800 border-chassis-600 text-signal-amber hover:border-signal-amber"
          }`}
        >
          {isMuted ? (
            <VolumeX className="w-3.5 h-3.5" />
          ) : (
            <Volume2 className="w-3.5 h-3.5" />
          )}
        </button>

        <span className="text-[9.5px] font-mono uppercase tracking-[0.08em] text-ink-muted shrink-0">
          SFX
        </span>

        <StudioFader
          value={sfxMasterGainDb}
          min={-60}
          max={6}
          step={0.5}
          defaultValue={0}
          unityValue={0}
          orientation="horizontal"
          label="Volume Mestre Voicepad SFX"
          accentColor={isMuted ? "#DC2626" : "#F59E0B"}
          className={compact ? "w-[88px] xl:w-[108px]" : "w-[116px] sm:w-[136px]"}
          onChange={(val) => setSfxMasterGain(val, false)}
          onCommit={(val) => setSfxMasterGain(val, true)}
        />

        <span
          className={`text-[10px] font-mono tabular-nums text-right shrink-0 ${
            compact ? "w-[46px]" : "w-[50px]"
          } ${isMuted ? "text-signal-red font-semibold" : "text-ink-primary"}`}
        >
          {formatDb(sfxMasterGainDb)}
        </span>
      </div>
    );
  }
);
SfxVolumeControl.displayName = "SfxVolumeControl";
