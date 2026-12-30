import React from "react";
import {
  Disc3,
  Download,
  Grid2x2,
  Settings,
  Sliders,
  Waves,
} from "lucide-react";
import { useAppStore } from "../../store/useAppStore";
import type { AppTab } from "../../types";

interface NavTabItem {
  id: AppTab;
  label: string;
  icon: React.ComponentType<{ className?: string }>;
  badge?: string;
}

const NAV_TABS: NavTabItem[] = [
  { id: "mixador", label: "Mixador", icon: Sliders, badge: "Fase 2" },
  { id: "voicepad", label: "Voicepad", icon: Grid2x2 },
  { id: "dj", label: "Painel DJ", icon: Disc3, badge: "Fase 3" },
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
    <header className="h-14 shrink-0 border-b border-white/10 bg-studio-900/95 backdrop-blur px-4 flex items-center justify-between gap-4">
      {/* Brand */}
      <div className="flex items-center gap-2.5 min-w-[170px]">
        <div className="w-8 h-8 rounded-lg bg-indigo-500/15 border border-indigo-400/30 flex items-center justify-center text-indigo-400">
          <Waves className="w-4 h-4" />
        </div>
        <div className="leading-tight">
          <div className="flex items-center gap-1.5">
            <span className="font-semibold text-sm tracking-tight text-zinc-100">
              OpenSound
            </span>
            <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-white/5 text-zinc-400 border border-white/10">
              v0.1.0
            </span>
          </div>
          <p className="text-[11px] text-zinc-500">Audio Studio</p>
        </div>
      </div>

      {/* Primary 4-tab navigation */}
      <nav
        aria-label="Navegação principal"
        className="flex items-center gap-1 bg-studio-950/90 p-1 rounded-xl border border-white/10"
      >
        {NAV_TABS.map((tab) => {
          const Icon = tab.icon;
          const isActive = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => setActiveTab(tab.id)}
              className={`flex items-center gap-2 px-3.5 py-1.5 rounded-lg text-xs font-medium transition-all ${
                isActive
                  ? "bg-studio-800 text-zinc-50 shadow-sm border border-white/10"
                  : "text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.04] border border-transparent"
              }`}
            >
              <Icon
                className={`w-3.5 h-3.5 ${
                  isActive ? "text-indigo-400" : "text-zinc-500"
                }`}
              />
              <span>{tab.label}</span>
              {tab.badge && (
                <span className="text-[10px] px-1.5 py-0.2 rounded bg-white/5 text-zinc-500 font-normal">
                  {tab.badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {/* Right actions */}
      <div className="flex items-center gap-3 min-w-[170px] justify-end">
        {activeVoicesCount > 0 && (
          <div className="flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-emerald-500/10 border border-emerald-500/25 text-emerald-400 text-[11px] font-medium">
            <span className="w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />
            <span>
              {activeVoicesCount}{" "}
              {activeVoicesCount === 1 ? "voz ativa" : "vozes ativas"}
            </span>
          </div>
        )}
        <button
          type="button"
          onClick={() => setDownloadModalOpen(true)}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-500 hover:bg-indigo-400 active:bg-indigo-600 text-white text-xs font-semibold transition-colors shadow-sm"
        >
          <Download className="w-3.5 h-3.5" />
          <span>+ Baixar Som</span>
        </button>
      </div>
    </header>
  );
};
