import React from "react";
import { Cable, Gamepad2, Globe, Mic, Radio, Sliders } from "lucide-react";

interface PlannedBusSpec {
  id: string;
  name: string;
  source: string;
  routing: string;
  icon: React.ComponentType<{ className?: string }>;
}

const PLANNED_BUSES: PlannedBusSpec[] = [
  {
    id: "mic",
    name: "Microfone",
    source: "Entrada WASAPI Exclusiva/Compartilhada",
    routing: "Bus B (Stream/Discord)",
    icon: Mic,
  },
  {
    id: "voicepad",
    name: "Voicepad",
    source: "Barramento Interno 48 kHz f32",
    routing: "Bus A (Monitor) + Bus B (Stream)",
    icon: Radio,
  },
  {
    id: "dj",
    name: "Painel DJ",
    source: "Decks A + B (Fase 3)",
    routing: "Bus A (Cue/Monitor) + Bus B (Master)",
    icon: Sliders,
  },
  {
    id: "games",
    name: "Jogos / Apps",
    source: "WASAPI Process Loopback (Windows 10/11)",
    routing: "Bus A (Monitor) + Bus B (Stream)",
    icon: Gamepad2,
  },
  {
    id: "browser",
    name: "Navegador / Mídia",
    source: "WASAPI Process Loopback por PID",
    routing: "Bus A (Monitor) + Bus B (Stream)",
    icon: Globe,
  },
];

export const MixerTab: React.FC = () => {
  return (
    <div className="h-full overflow-y-auto p-4">
      <div className="max-w-5xl mx-auto space-y-4">
        {/* Honest Phase 2 Architecture Header */}
        <section className="rounded-[4px] bg-chassis-900 border border-chassis-700 overflow-hidden">
          <div className="px-4 py-2.5 border-b border-chassis-700 bg-chassis-950 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <Cable className="w-3.5 h-3.5 text-signal-blue" />
              <h1 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                Mixador Multi-App e Roteamento Virtual
              </h1>
            </div>
            <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded-[2px] bg-well border border-signal-blue/40 text-signal-blue">
              Arquitetura Pronta · Fase 2
            </span>
          </div>

          <div className="p-4 grid grid-cols-1 lg:grid-cols-3 gap-4">
            <div className="lg:col-span-2 space-y-2">
              <p className="text-[12px] text-ink-primary font-medium">
                O motor de áudio lock-free da Fase 1 já opera em 48 kHz / 32-bit
                float estéreo preparado para somar barramentos de captura em
                tempo real.
              </p>
              <p className="text-[12px] text-ink-secondary leading-relaxed">
                Na Fase 2, este módulo ativará a captura por processo do Windows
                (WASAPI Process Loopback), roteamento independente entre
                Monitoração (Fone) e Saída Virtual (Discord/OBS), e cadeia DSP
                por canal (Noise Gate, Compressor e EQ de 3 bandas).
              </p>
            </div>

            <div className="rounded-[3px] bg-well border border-chassis-700 p-3 space-y-1.5 text-[11px] font-mono">
              <p className="text-[9px] uppercase tracking-[0.08em] text-ink-muted">
                Topologia de Barramentos
              </p>
              <div className="flex justify-between text-ink-secondary">
                <span>BUS A</span>
                <span className="text-signal-blue">Monitor (Fone)</span>
              </div>
              <div className="flex justify-between text-ink-secondary">
                <span>BUS B</span>
                <span className="text-signal-amber">Stream / Mic Virtual</span>
              </div>
              <div className="flex justify-between text-ink-secondary">
                <span>DSP</span>
                <span className="text-ink-primary">Gate · Comp · 3-EQ</span>
              </div>
            </div>
          </div>
        </section>

        {/* Channel Architecture Blueprint Table (Non-Interactive Honest Spec) */}
        <section className="rounded-[4px] bg-chassis-900 border border-chassis-700 overflow-hidden">
          <div className="px-4 py-2 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between">
            <span className="text-[10px] font-mono uppercase tracking-[0.08em] text-ink-secondary">
              Canais Planejados no Console (5 Barramentos)
            </span>
            <span className="text-[10px] font-mono text-ink-muted">
              MODO ESPECIFICAÇÃO
            </span>
          </div>

          <div className="divide-y divide-chassis-700/80">
            {PLANNED_BUSES.map((bus, index) => {
              const Icon = bus.icon;
              return (
                <div
                  key={bus.id}
                  className="px-4 py-3 flex flex-wrap items-center justify-between gap-3"
                >
                  <div className="flex items-center gap-3 min-w-[200px]">
                    <span className="text-[10px] font-mono tabular-nums text-ink-muted w-6">
                      CH{index + 1}
                    </span>
                    <div className="w-7 h-7 rounded-[3px] bg-well border border-chassis-700 flex items-center justify-center text-ink-secondary">
                      <Icon className="w-3.5 h-3.5" />
                    </div>
                    <div>
                      <p className="text-[12px] font-medium text-ink-primary">
                        {bus.name}
                      </p>
                      <p className="text-[11px] text-ink-muted">{bus.source}</p>
                    </div>
                  </div>

                  <span className="text-[11px] font-mono text-ink-secondary px-2 py-0.5 rounded-[2px] bg-well border border-chassis-700">
                    {bus.routing}
                  </span>
                </div>
              );
            })}
          </div>
        </section>
      </div>
    </div>
  );
};
