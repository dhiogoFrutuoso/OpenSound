import React from "react";
import { Cable, ExternalLink, Mic, RefreshCw } from "lucide-react";

interface VirtualCableBannerProps {
  refreshing: boolean;
  onConfigureDirectApo: () => void;
  onOpenVbCable: () => void;
  onRecheck: () => void;
}

/**
 * Phase 3 Virtual Output Assistant shown at the top of the Mixer tab when neither
 * Direct Microphone Injection (OpenSound APO) nor a virtual audio cable (VB-CABLE) is active.
 */
export const VirtualCableBanner: React.FC<VirtualCableBannerProps> = ({
  refreshing,
  onConfigureDirectApo,
  onOpenVbCable,
  onRecheck,
}) => {
  return (
    <div
      role="status"
      className="shrink-0 mx-3 mt-2.5 px-3 py-2 rounded-[3px] bg-chassis-900 border border-chassis-700 border-l-2 border-l-signal-amber flex flex-wrap items-center justify-between gap-3"
    >
      <div className="flex items-center gap-2.5 min-w-0 flex-1">
        <div className="w-6 h-6 rounded-[2px] bg-well border border-chassis-700 flex items-center justify-center shrink-0">
          <Mic className="w-3.5 h-3.5 text-signal-amber" />
        </div>
        <p className="text-[11.5px] text-ink-secondary leading-snug">
          <span className="text-ink-primary font-medium">
            Injete sons direto no seu microfone sem instalar drivers extras.
          </span>{" "}
          Ative a{" "}
          <span className="font-mono text-signal-amber">
            Injeção Direta APO
          </span>{" "}
          no barramento <span className="font-mono text-signal-amber">B1</span>{" "}
          ou use o{" "}
          <span className="font-mono text-ink-primary">VB-CABLE</span> se
          preferir múltiplos cabos virtuais (
          <span className="font-mono text-ink-primary">B1/B2</span>).
        </p>
      </div>

      <div className="flex items-center gap-2 shrink-0">
        <button
          type="button"
          onClick={onConfigureDirectApo}
          className="flex items-center gap-1.5 px-2.5 py-1 rounded-[2px] bg-signal-amber hover:bg-[#fbbf24] text-chassis-950 text-[11px] font-semibold transition-colors duration-75"
        >
          <Mic className="w-3 h-3" />
          <span>Ativar Injeção Direta no Microfone (Recomendado)</span>
        </button>

        <button
          type="button"
          onClick={onOpenVbCable}
          className="flex items-center gap-1.5 px-2.5 py-1 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-ink-primary text-[11px] font-medium transition-colors duration-75"
        >
          <Cable className="w-3 h-3 text-ink-muted" />
          <span>VB-CABLE</span>
          <ExternalLink className="w-2.5 h-2.5 text-ink-muted" />
        </button>

        <button
          type="button"
          disabled={refreshing}
          onClick={onRecheck}
          title="Verificar novamente dispositivos e status APO"
          className="flex items-center gap-1 px-2 py-1 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-ink-secondary hover:text-ink-primary text-[11px] disabled:opacity-50 transition-colors duration-75"
        >
          <RefreshCw
            className={`w-3 h-3 ${refreshing ? "animate-spin" : ""}`}
          />
        </button>
      </div>
    </div>
  );
};
