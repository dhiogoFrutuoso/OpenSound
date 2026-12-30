import React from "react";
import { Cable, ExternalLink, RefreshCw } from "lucide-react";

interface VirtualCableBannerProps {
  refreshing: boolean;
  onOpenVbCable: () => void;
  onRecheck: () => void;
}

/**
 * Discreet, non-blocking Virtual Cable Assistant shown at the top of the Mixer tab
 * whenever no virtual audio cable (e.g. VB-Audio Virtual Cable) is detected on Windows.
 */
export const VirtualCableBanner: React.FC<VirtualCableBannerProps> = ({
  refreshing,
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
          <Cable className="w-3.5 h-3.5 text-signal-amber" />
        </div>
        <p className="text-[11.5px] text-ink-secondary leading-snug">
          <span className="text-ink-primary font-medium">
            Cabo Virtual não detectado.
          </span>{" "}
          As saídas virtuais{" "}
          <span className="font-mono text-signal-amber">B1/B2</span> precisam de
          um cabo virtual (ex:{" "}
          <span className="font-mono text-ink-primary">
            VB-Audio Virtual Cable
          </span>
          ) para enviar o mix como microfone em jogos e Discord.
        </p>
      </div>

      <div className="flex items-center gap-2 shrink-0">
        <button
          type="button"
          onClick={onOpenVbCable}
          className="flex items-center gap-1.5 px-2.5 py-1 rounded-[2px] bg-signal-amber hover:bg-[#fbbf24] text-chassis-950 text-[11px] font-semibold transition-colors duration-75"
        >
          <ExternalLink className="w-3 h-3" />
          <span>Baixar VB-CABLE</span>
        </button>

        <button
          type="button"
          disabled={refreshing}
          onClick={onRecheck}
          className="flex items-center gap-1.5 px-2.5 py-1 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-ink-primary text-[11px] font-medium disabled:opacity-50 transition-colors duration-75"
        >
          <RefreshCw
            className={`w-3 h-3 ${refreshing ? "animate-spin" : ""}`}
          />
          <span>Verificar novamente</span>
        </button>
      </div>
    </div>
  );
};
