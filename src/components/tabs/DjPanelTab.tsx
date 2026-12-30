import React from "react";
import { Disc3, Layers, SlidersHorizontal } from "lucide-react";
import { useAppStore } from "../../store/useAppStore";

export const DjPanelTab: React.FC = () => {
  const songsCount = useAppStore(
    (s) => s.items.filter((i) => i.category === "sons").length
  );
  const setActiveTab = useAppStore((s) => s.setActiveTab);

  return (
    <div className="h-full overflow-y-auto p-4">
      <div className="max-w-5xl mx-auto space-y-4">
        {/* Honest Phase 3 Architecture Header */}
        <section className="rounded-[4px] bg-chassis-900 border border-chassis-700 overflow-hidden">
          <div className="px-4 py-2.5 border-b border-chassis-700 bg-chassis-950 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <Disc3 className="w-3.5 h-3.5 text-signal-amber" />
              <h1 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                Painel DJ Dual-Deck para Performance ao Vivo
              </h1>
            </div>
            <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded-[2px] bg-well border border-signal-amber/40 text-signal-amber">
              Arquitetura Pronta · Fase 3
            </span>
          </div>

          <div className="p-4 flex flex-wrap items-center justify-between gap-4">
            <div className="space-y-1.5 max-w-2xl">
              <p className="text-[12px] text-ink-primary font-medium">
                Os metadados <code className="font-mono text-signal-blue">bpm</code>{" "}
                e <code className="font-mono text-signal-amber">hotCues</code> já
                estão persistidos em{" "}
                <code className="font-mono text-ink-primary">library.json</code>{" "}
                desde a Fase 1.
              </p>
              <p className="text-[12px] text-ink-secondary leading-relaxed">
                Na Fase 3, os decks A e B serão conectados diretamente às faixas
                da pasta <code className="font-mono">/sons</code> com waveform em
                Canvas 60 FPS, controle de pitch/tempo, EQ isolador de 3 bandas,
                4 Hot Cues instantâneos e crossfader com curva ajustável.
              </p>
            </div>

            <div className="rounded-[3px] bg-well border border-chassis-700 px-3.5 py-2.5 flex items-center gap-4">
              <div>
                <p className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-muted">
                  Acervo em /sons
                </p>
                <p className="text-[18px] font-mono tabular-nums font-semibold text-ink-primary leading-tight">
                  {songsCount} faixa(s)
                </p>
              </div>
              <button
                type="button"
                onClick={() => setActiveTab("voicepad")}
                className="px-3 py-1.5 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[11px] font-medium text-ink-primary"
              >
                Gerenciar /sons
              </button>
            </div>
          </div>
        </section>

        {/* Dual Deck Structural Blueprint (Honest Read-Only Layout) */}
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
          {[
            {
              label: "DECK A",
              color: "text-signal-blue",
              border: "border-signal-blue/40",
              spec: "Canal Esquerdo · Pitch ±16% · 4 Hot Cues · Loop Quantizado",
            },
            {
              label: "DECK B",
              color: "text-signal-amber",
              border: "border-signal-amber/40",
              spec: "Canal Direito · Pitch ±16% · 4 Hot Cues · Beat Sync",
            },
          ].map((deck) => (
            <section
              key={deck.label}
              className="rounded-[4px] bg-chassis-900 border border-chassis-700 overflow-hidden"
            >
              <div className="px-3.5 py-2 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between">
                <span
                  className={`text-[11px] font-mono font-semibold px-2 py-0.5 rounded-[2px] bg-well border ${deck.border} ${deck.color}`}
                >
                  {deck.label}
                </span>
                <span className="text-[10px] font-mono tabular-nums text-ink-muted">
                  --.- BPM · 00:00.0
                </span>
              </div>

              <div className="p-4 space-y-3">
                <div className="h-14 rounded-[3px] bg-well border border-chassis-700 flex items-center justify-center">
                  <span className="text-[10px] font-mono uppercase tracking-[0.08em] text-ink-muted">
                    Waveform Canvas 60 FPS — Fase 3
                  </span>
                </div>

                <div className="flex items-center justify-between text-[11px] text-ink-secondary">
                  <span className="flex items-center gap-1.5">
                    <Layers className="w-3.5 h-3.5 text-ink-muted" />
                    <span>{deck.spec}</span>
                  </span>
                </div>
              </div>
            </section>
          ))}
        </div>

        {/* Crossfader Spec Bar */}
        <section className="rounded-[4px] bg-chassis-900 border border-chassis-700 px-4 py-3 flex items-center justify-between text-[11px] font-mono">
          <span className="text-signal-blue font-semibold">DECK A</span>
          <span className="text-ink-muted flex items-center gap-1.5">
            <SlidersHorizontal className="w-3.5 h-3.5" />
            <span>CROSSFADER CURVA CONSTANT-POWER / SCRATCH (FASE 3)</span>
          </span>
          <span className="text-signal-amber font-semibold">DECK B</span>
        </section>
      </div>
    </div>
  );
};
