import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Disc3,
  Download,
  Keyboard,
  Music2,
  Pause,
  Pencil,
  Play,
  RefreshCw,
  Search,
  SlidersHorizontal,
  Trash2,
  Zap,
} from "lucide-react";
import {
  formatDb,
  formatDurationMs,
  formatShortcutLabel,
} from "../../lib/tauri";
import { useAppStore } from "../../store/useAppStore";
import type { SoundItem } from "../../types";
import { PadEditModal } from "../modals/PadEditModal";
import { ScrubBar } from "../studio/ScrubBar";
import { SfxVolumeControl } from "../studio/SfxVolumeControl";
import { StudioKnob } from "../studio/StudioKnob";

type SectionFilter = "all" | "efeitos" | "sons";

interface EffectPadProps {
  pad: SoundItem;
  isPlaying: boolean;
  onTrigger: (id: string) => void;
  onEdit: (item: SoundItem) => void;
}

/**
 * Hardware MPC / StreamDeck-style effect trigger pad.
 * Fires immediately on `onPointerDown` (button 0) for minimum perceived latency.
 */
const EffectPad = React.memo<EffectPadProps>(
  ({ pad, isPlaying, onTrigger, onEdit }) => {
    const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
      if (e.button !== 0) return;
      e.preventDefault();
      onTrigger(pad.id);
    };

    return (
      <div
        role="button"
        tabIndex={0}
        onPointerDown={handlePointerDown}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            onTrigger(pad.id);
          }
        }}
        style={{
          borderColor: isPlaying ? pad.color : undefined,
        }}
        className={`group relative rounded-[4px] border p-3 min-h-[108px] flex flex-col justify-between cursor-pointer select-none transition-colors duration-75 ${
          isPlaying
            ? "bg-chassis-800"
            : "bg-chassis-900 border-chassis-700 hover:bg-chassis-850 hover:border-chassis-600"
        }`}
      >
        {/* Top Hardware LED Signal Strip */}
        <div
          className="absolute top-0 left-0 right-0 h-[3px] rounded-t-[3px]"
          style={{
            backgroundColor: pad.color,
            opacity: isPlaying ? 1 : 0.6,
          }}
        />

        {/* Top Header: Status LED + Duration + Config Button */}
        <div className="flex items-center justify-between gap-2 pt-0.5">
          <div className="flex items-center gap-1.5 min-w-0">
            <span
              className="w-2 h-2 rounded-[1px] shrink-0"
              style={{
                backgroundColor: isPlaying ? pad.color : "#242832",
                border: `1px solid ${pad.color}`,
              }}
            />
            <span className="text-[10px] font-mono tabular-nums text-ink-muted">
              {pad.durationMs ? formatDurationMs(pad.durationMs) : "--:--"}
            </span>
          </div>

          <button
            type="button"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              onEdit(pad);
            }}
            title="Editar cor, ganho, atalho global ou excluir"
            aria-label={`Configurar ${pad.name}`}
            className="p-1 rounded-[2px] text-ink-muted opacity-70 group-hover:opacity-100 hover:text-ink-primary hover:bg-chassis-700"
          >
            <SlidersHorizontal className="w-3.5 h-3.5" />
          </button>
        </div>

        {/* Pad Label */}
        <p
          className="text-[12px] font-medium text-ink-primary line-clamp-2 leading-snug my-1.5"
          title={pad.name}
        >
          {pad.name}
        </p>

        {/* Bottom Metadata: Keycap Hotkey + Gain Readout */}
        <div className="flex items-center justify-between gap-1.5 pt-1 border-t border-chassis-700/60">
          {pad.hotkey ? (
            <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded-[2px] bg-well border border-chassis-700 text-[10px] font-mono tabular-nums text-signal-amber truncate max-w-[110px]">
              <Keyboard className="w-2.5 h-2.5 shrink-0 text-ink-muted" />
              <span className="truncate">{formatShortcutLabel(pad.hotkey)}</span>
            </span>
          ) : (
            <span className="text-[10px] font-mono text-ink-muted/70">
              ---
            </span>
          )}

          <span
            className={`text-[10px] font-mono tabular-nums shrink-0 ${
              Math.abs(pad.gainDb) >= 0.1
                ? "text-ink-secondary"
                : "text-ink-muted/70"
            }`}
          >
            {formatDb(pad.gainDb)}
          </span>
        </div>
      </div>
    );
  }
);
EffectPad.displayName = "EffectPad";

interface TrackRowProps {
  track: SoundItem;
  isCurrentPreview: boolean;
  isPlaying: boolean;
  positionMs: number;
  previewDurationMs: number;
  onTogglePreview: (id: string) => void;
  onSeek: (posMs: number) => void;
  onLiveGain: (id: string, gainDb: number) => void;
  onCommitGain: (id: string, gainDb: number) => void;
  onSendToDeck: (deck: "A" | "B", item: SoundItem) => void;
  onEdit: (item: SoundItem) => void;
  onDelete: (id: string) => void;
}

const TrackRow = React.memo<TrackRowProps>(
  ({
    track,
    isCurrentPreview,
    isPlaying,
    positionMs,
    previewDurationMs,
    onTogglePreview,
    onSeek,
    onLiveGain,
    onCommitGain,
    onSendToDeck,
    onEdit,
    onDelete,
  }) => {
    const durationMs = isCurrentPreview
      ? previewDurationMs || track.durationMs || 0
      : track.durationMs || 0;

    return (
      <div
        className={`px-3.5 py-2.5 flex flex-col gap-2 transition-colors duration-75 ${
          isCurrentPreview
            ? "bg-chassis-850"
            : "hover:bg-chassis-850/60"
        }`}
      >
        <div className="flex items-center gap-3">
          {/* Play/Pause Transport Switch */}
          <button
            type="button"
            onPointerDown={(e) => {
              if (e.button === 0) onTogglePreview(track.id);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                onTogglePreview(track.id);
              }
            }}
            title={isPlaying ? "Pausar preview" : "Ouvir preview"}
            aria-label={isPlaying ? `Pausar ${track.name}` : `Ouvir ${track.name}`}
            className={`w-8 h-8 rounded-[3px] border flex items-center justify-center shrink-0 transition-colors duration-75 ${
              isPlaying
                ? "bg-signal-blue/20 border-signal-blue text-signal-blue"
                : "bg-chassis-800 border-chassis-600 text-ink-secondary hover:text-ink-primary hover:border-signal-blue/60"
            }`}
          >
            {isPlaying ? (
              <Pause className="w-3.5 h-3.5 fill-current" />
            ) : (
              <Play className="w-3.5 h-3.5 fill-current ml-0.5" />
            )}
          </button>

          {/* Track Name & Path */}
          <div className="flex-1 min-w-0">
            <p className="text-[12px] font-medium text-ink-primary truncate">
              {track.name}
            </p>
            <div className="flex items-center gap-2 text-[10px] font-mono text-ink-muted mt-0.5">
              <span className="truncate max-w-[240px]">{track.relativePath}</span>
              <span className="text-chassis-600">|</span>
              <span className="tabular-nums text-ink-secondary">
                {formatDurationMs(durationMs)}
              </span>
              {track.bpm && (
                <>
                  <span className="text-chassis-600">|</span>
                  <span className="tabular-nums text-signal-blue">
                    {track.bpm.toFixed(1)} BPM
                  </span>
                </>
              )}
            </div>
          </div>

          {/* Inline Studio Trim Knob + Digital dB Readout */}
          <div className="hidden lg:flex items-center gap-2 shrink-0 px-2 py-0.5 bg-well border border-chassis-700 rounded-[3px]">
            <StudioKnob
              value={track.gainDb}
              min={-24}
              max={12}
              step={0.5}
              defaultValue={0}
              bipolarCenter={0}
              size={28}
              label={`Ganho de ${track.name}`}
              onChange={(val) => onLiveGain(track.id, val)}
              onCommit={(val) => onCommitGain(track.id, val)}
            />
            <span className="text-[10px] font-mono tabular-nums text-ink-secondary w-12 text-right">
              {formatDb(track.gainDb)}
            </span>
          </div>

          {/* Phase 3 DJ Deck Routing Slots */}
          <div className="flex items-center gap-1 shrink-0">
            <button
              type="button"
              onClick={() => onSendToDeck("A", track)}
              title="Carregar faixa imediatamente no Deck A do Painel DJ"
              className="px-2 py-1 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-signal-blue text-[10px] font-mono font-semibold flex items-center gap-1"
            >
              <Disc3 className="w-3 h-3" />
              <span>A</span>
            </button>
            <button
              type="button"
              onClick={() => onSendToDeck("B", track)}
              title="Carregar faixa imediatamente no Deck B do Painel DJ"
              className="px-2 py-1 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-signal-amber text-[10px] font-mono font-semibold flex items-center gap-1"
            >
              <Disc3 className="w-3 h-3" />
              <span>B</span>
            </button>
          </div>

          {/* Edit & Delete */}
          <div className="flex items-center gap-1 shrink-0">
            <button
              type="button"
              onClick={() => onEdit(track)}
              title="Renomear e ajustar ganho"
              aria-label={`Editar ${track.name}`}
              className="p-1.5 rounded-[3px] text-ink-muted hover:text-ink-primary hover:bg-chassis-800"
            >
              <Pencil className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              onClick={() => onDelete(track.id)}
              title="Excluir arquivo do disco"
              aria-label={`Excluir ${track.name}`}
              className="p-1.5 rounded-[3px] text-ink-muted hover:text-signal-red hover:bg-signal-red/10"
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        {/* Interactive Timeline ScrubBar when preview is active */}
        {isCurrentPreview && durationMs > 0 && (
          <div className="pl-11 pr-1">
            <ScrubBar
              positionMs={positionMs}
              durationMs={durationMs}
              onSeek={onSeek}
            />
          </div>
        )}
      </div>
    );
  }
);
TrackRow.displayName = "TrackRow";

export const VoicepadTab: React.FC = () => {
  const items = useAppStore((s) => s.items);
  const activeIds = useAppStore((s) => s.voiceState.activeIds);
  const preview = useAppStore((s) => s.voiceState.preview);
  const playEffect = useAppStore((s) => s.playEffect);
  const toggleSongPreview = useAppStore((s) => s.toggleSongPreview);
  const seekPreview = useAppStore((s) => s.seekPreview);
  const setItemLiveGain = useAppStore((s) => s.setItemLiveGain);
  const updateSound = useAppStore((s) => s.updateSound);
  const deleteSound = useAppStore((s) => s.deleteSound);
  const refreshLibrary = useAppStore((s) => s.refreshLibrary);
  const setDownloadModalOpen = useAppStore((s) => s.setDownloadModalOpen);
  const loadTrackToDeck = useAppStore((s) => s.loadTrackToDeck);

  const [query, setQuery] = useState("");
  const [section, setSection] = useState<SectionFilter>("all");
  const [editingItem, setEditingItem] = useState<SoundItem | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  // Quick `/` keyboard focus for library search
  useEffect(() => {
    const handleKey = (e: KeyboardEvent) => {
      if (
        e.key === "/" &&
        document.activeElement?.tagName !== "INPUT" &&
        document.activeElement?.tagName !== "TEXTAREA"
      ) {
        e.preventDefault();
        searchInputRef.current?.focus();
      }
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, []);

  const normalizedQuery = query.trim().toLowerCase();

  const { efeitos, sons } = useMemo(() => {
    const filtered = normalizedQuery
      ? items.filter(
          (item) =>
            item.name.toLowerCase().includes(normalizedQuery) ||
            item.relativePath.toLowerCase().includes(normalizedQuery) ||
            (item.hotkey?.toLowerCase().includes(normalizedQuery) ?? false)
        )
      : items;

    return {
      efeitos: filtered.filter((i) => i.category === "efeitos"),
      sons: filtered.filter((i) => i.category === "sons"),
    };
  }, [items, normalizedQuery]);

  const activeSet = useMemo(() => new Set(activeIds), [activeIds]);

  const handleManualRefresh = useCallback(async () => {
    setRefreshing(true);
    await refreshLibrary();
    setRefreshing(false);
  }, [refreshLibrary]);

  const handleTriggerEffect = useCallback(
    (id: string) => {
      void playEffect(id);
    },
    [playEffect]
  );

  const handleTogglePreview = useCallback(
    (id: string) => {
      void toggleSongPreview(id);
    },
    [toggleSongPreview]
  );

  const handleSeek = useCallback(
    (posMs: number) => {
      void seekPreview(posMs);
    },
    [seekPreview]
  );

  const handleLiveGain = useCallback(
    (id: string, gainDb: number) => {
      setItemLiveGain(id, gainDb);
    },
    [setItemLiveGain]
  );

  const handleCommitGain = useCallback(
    (id: string, gainDb: number) => {
      void updateSound({ id, gainDb });
    },
    [updateSound]
  );

  const handleSendToDeck = useCallback(
    (deck: "A" | "B", item: SoundItem) => {
      void loadTrackToDeck(deck, item.id, true);
    },
    [loadTrackToDeck]
  );

  const handleDelete = useCallback(
    (id: string) => {
      void deleteSound(id);
    },
    [deleteSound]
  );

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* Console Toolbar */}
      <div className="px-4 py-2.5 border-b border-chassis-700 bg-chassis-900 flex flex-wrap items-center justify-between gap-3 shrink-0">
        {/* Search Input */}
        <div className="relative flex-1 min-w-[220px] max-w-md">
          <Search className="w-3.5 h-3.5 text-ink-muted absolute left-2.5 top-1/2 -translate-y-1/2" />
          <input
            ref={searchInputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filtrar por nome, arquivo ou atalho (pressione /)..."
            className="w-full pl-8 pr-3 py-1.5 rounded-[3px] bg-well border border-chassis-700 text-[12px] text-ink-primary placeholder:text-ink-muted focus:outline-none focus:border-signal-amber"
          />
        </div>

        {/* Dedicated SFX Master Volume + Section Filter & Sync */}
        <div className="flex flex-wrap items-center gap-2">
          <SfxVolumeControl />

          <div className="flex items-center bg-well border border-chassis-700 rounded-[3px] p-0.5 text-[11px]">
            <button
              type="button"
              onClick={() => setSection("all")}
              className={`px-2.5 py-1 rounded-[2px] font-medium ${
                section === "all"
                  ? "bg-chassis-800 text-ink-primary border border-chassis-600"
                  : "text-ink-secondary hover:text-ink-primary border border-transparent"
              }`}
            >
              Tudo{" "}
              <span className="font-mono tabular-nums text-ink-muted ml-1">
                {efeitos.length + sons.length}
              </span>
            </button>
            <button
              type="button"
              onClick={() => setSection("efeitos")}
              className={`px-2.5 py-1 rounded-[2px] font-medium ${
                section === "efeitos"
                  ? "bg-chassis-800 text-ink-primary border border-chassis-600"
                  : "text-ink-secondary hover:text-ink-primary border border-transparent"
              }`}
            >
              Efeitos{" "}
              <span className="font-mono tabular-nums text-ink-muted ml-1">
                {efeitos.length}
              </span>
            </button>
            <button
              type="button"
              onClick={() => setSection("sons")}
              className={`px-2.5 py-1 rounded-[2px] font-medium ${
                section === "sons"
                  ? "bg-chassis-800 text-ink-primary border border-chassis-600"
                  : "text-ink-secondary hover:text-ink-primary border border-transparent"
              }`}
            >
              Sons / Beats{" "}
              <span className="font-mono tabular-nums text-ink-muted ml-1">
                {sons.length}
              </span>
            </button>
          </div>

          <button
            type="button"
            onClick={() => void handleManualRefresh()}
            title="Re-sincronizar biblioteca com o disco"
            aria-label="Sincronizar biblioteca"
            className="w-8 h-8 rounded-[3px] bg-chassis-800 border border-chassis-700 text-ink-secondary hover:text-ink-primary hover:border-chassis-600 flex items-center justify-center"
          >
            <RefreshCw
              className={`w-3.5 h-3.5 ${refreshing ? "animate-spin" : ""}`}
            />
          </button>
        </div>
      </div>

      {/* Main Scrollable Rack */}
      <div className="flex-1 overflow-y-auto p-4 space-y-6">
        {/* SECTION 1: EFEITOS (SFX) PAD BANK */}
        {(section === "all" || section === "efeitos") && (
          <section className="space-y-2.5">
            <div className="flex items-center justify-between border-b border-chassis-700/70 pb-1.5">
              <div className="flex items-center gap-2">
                <Zap className="w-3.5 h-3.5 text-signal-amber" />
                <h2 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                  Banco de Efeitos (SFX)
                </h2>
                <span className="text-[10px] font-mono tabular-nums px-1.5 py-0.5 rounded-[2px] bg-well border border-chassis-700 text-ink-secondary">
                  {efeitos.length}
                </span>
              </div>
              <span className="hidden sm:inline text-[10px] font-mono text-ink-muted">
                RAM PRELOAD / POLIFÔNICO / DISPARO NO TOQUE
              </span>
            </div>

            {efeitos.length === 0 ? (
              <div className="rounded-[4px] border border-dashed border-chassis-700 bg-chassis-900 p-6 flex flex-col items-center justify-center gap-2.5 text-center">
                <p className="text-[12px] text-ink-secondary">
                  {normalizedQuery
                    ? "Nenhum efeito corresponde ao filtro atual."
                    : "Nenhum arquivo encontrado na pasta /efeitos."}
                </p>
                {!normalizedQuery && (
                  <button
                    type="button"
                    onClick={() => setDownloadModalOpen(true)}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-signal-amber/50 text-signal-amber text-[12px] font-medium"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>Baixar do MyInstants, YouTube ou Importar</span>
                  </button>
                )}
              </div>
            ) : (
              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-2.5">
                {efeitos.map((pad) => (
                  <EffectPad
                    key={pad.id}
                    pad={pad}
                    isPlaying={activeSet.has(pad.id)}
                    onTrigger={handleTriggerEffect}
                    onEdit={setEditingItem}
                  />
                ))}
              </div>
            )}
          </section>
        )}

        {/* SECTION 2: SONS / BEATS CRATE */}
        {(section === "all" || section === "sons") && (
          <section className="space-y-2.5">
            <div className="flex items-center justify-between border-b border-chassis-700/70 pb-1.5">
              <div className="flex items-center gap-2">
                <Music2 className="w-3.5 h-3.5 text-signal-blue" />
                <h2 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                  Sons e Beats (/sons)
                </h2>
                <span className="text-[10px] font-mono tabular-nums px-1.5 py-0.5 rounded-[2px] bg-well border border-chassis-700 text-ink-secondary">
                  {sons.length}
                </span>
              </div>
              <span className="hidden sm:inline text-[10px] font-mono text-ink-muted">
                PREVIEW SOB DEMANDA / PREPARADO PARA DECKS A &amp; B
              </span>
            </div>

            {sons.length === 0 ? (
              <div className="rounded-[4px] border border-dashed border-chassis-700 bg-chassis-900 p-6 flex flex-col items-center justify-center gap-2.5 text-center">
                <p className="text-[12px] text-ink-secondary">
                  {normalizedQuery
                    ? "Nenhuma faixa corresponde ao filtro atual."
                    : "Nenhum arquivo encontrado na pasta /sons."}
                </p>
                {!normalizedQuery && (
                  <button
                    type="button"
                    onClick={() => setDownloadModalOpen(true)}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-signal-blue/50 text-signal-blue text-[12px] font-medium"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>Baixar do YouTube ou Importar Faixa</span>
                  </button>
                )}
              </div>
            ) : (
              <div className="rounded-[4px] border border-chassis-700 bg-chassis-900 divide-y divide-chassis-700/80 overflow-hidden">
                {sons.map((track) => {
                  const isCurrentPreview = preview.itemId === track.id;
                  return (
                    <TrackRow
                      key={track.id}
                      track={track}
                      isCurrentPreview={isCurrentPreview}
                      isPlaying={isCurrentPreview && preview.isPlaying}
                      positionMs={isCurrentPreview ? preview.positionMs : 0}
                      previewDurationMs={isCurrentPreview ? preview.durationMs : 0}
                      onTogglePreview={handleTogglePreview}
                      onSeek={handleSeek}
                      onLiveGain={handleLiveGain}
                      onCommitGain={handleCommitGain}
                      onSendToDeck={handleSendToDeck}
                      onEdit={setEditingItem}
                      onDelete={handleDelete}
                    />
                  );
                })}
              </div>
            )}
          </section>
        )}
      </div>

      <PadEditModal item={editingItem} onClose={() => setEditingItem(null)} />
    </div>
  );
};
