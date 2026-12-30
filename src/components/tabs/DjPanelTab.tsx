import React from "react";
import { Disc3, Play, Repeat, SlidersHorizontal, Zap } from "lucide-react";

interface DeckMockProps {
  label: "A" | "B";
  accentText: string;
  accentBorder: string;
  accentBg: string;
  bpm: string;
}

const DeckPreviewCard: React.FC<DeckMockProps> = ({
  label,
  accentText,
  accentBorder,
  accentBg,
  bpm,
}) => (
  <div className="rounded-2xl bg-studio-900/80 border border-white/10 p-5 space-y-4 opacity-85">
    {/* Deck header */}
    <div className="flex items-center justify-between">
      <div className="flex items-center gap-2.5">
        <span
          className={`px-2.5 py-1 rounded-lg text-xs font-bold border ${accentBg} ${accentBorder} ${accentText}`}
        >
          DECK {label}
        </span>
        <div>
          <p className="text-xs font-semibold text-zinc-200">
            Aguardando faixa de /sons
          </p>
          <p className="text-[11px] text-zinc-500 font-mono">
            00:00.0 / 00:00.0
          </p>
        </div>
      </div>

      <div className="text-right">
        <p className={`text-lg font-mono font-bold leading-none ${accentText}`}>
          {bpm}
        </p>
        <p className="text-[10px] uppercase tracking-wider text-zinc-500">
          BPM
        </p>
      </div>
    </div>

    {/* Waveform Overview Placeholder */}
    <div className="h-16 rounded-xl bg-studio-950 border border-white/10 px-3 flex items-center gap-1 overflow-hidden">
      {Array.from({ length: 44 }).map((_, idx) => {
        const height = 22 + ((idx * 37) % 62);
        return (
          <div
            key={idx}
            className="flex-1 rounded-full bg-zinc-700/60"
            style={{ height: `${height}%` }}
          />
        );
      })}
    </div>

    {/* Jog Wheel + Transport + Pitch */}
    <div className="flex items-center justify-between gap-4">
      <div
        className={`w-28 h-28 rounded-full border-4 ${accentBorder} bg-studio-950 flex items-center justify-center shadow-inner shrink-0`}
      >
        <div className="w-12 h-12 rounded-full bg-studio-850 border border-white/10 flex items-center justify-center">
          <Disc3 className={`w-6 h-6 ${accentText}`} />
        </div>
      </div>

      <div className="flex-1 space-y-3">
        <div className="grid grid-cols-3 gap-2">
          <div className="py-2 rounded-lg bg-studio-950 border border-white/10 text-[11px] font-semibold text-zinc-300 flex items-center justify-center gap-1">
            <Play className="w-3 h-3" />
            <span>PLAY</span>
          </div>
          <div className="py-2 rounded-lg bg-studio-950 border border-white/10 text-[11px] font-semibold text-zinc-300 text-center">
            CUE
          </div>
          <div className="py-2 rounded-lg bg-studio-950 border border-white/10 text-[11px] font-semibold text-zinc-300 flex items-center justify-center gap-1">
            <Repeat className="w-3 h-3" />
            <span>SYNC</span>
          </div>
        </div>

        {/* 4 Hot Cues */}
        <div className="grid grid-cols-4 gap-1.5">
          {["CUE 1", "CUE 2", "CUE 3", "CUE 4"].map((cue) => (
            <div
              key={cue}
              className="py-2 rounded-lg bg-studio-950 border border-white/10 text-[10px] font-mono text-zinc-400 text-center"
            >
              {cue}
            </div>
          ))}
        </div>
      </div>
    </div>
  </div>
);

export const DjPanelTab: React.FC = () => {
  return (
    <div className="h-full overflow-y-auto p-6 space-y-6">
      {/* Phase 3 Roadmap Banner */}
      <div className="rounded-2xl bg-gradient-to-r from-cyan-500/15 via-studio-900 to-fuchsia-500/15 border border-fuchsia-400/25 p-5 flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-start gap-3.5 max-w-2xl">
          <div className="w-10 h-10 rounded-xl bg-fuchsia-500/20 border border-fuchsia-400/35 flex items-center justify-center text-fuchsia-300 shrink-0">
            <Zap className="w-5 h-5" />
          </div>
          <div>
            <div className="flex items-center gap-2">
              <h2 className="text-sm font-semibold text-zinc-100">
                Painel DJ Dual-Deck
              </h2>
              <span className="text-[10px] font-semibold uppercase tracking-wider px-2 py-0.5 rounded-full bg-fuchsia-500/20 text-fuchsia-300 border border-fuchsia-400/30">
                Planejado • Fase 3
              </span>
            </div>
            <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
              Os campos <code className="text-zinc-200">bpm</code> e{" "}
              <code className="text-zinc-200">hotCues</code> já estão
              persistidos em <code className="text-zinc-200">library.json</code>{" "}
              desde a Fase 1, e os botões Deck A / Deck B na lista de Sons /
              Beats serão conectados diretamente a estes decks.
            </p>
          </div>
        </div>
      </div>

      {/* Dual Decks */}
      <div className="grid grid-cols-1 xl:grid-cols-2 gap-5">
        <DeckPreviewCard
          label="A"
          accentText="text-cyan-400"
          accentBorder="border-cyan-500/35"
          accentBg="bg-cyan-500/15"
          bpm="128.0"
        />
        <DeckPreviewCard
          label="B"
          accentText="text-fuchsia-400"
          accentBorder="border-fuchsia-500/35"
          accentBg="bg-fuchsia-500/15"
          bpm="128.0"
        />
      </div>

      {/* Central Crossfader Strip */}
      <div className="max-w-xl mx-auto rounded-2xl bg-studio-900/80 border border-white/10 p-4 space-y-2.5 opacity-85">
        <div className="flex items-center justify-between text-[11px] font-mono">
          <span className="text-cyan-400 font-semibold">DECK A</span>
          <span className="text-zinc-400 flex items-center gap-1">
            <SlidersHorizontal className="w-3 h-3" />
            CROSSFADER
          </span>
          <span className="text-fuchsia-400 font-semibold">DECK B</span>
        </div>
        <div className="relative h-4 rounded-full bg-studio-950 border border-white/10 flex items-center justify-center">
          <div className="w-9 h-6 rounded-md bg-zinc-200 border border-zinc-400 shadow" />
        </div>
      </div>
    </div>
  );
};
