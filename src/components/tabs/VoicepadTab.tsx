import React, { useMemo, useState } from "react";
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
  Sparkles,
  Trash2,
  Volume2,
} from "lucide-react";
import {
  formatDb,
  formatDurationMs,
  formatShortcutLabel,
} from "../../lib/tauri";
import { useAppStore } from "../../store/useAppStore";
import type { SoundItem } from "../../types";
import { PadEditModal } from "../modals/PadEditModal";

type SectionFilter = "all" | "efeitos" | "sons";

export const VoicepadTab: React.FC = () => {
  const items = useAppStore((s) => s.items);
  const voiceState = useAppStore((s) => s.voiceState);
  const playEffect = useAppStore((s) => s.playEffect);
  const toggleSongPreview = useAppStore((s) => s.toggleSongPreview);
  const seekPreview = useAppStore((s) => s.seekPreview);
  const updateSound = useAppStore((s) => s.updateSound);
  const deleteSound = useAppStore((s) => s.deleteSound);
  const refreshLibrary = useAppStore((s) => s.refreshLibrary);
  const setDownloadModalOpen = useAppStore((s) => s.setDownloadModalOpen);
  const pushToast = useAppStore((s) => s.pushToast);

  const [query, setQuery] = useState("");
  const [section, setSection] = useState<SectionFilter>("all");
  const [editingItem, setEditingItem] = useState<SoundItem | null>(null);
  const [refreshing, setRefreshing] = useState(false);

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

  const activeSet = useMemo(
    () => new Set(voiceState.activeIds),
    [voiceState.activeIds]
  );

  const handleManualRefresh = async () => {
    setRefreshing(true);
    await refreshLibrary();
    setRefreshing(false);
  };

  const handleSendToDeck = (deck: "A" | "B", item: SoundItem) => {
    pushToast(
      "info",
      `"${item.name}" preparado para o Deck ${deck} — integração completa na Fase 3 (Painel DJ).`
    );
  };

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* Toolbar */}
      <div className="px-6 py-4 border-b border-white/10 bg-studio-900/40 flex flex-wrap items-center justify-between gap-3 shrink-0">
        {/* Quick Search */}
        <div className="relative flex-1 min-w-[240px] max-w-md">
          <Search className="w-4 h-4 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Busca rápida por nome, arquivo ou atalho..."
            className="w-full pl-9 pr-3 py-2 rounded-xl bg-studio-950 border border-white/10 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-indigo-500"
          />
        </div>

        {/* Section Filter & Actions */}
        <div className="flex items-center gap-2.5">
          <div className="flex items-center gap-1 p-1 rounded-xl bg-studio-950 border border-white/10 text-xs">
            <button
              type="button"
              onClick={() => setSection("all")}
              className={`px-3 py-1 rounded-lg font-medium transition-colors ${
                section === "all"
                  ? "bg-studio-800 text-zinc-100"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              Tudo ({efeitos.length + sons.length})
            </button>
            <button
              type="button"
              onClick={() => setSection("efeitos")}
              className={`px-3 py-1 rounded-lg font-medium transition-colors ${
                section === "efeitos"
                  ? "bg-studio-800 text-zinc-100"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              Efeitos ({efeitos.length})
            </button>
            <button
              type="button"
              onClick={() => setSection("sons")}
              className={`px-3 py-1 rounded-lg font-medium transition-colors ${
                section === "sons"
                  ? "bg-studio-800 text-zinc-100"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              Sons / Beats ({sons.length})
            </button>
          </div>

          <button
            type="button"
            onClick={() => void handleManualRefresh()}
            title="Sincronizar biblioteca com o disco"
            className="p-2 rounded-xl bg-studio-950 border border-white/10 text-zinc-400 hover:text-zinc-100 hover:border-white/20 transition-colors"
          >
            <RefreshCw
              className={`w-4 h-4 ${refreshing ? "animate-spin" : ""}`}
            />
          </button>
        </div>
      </div>

      {/* Scrollable Voicepad Canvas */}
      <div className="flex-1 overflow-y-auto p-6 space-y-8">
        {/* SECTION 1: EFEITOS (SFX) PAD GRID */}
        {(section === "all" || section === "efeitos") && (
          <section className="space-y-3.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Sparkles className="w-4 h-4 text-indigo-400" />
                <h3 className="text-sm font-semibold text-zinc-100">
                  Efeitos (SFX)
                </h3>
                <span className="text-[11px] px-2 py-0.5 rounded-full bg-white/5 text-zinc-400 font-mono">
                  {efeitos.length}
                </span>
                <span className="hidden sm:inline text-[11px] text-zinc-500">
                  • Pré-carregados em RAM • Disparo polifônico instantâneo
                </span>
              </div>
            </div>

            {efeitos.length === 0 ? (
              <div className="rounded-2xl border border-dashed border-white/10 bg-studio-900/40 p-8 text-center space-y-3">
                <p className="text-xs text-zinc-400">
                  {normalizedQuery
                    ? "Nenhum efeito corresponde à sua busca."
                    : "Nenhum efeito sonoro em /efeitos ainda."}
                </p>
                {!normalizedQuery && (
                  <button
                    type="button"
                    onClick={() => setDownloadModalOpen(true)}
                    className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-indigo-500/15 hover:bg-indigo-500/25 border border-indigo-400/35 text-indigo-300 text-xs font-medium transition-colors"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>Baixar do MyInstants, YouTube ou Importar</span>
                  </button>
                )}
              </div>
            ) : (
              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-3">
                {efeitos.map((pad) => {
                  const isPlaying = activeSet.has(pad.id);
                  return (
                    <div
                      key={pad.id}
                      onClick={() => void playEffect(pad.id)}
                      role="button"
                      tabIndex={0}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          void playEffect(pad.id);
                        }
                      }}
                      style={
                        {
                          "--pad-glow": `${pad.color}88`,
                          borderColor: isPlaying
                            ? pad.color
                            : "rgba(255,255,255,0.09)",
                        } as React.CSSProperties
                      }
                      className={`group relative rounded-xl bg-studio-900 border p-3.5 min-h-[118px] flex flex-col justify-between cursor-pointer transition-all duration-100 active:scale-[0.97] hover:bg-studio-850 ${
                        isPlaying ? "shadow-pad-active bg-studio-850" : ""
                      }`}
                    >
                      {/* Top Color Accent Strip */}
                      <div
                        className="absolute top-0 left-3 right-3 h-[3px] rounded-b-full transition-opacity"
                        style={{
                          backgroundColor: pad.color,
                          opacity: isPlaying ? 1 : 0.75,
                        }}
                      />

                      {/* Top row: status indicator + edit button */}
                      <div className="flex items-start justify-between gap-2 pt-0.5">
                        <div className="flex items-center gap-1.5 min-w-0">
                          {isPlaying ? (
                            <div
                              className="flex items-end gap-[2px] h-3.5"
                              aria-label="Tocando"
                            >
                              <span
                                className="w-[3px] h-full rounded-full animate-eq-1"
                                style={{ backgroundColor: pad.color }}
                              />
                              <span
                                className="w-[3px] h-full rounded-full animate-eq-2"
                                style={{ backgroundColor: pad.color }}
                              />
                              <span
                                className="w-[3px] h-full rounded-full animate-eq-3"
                                style={{ backgroundColor: pad.color }}
                              />
                            </div>
                          ) : (
                            <span
                              className="w-2 h-2 rounded-full shrink-0"
                              style={{ backgroundColor: pad.color }}
                            />
                          )}
                          {pad.durationMs ? (
                            <span className="text-[10px] font-mono text-zinc-500">
                              {formatDurationMs(pad.durationMs)}
                            </span>
                          ) : null}
                        </div>

                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            setEditingItem(pad);
                          }}
                          title="Configurar cor, ganho, atalho ou excluir"
                          className="p-1 rounded-md text-zinc-500 opacity-70 group-hover:opacity-100 hover:text-zinc-100 hover:bg-white/10 transition-all"
                        >
                          <SlidersHorizontal className="w-3.5 h-3.5" />
                        </button>
                      </div>

                      {/* Pad Name */}
                      <p
                        className="text-xs font-semibold text-zinc-100 line-clamp-2 leading-snug my-2"
                        title={pad.name}
                      >
                        {pad.name}
                      </p>

                      {/* Bottom Metadata: Hotkey + Gain */}
                      <div className="flex items-center justify-between gap-1.5">
                        {pad.hotkey ? (
                          <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-studio-950 border border-white/10 text-[10px] font-mono text-indigo-300 truncate max-w-[115px]">
                            <Keyboard className="w-2.5 h-2.5 shrink-0" />
                            <span className="truncate">
                              {formatShortcutLabel(pad.hotkey)}
                            </span>
                          </span>
                        ) : (
                          <span className="text-[10px] text-zinc-600">
                            Sem atalho
                          </span>
                        )}

                        {Math.abs(pad.gainDb) >= 0.1 && (
                          <span className="text-[10px] font-mono text-zinc-400 shrink-0">
                            {formatDb(pad.gainDb)}
                          </span>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </section>
        )}

        {/* SECTION 2: SONS / BEATS LIST */}
        {(section === "all" || section === "sons") && (
          <section className="space-y-3.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Music2 className="w-4 h-4 text-emerald-400" />
                <h3 className="text-sm font-semibold text-zinc-100">
                  Sons / Beats
                </h3>
                <span className="text-[11px] px-2 py-0.5 rounded-full bg-white/5 text-zinc-400 font-mono">
                  {sons.length}
                </span>
                <span className="hidden sm:inline text-[11px] text-zinc-500">
                  • Reprodução sob demanda • Pronto para Decks A/B
                </span>
              </div>
            </div>

            {sons.length === 0 ? (
              <div className="rounded-2xl border border-dashed border-white/10 bg-studio-900/40 p-8 text-center space-y-3">
                <p className="text-xs text-zinc-400">
                  {normalizedQuery
                    ? "Nenhum som ou beat corresponde à sua busca."
                    : "Nenhum arquivo em /sons ainda."}
                </p>
                {!normalizedQuery && (
                  <button
                    type="button"
                    onClick={() => setDownloadModalOpen(true)}
                    className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-emerald-500/15 hover:bg-emerald-500/25 border border-emerald-400/35 text-emerald-300 text-xs font-medium transition-colors"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>Baixar do YouTube ou Importar Faixa</span>
                  </button>
                )}
              </div>
            ) : (
              <div className="rounded-2xl border border-white/10 bg-studio-900/70 divide-y divide-white/[0.06] overflow-hidden">
                {sons.map((track) => {
                  const isCurrentPreview =
                    voiceState.preview.itemId === track.id;
                  const isPlaying =
                    isCurrentPreview && voiceState.preview.isPlaying;
                  const durationMs = isCurrentPreview
                    ? voiceState.preview.durationMs || track.durationMs || 0
                    : track.durationMs || 0;
                  const positionMs = isCurrentPreview
                    ? voiceState.preview.positionMs
                    : 0;

                  return (
                    <div
                      key={track.id}
                      className={`px-4 py-3 flex flex-col gap-2.5 transition-colors ${
                        isCurrentPreview
                          ? "bg-indigo-500/[0.07]"
                          : "hover:bg-white/[0.02]"
                      }`}
                    >
                      <div className="flex items-center gap-3.5">
                        {/* Play / Pause preview button */}
                        <button
                          type="button"
                          onClick={() => void toggleSongPreview(track.id)}
                          className={`w-9 h-9 rounded-xl flex items-center justify-center shrink-0 transition-colors ${
                            isPlaying
                              ? "bg-indigo-500 text-white shadow-md shadow-indigo-950"
                              : "bg-studio-850 border border-white/10 text-zinc-200 hover:border-indigo-400/50 hover:text-indigo-300"
                          }`}
                          title={isPlaying ? "Pausar preview" : "Ouvir preview"}
                        >
                          {isPlaying ? (
                            <Pause className="w-4 h-4 fill-current" />
                          ) : (
                            <Play className="w-4 h-4 fill-current ml-0.5" />
                          )}
                        </button>

                        {/* Track Info */}
                        <div className="flex-1 min-w-0">
                          <p className="text-xs font-semibold text-zinc-100 truncate">
                            {track.name}
                          </p>
                          <div className="flex items-center gap-2 text-[11px] text-zinc-500 mt-0.5">
                            <span className="font-mono truncate max-w-[220px]">
                              {track.relativePath}
                            </span>
                            <span>•</span>
                            <span className="font-mono">
                              {formatDurationMs(durationMs)}
                            </span>
                            {track.bpm && (
                              <>
                                <span>•</span>
                                <span className="font-mono text-indigo-300">
                                  {Math.round(track.bpm)} BPM
                                </span>
                              </>
                            )}
                          </div>
                        </div>

                        {/* Inline Gain control */}
                        <div className="hidden xl:flex items-center gap-2 w-36 shrink-0">
                          <Volume2 className="w-3.5 h-3.5 text-zinc-500 shrink-0" />
                          <input
                            type="range"
                            min={-24}
                            max={12}
                            step={0.5}
                            value={track.gainDb}
                            onChange={(e) =>
                              void updateSound({
                                id: track.id,
                                gainDb: Number(e.target.value),
                              })
                            }
                            aria-label={`Ganho de ${track.name}`}
                            className="studio-slider flex-1"
                          />
                          <span className="text-[10px] font-mono text-zinc-400 w-12 text-right tabular-nums">
                            {formatDb(track.gainDb)}
                          </span>
                        </div>

                        {/* Prepared Phase 3 DJ Deck Buttons */}
                        <div className="flex items-center gap-1.5 shrink-0">
                          <button
                            type="button"
                            onClick={() => handleSendToDeck("A", track)}
                            title="Carregar no Deck A (Fase 3)"
                            className="px-2.5 py-1.5 rounded-lg bg-cyan-500/10 hover:bg-cyan-500/20 border border-cyan-500/25 text-cyan-300 text-[11px] font-semibold flex items-center gap-1 transition-colors"
                          >
                            <Disc3 className="w-3 h-3" />
                            <span>Deck A</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => handleSendToDeck("B", track)}
                            title="Carregar no Deck B (Fase 3)"
                            className="px-2.5 py-1.5 rounded-lg bg-fuchsia-500/10 hover:bg-fuchsia-500/20 border border-fuchsia-500/25 text-fuchsia-300 text-[11px] font-semibold flex items-center gap-1 transition-colors"
                          >
                            <Disc3 className="w-3 h-3" />
                            <span>Deck B</span>
                          </button>
                        </div>

                        {/* Edit & Delete */}
                        <div className="flex items-center gap-1 shrink-0">
                          <button
                            type="button"
                            onClick={() => setEditingItem(track)}
                            title="Renomear e ajustar ganho"
                            className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/5 transition-colors"
                          >
                            <Pencil className="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => void deleteSound(track.id)}
                            title="Excluir arquivo"
                            className="p-1.5 rounded-lg text-zinc-400 hover:text-rose-400 hover:bg-rose-500/10 transition-colors"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </div>

                      {/* Interactive Preview Seek Bar when active */}
                      {isCurrentPreview && durationMs > 0 && (
                        <div className="flex items-center gap-3 pl-12 pr-1">
                          <span className="text-[10px] font-mono text-indigo-300 w-9 tabular-nums">
                            {formatDurationMs(positionMs)}
                          </span>
                          <input
                            type="range"
                            min={0}
                            max={durationMs}
                            step={100}
                            value={positionMs}
                            onChange={(e) =>
                              void seekPreview(Number(e.target.value))
                            }
                            aria-label="Progresso do preview"
                            className="studio-slider flex-1"
                          />
                          <span className="text-[10px] font-mono text-zinc-500 w-9 text-right tabular-nums">
                            {formatDurationMs(durationMs)}
                          </span>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </section>
        )}
      </div>

      {/* Pad & Track Edit Modal */}
      <PadEditModal item={editingItem} onClose={() => setEditingItem(null)} />
    </div>
  );
};
