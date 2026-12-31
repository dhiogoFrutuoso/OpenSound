import React, { useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronUp,
  Disc3,
  Music2,
  Plus,
  Search,
  Zap,
} from "lucide-react";
import { formatDurationMs } from "../../lib/tauri";
import type { DeckId, SoundItem } from "../../types";
import { SfxVolumeControl } from "../studio/SfxVolumeControl";

interface DjBottomDockProps {
  effects: SoundItem[];
  songs: SoundItem[];
  activeEffectIds: string[];
  miniDockIds: string[];
  keyboardMode: boolean;
  miniDockKeys: [string, string, string, string, string, string];
  onTriggerEffect: (id: string) => void;
  onUpdateMiniDock: (ids: string[]) => void;
  onLoadTrack: (deck: DeckId, itemId: string) => void;
}

/**
 * Fixed 6-pad Battle Voicepad Mini-Dock (`F1`–`F6`) + collapsible `/sons` Beats Crate drawer
 * with instant Deck A/B load and drag-and-drop onto decks.
 */
export const DjBottomDock: React.FC<DjBottomDockProps> = React.memo(
  ({
    effects,
    songs,
    activeEffectIds,
    miniDockIds,
    keyboardMode,
    miniDockKeys,
    onTriggerEffect,
    onUpdateMiniDock,
    onLoadTrack,
  }) => {
    const [crateOpen, setCrateOpen] = useState(false);
    const [crateQuery, setCrateQuery] = useState("");
    const [assigningSlot, setAssigningSlot] = useState<number | null>(null);

    const activeSet = useMemo(() => new Set(activeEffectIds), [activeEffectIds]);

    // Auto-fill initial empty mini-dock slots with first 6 effects if user hasn't customized yet
    const resolvedSlots: Array<SoundItem | null> = useMemo(() => {
      return Array.from({ length: 6 }, (_, idx) => {
        const pinnedId = miniDockIds[idx];
        if (pinnedId) {
          return effects.find((e) => e.id === pinnedId) ?? null;
        }
        return miniDockIds.length === 0 ? (effects[idx] ?? null) : null;
      });
    }, [effects, miniDockIds]);

    const filteredSongs = useMemo(() => {
      const q = crateQuery.trim().toLowerCase();
      if (!q) return songs;
      return songs.filter(
        (s) =>
          s.name.toLowerCase().includes(q) ||
          s.relativePath.toLowerCase().includes(q)
      );
    }, [songs, crateQuery]);

    const assignEffectToSlot = (slotIdx: number, effectId: string) => {
      const base = Array.from({ length: 6 }, (_, i) => {
        if (miniDockIds[i]) return miniDockIds[i];
        return miniDockIds.length === 0 ? (effects[i]?.id ?? "") : "";
      });
      base[slotIdx] = effectId;
      onUpdateMiniDock(base);
      setAssigningSlot(null);
    };

    return (
      <div className="shrink-0 border-t border-chassis-700 bg-chassis-900">
        {/* Collapsible /sons Beats Crate Drawer */}
        {crateOpen && (
          <div className="border-b border-chassis-700 bg-chassis-950 px-3 py-2 space-y-2">
            <div className="flex items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                <Music2 className="w-3.5 h-3.5 text-signal-blue" />
                <span className="text-[10px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                  GAVETA DE BEATS (/SONS) · {filteredSongs.length} FAIXA(S)
                </span>
              </div>
              <div className="relative w-64">
                <Search className="w-3 h-3 text-ink-muted absolute left-2 top-1/2 -translate-y-1/2" />
                <input
                  type="text"
                  value={crateQuery}
                  onChange={(e) => setCrateQuery(e.target.value)}
                  placeholder="Filtrar beats..."
                  className="w-full h-6 pl-7 pr-2 rounded-[2px] bg-well border border-chassis-700 text-[11px] text-ink-primary placeholder:text-ink-muted focus:outline-none focus:border-signal-amber"
                />
              </div>
            </div>

            <div className="max-h-36 overflow-y-auto rounded-[3px] border border-chassis-700 bg-well divide-y divide-chassis-700/70">
              {filteredSongs.length === 0 ? (
                <div className="py-4 text-center text-[11px] text-ink-muted">
                  Nenhum beat encontrado na pasta /sons. Use "Baixar Som" no topo para adicionar beats.
                </div>
              ) : (
                filteredSongs.map((track) => (
                  <div
                    key={track.id}
                    draggable
                    onDragStart={(e) => {
                      e.dataTransfer.setData(
                        "application/x-opensound-item",
                        track.id
                      );
                      e.dataTransfer.effectAllowed = "copy";
                    }}
                    className="px-2.5 py-1.5 flex items-center justify-between gap-3 hover:bg-chassis-850 cursor-grab active:cursor-grabbing"
                  >
                    <div className="min-w-0 flex-1 flex items-center gap-2">
                      <Disc3 className="w-3 h-3 text-ink-muted shrink-0" />
                      <span className="text-[11.5px] text-ink-primary truncate">
                        {track.name}
                      </span>
                    </div>
                    <div className="flex items-center gap-2 shrink-0 text-[10px] font-mono tabular-nums text-ink-muted">
                      {track.bpm && (
                        <span className="text-signal-blue">
                          {track.bpm.toFixed(1)} BPM
                        </span>
                      )}
                      <span>{formatDurationMs(track.durationMs)}</span>
                      <button
                        type="button"
                        onClick={() => onLoadTrack("A", track.id)}
                        className="px-2 py-0.5 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-signal-blue/50 text-signal-blue font-semibold"
                      >
                        DECK A
                      </button>
                      <button
                        type="button"
                        onClick={() => onLoadTrack("B", track.id)}
                        className="px-2 py-0.5 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-signal-amber/50 text-signal-amber font-semibold"
                      >
                        DECK B
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        )}

        {/* Fixed Bottom Bar: 6 Battle Mini-Dock SFX Pads + Crate Drawer Toggle */}
        <div className="px-3 py-1.5 flex items-center gap-2.5">
          <button
            type="button"
            onClick={() => setCrateOpen((v) => !v)}
            className="h-9 px-2.5 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 flex items-center gap-1.5 text-[10.5px] font-mono font-semibold text-ink-primary shrink-0"
          >
            <Music2 className="w-3.5 h-3.5 text-signal-blue" />
            <span>BEATS ({songs.length})</span>
            {crateOpen ? (
              <ChevronDown className="w-3.5 h-3.5 text-ink-muted" />
            ) : (
              <ChevronUp className="w-3.5 h-3.5 text-ink-muted" />
            )}
          </button>

          <div className="h-6 w-px bg-chassis-700 shrink-0" />

          <div className="flex items-center gap-1 text-[9.5px] font-mono uppercase text-ink-muted shrink-0">
            <Zap className="w-3 h-3 text-signal-amber" />
            <span className="hidden xl:inline">MINI-DOCK</span>
          </div>

          <div className="flex-1 grid grid-cols-6 gap-1.5 min-w-0">
            {resolvedSlots.map((pad, idx) => {
              const isPlaying = pad ? activeSet.has(pad.id) : false;
              const picking = assigningSlot === idx;

              if (picking) {
                return (
                  <select
                    key={idx}
                    autoFocus
                    value={pad?.id ?? ""}
                    onBlur={() => setAssigningSlot(null)}
                    onChange={(e) => assignEffectToSlot(idx, e.target.value)}
                    aria-label={`Fixar efeito no Mini-Dock ${idx + 1}`}
                    className="h-9 px-1.5 rounded-[3px] bg-well border border-signal-amber text-[10px] text-ink-primary focus:outline-none"
                  >
                    <option value="" className="bg-chassis-900">
                      -- Vazio --
                    </option>
                    {effects.map((ef) => (
                      <option
                        key={ef.id}
                        value={ef.id}
                        className="bg-chassis-900"
                      >
                        {ef.name}
                      </option>
                    ))}
                  </select>
                );
              }

              return (
                <div
                  key={idx}
                  role="button"
                  tabIndex={0}
                  onPointerDown={(e) => {
                    if (e.button !== 0) return;
                    e.preventDefault();
                    if (pad) {
                      onTriggerEffect(pad.id);
                    } else {
                      setAssigningSlot(idx);
                    }
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setAssigningSlot(idx);
                  }}
                  style={{
                    borderColor: isPlaying && pad ? pad.color : undefined,
                  }}
                  title={
                    pad
                      ? `${pad.name} (Clique esq: disparar · Clique dir: trocar efeito)`
                      : "Clique para fixar um efeito de /efeitos neste pad"
                  }
                  className={`relative h-9 px-2 rounded-[3px] border flex items-center justify-between gap-1 cursor-pointer select-none overflow-hidden transition-colors duration-75 ${
                    pad
                      ? isPlaying
                        ? "bg-chassis-800"
                        : "bg-well border-chassis-700 hover:bg-chassis-850 hover:border-chassis-600"
                      : "bg-well/60 border-dashed border-chassis-700 hover:border-chassis-600"
                  }`}
                >
                  {pad && (
                    <span
                      className="absolute left-0 top-0 bottom-0 w-[2.5px]"
                      style={{ backgroundColor: pad.color }}
                    />
                  )}
                  <span className="text-[10.5px] font-medium text-ink-primary truncate pl-0.5">
                    {pad ? (
                      pad.name
                    ) : (
                      <span className="flex items-center gap-1 text-ink-muted text-[10px]">
                        <Plus className="w-3 h-3" />
                        Pad {idx + 1}
                      </span>
                    )}
                  </span>
                  <span
                    className={`text-[8.5px] font-mono px-1 py-px rounded-[2px] border shrink-0 ${
                      keyboardMode
                        ? "bg-chassis-950 border-signal-amber/60 text-signal-amber"
                        : "bg-chassis-900 border-chassis-700 text-ink-muted"
                    }`}
                  >
                    {miniDockKeys[idx]}
                  </span>
                </div>
              );
            })}
          </div>

          <div className="h-6 w-px bg-chassis-700 shrink-0" />

          {/* Synchronized Voicepad / Mini-Dock SFX Volume Control */}
          <SfxVolumeControl compact />
        </div>
      </div>
    );
  }
);
DjBottomDock.displayName = "DjBottomDock";
