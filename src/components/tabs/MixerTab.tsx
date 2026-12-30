import React from "react";
import {
  Cable,
  Gamepad2,
  Globe,
  Headphones,
  Mic,
  Radio,
  Sliders,
  Volume2,
} from "lucide-react";

interface ChannelPreview {
  name: string;
  subtitle: string;
  level: number;
  meterPct: number;
  accent: string;
  icon: React.ComponentType<{ className?: string }>;
}

const MIXER_CHANNELS: ChannelPreview[] = [
  {
    name: "Microfone",
    subtitle: "Entrada Principal",
    level: 82,
    meterPct: 68,
    accent: "bg-indigo-500",
    icon: Mic,
  },
  {
    name: "Voicepad",
    subtitle: "SFX & Beats",
    level: 100,
    meterPct: 54,
    accent: "bg-emerald-500",
    icon: Radio,
  },
  {
    name: "Painel DJ",
    subtitle: "Decks A + B",
    level: 90,
    meterPct: 40,
    accent: "bg-fuchsia-500",
    icon: Sliders,
  },
  {
    name: "Jogos / Apps",
    subtitle: "WASAPI Loopback",
    level: 75,
    meterPct: 62,
    accent: "bg-cyan-500",
    icon: Gamepad2,
  },
  {
    name: "Navegador",
    subtitle: "Mídia & Streams",
    level: 65,
    meterPct: 35,
    accent: "bg-amber-500",
    icon: Globe,
  },
];

export const MixerTab: React.FC = () => {
  return (
    <div className="h-full overflow-y-auto p-6 space-y-6">
      {/* Phase 2 Roadmap Banner */}
      <div className="rounded-2xl bg-gradient-to-r from-indigo-500/15 via-studio-900 to-cyan-500/10 border border-indigo-400/25 p-5 flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-start gap-3.5 max-w-2xl">
          <div className="w-10 h-10 rounded-xl bg-indigo-500/20 border border-indigo-400/35 flex items-center justify-center text-indigo-300 shrink-0">
            <Cable className="w-5 h-5" />
          </div>
          <div>
            <div className="flex items-center gap-2">
              <h2 className="text-sm font-semibold text-zinc-100">
                Mixador Virtual de Áudio
              </h2>
              <span className="text-[10px] font-semibold uppercase tracking-wider px-2 py-0.5 rounded-full bg-indigo-500/20 text-indigo-300 border border-indigo-400/30">
                Planejado • Fase 2
              </span>
            </div>
            <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
              Estrutura visual preparada para roteamento multi-barramento
              (Monitoração em Fone + Saída Virtual para Discord/OBS), captura
              por processo no Windows (WASAPI) e DSP em tempo real (Noise Gate,
              Compressor e EQ).
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2 text-[11px] font-mono text-zinc-400">
          <span className="px-2.5 py-1 rounded-lg bg-studio-950 border border-white/10">
            Bus A: Monitor
          </span>
          <span className="px-2.5 py-1 rounded-lg bg-studio-950 border border-white/10">
            Bus B: Stream/Mic
          </span>
        </div>
      </div>

      {/* Console Channel Strips Preview */}
      <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-4">
        {MIXER_CHANNELS.map((ch) => {
          const Icon = ch.icon;
          return (
            <div
              key={ch.name}
              className="rounded-2xl bg-studio-900/80 border border-white/10 p-4 flex flex-col items-center gap-4 opacity-85"
            >
              {/* Header */}
              <div className="w-full flex items-center gap-2.5">
                <div className="w-8 h-8 rounded-lg bg-studio-950 border border-white/10 flex items-center justify-center text-zinc-300 shrink-0">
                  <Icon className="w-4 h-4" />
                </div>
                <div className="min-w-0">
                  <p className="text-xs font-semibold text-zinc-100 truncate">
                    {ch.name}
                  </p>
                  <p className="text-[10px] text-zinc-500 truncate">
                    {ch.subtitle}
                  </p>
                </div>
              </div>

              {/* Routing pills */}
              <div className="w-full grid grid-cols-2 gap-1.5">
                <div className="py-1 rounded-md bg-indigo-500/15 border border-indigo-400/30 text-[10px] font-semibold text-indigo-300 text-center">
                  FONE
                </div>
                <div className="py-1 rounded-md bg-emerald-500/15 border border-emerald-400/30 text-[10px] font-semibold text-emerald-300 text-center">
                  VIRTUAL
                </div>
              </div>

              {/* Vertical Fader & Stereo VU Meter Mock */}
              <div className="flex items-center justify-center gap-4 h-44 w-full py-2">
                {/* Stereo VU */}
                <div className="flex items-end gap-1 h-full">
                  <div className="w-2 h-full rounded-full bg-studio-950 overflow-hidden flex flex-col justify-end">
                    <div
                      className={`w-full rounded-full ${ch.accent} opacity-70`}
                      style={{ height: `${ch.meterPct}%` }}
                    />
                  </div>
                  <div className="w-2 h-full rounded-full bg-studio-950 overflow-hidden flex flex-col justify-end">
                    <div
                      className={`w-full rounded-full ${ch.accent} opacity-55`}
                      style={{ height: `${Math.max(15, ch.meterPct - 8)}%` }}
                    />
                  </div>
                </div>

                {/* Fader track */}
                <div className="relative h-full w-6 flex items-center justify-center">
                  <div className="w-1.5 h-full rounded-full bg-studio-950 border border-white/5" />
                  <div
                    className="absolute w-7 h-4 rounded-md bg-zinc-200 border border-zinc-400 shadow-md"
                    style={{ bottom: `${ch.level * 0.78}%` }}
                  />
                </div>
              </div>

              {/* Channel Footer */}
              <div className="w-full flex items-center justify-between pt-2 border-t border-white/10 text-[11px] font-mono text-zinc-400">
                <span>{ch.level}%</span>
                <div className="flex items-center gap-1.5 text-zinc-500">
                  <Headphones className="w-3.5 h-3.5" />
                  <Volume2 className="w-3.5 h-3.5" />
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
};
