import React from "react";
import {
  Disc3,
  Download,
  Grid2x2,
  Settings,
  Sliders,
} from "lucide-react";
import { useAppStore } from "../../store/useAppStore";
import type { AppTab } from "../../types";

interface NavTabItem {
  id: AppTab;
  label: string;
  icon: React.ComponentType<{ className?: string }>;
  phaseTag?: string;
}

const NAV_TABS: NavTabItem[] = [
  { id: "mixador", label: "Mixador", icon: Sliders, phaseTag: "F2" },
  { id: "voicepad", label: "Voicepad", icon: Grid2x2 },
  { id: "dj", label: "Painel DJ", icon: Disc3, phaseTag: "F3" },
  { id: "configuracoes", label: "Configurações", icon: Settings },
];

export const TopNav: React.FC = () => {
  const activeTab = useAppStore((s) => s.activeTab);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const setDownloadModalOpen = useAppStore((s) => s.setDownloadModalOpen);
  const activeVoicesCount = useAppStore(
    (s) =>
      s.voiceState.activeIds.length + (s.voiceState.preview.isPlaying ? 1 : 0)
  );

  return (
    <header className="h-12 shrink-0 border-b border-chassis-700 bg-chassis-900 px-3.5 flex items-center justify-between gap-4">
      {/* Brand Rack Plate */}
      <div className="flex items-center gap-2.5 min-w-[180px]">
        <div className="w-7 h-7 rounded-[3px] bg-chassis-800 border border-chassis-600 flex items-center justify-center shrink-0">
          <svg
            width="16"
            height="16"
            viewBox="0 0 16 16"
            fill="none"
            aria-hidden="true"
          >
            <rect x="2" y="9" width="2" height="5" fill="#9BA3B4" />
            <rect x="6" y="4" width="2" height="10" fill="#F59E0B" />
            <rect x="10" y="6" width="2" height="8" fill="#E8ECF1" />
            <rect x="14" y="2" width="1.5" height="12" fill="#38BDF8" />
          </svg>
        </div>
        <div className="flex items-baseline gap-2 leading-none">
          <span className="font-semibold text-[13px] tracking-tight text-ink-primary">
            OpenSound
          </span>
          <span className="text-[10px] font-mono tabular-nums text-ink-muted">
            v0.1.1
          </span>
        </div>
      </div>

      {/* Console Mode Selector */}
      <nav
        aria-label="Módulos do OpenSound"
        className="flex items-center bg-well border border-chassis-700 rounded-[3px] p-0.5"
      >
        {NAV_TABS.map((tab) => {
          const Icon = tab.icon;
          const isActive = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => setActiveTab(tab.id)}
              aria-current={isActive ? "page" : undefined}
              className={`relative flex items-center gap-1.5 px-3 py-1 rounded-[2px] text-[12px] font-medium transition-colors duration-75 ${
                isActive
                  ? "bg-chassis-800 text-ink-primary border border-chassis-600"
                  : "text-ink-secondary hover:text-ink-primary border border-transparent"
              }`}
            >
              {isActive && (
                <span className="absolute top-0 left-2 right-2 h-[2px] bg-signal-amber" />
              )}
              <Icon
                className={`w-3.5 h-3.5 ${
                  isActive ? "text-signal-amber" : "text-ink-muted"
                }`}
              />
              <span>{tab.label}</span>
              {tab.phaseTag && (
                <span className="text-[9px] font-mono tabular-nums px-1 py-px bg-chassis-950 border border-chassis-700 text-ink-muted rounded-[2px]">
                  {tab.phaseTag}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {/* Right Status & Action */}
      <div className="flex items-center gap-2.5 min-w-[180px] justify-end">
        <div
          className="flex items-center gap-1.5 px-2 py-1 bg-well border border-chassis-700 rounded-[3px]"
          title="Vozes ativas no motor de áudio"
        >
          <span
            className={`w-1.5 h-1.5 rounded-full ${
              activeVoicesCount > 0 ? "bg-signal-green" : "bg-chassis-600"
            }`}
          />
          <span className="text-[10px] font-mono tabular-nums text-ink-secondary">
            {activeVoicesCount.toString().padStart(2, "0")} VOZ
          </span>
        </div>

        <button
          type="button"
          onClick={() => setDownloadModalOpen(true)}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-[3px] bg-signal-amber hover:bg-[#fbbf24] active:bg-[#d97706] text-chassis-950 text-[12px] font-semibold transition-colors duration-75"
        >
          <Download className="w-3.5 h-3.5" />
          <span>Baixar Som</span>
        </button>
      </div>
    </header>
  );
};
