import React, { useEffect, useState } from "react";
import {
  Keyboard,
  RotateCcw,
  Save,
  Trash2,
  Volume2,
  X,
} from "lucide-react";
import {
  formatDb,
  formatShortcutLabel,
  keyboardEventToShortcut,
  PAD_COLOR_SWATCHES,
} from "../../lib/tauri";
import { useAppStore } from "../../store/useAppStore";
import type { SoundItem } from "../../types";

interface PadEditModalProps {
  item: SoundItem | null;
  onClose: () => void;
}

export const PadEditModal: React.FC<PadEditModalProps> = ({
  item,
  onClose,
}) => {
  const updateSound = useAppStore((s) => s.updateSound);
  const setSoundHotkey = useAppStore((s) => s.setSoundHotkey);
  const deleteSound = useAppStore((s) => s.deleteSound);

  const [name, setName] = useState("");
  const [gainDb, setGainDb] = useState(0);
  const [color, setColor] = useState("#6366f1");
  const [hotkey, setHotkey] = useState<string | null>(null);
  const [recordingHotkey, setRecordingHotkey] = useState(false);
  const [saving, setSaving] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);

  useEffect(() => {
    if (!item) return;
    setName(item.name);
    setGainDb(item.gainDb);
    setColor(item.color);
    setHotkey(item.hotkey);
    setRecordingHotkey(false);
    setConfirmDelete(false);
  }, [item]);

  useEffect(() => {
    if (!recordingHotkey || !item) return;

    const handleKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.code === "Escape") {
        setRecordingHotkey(false);
        return;
      }

      const shortcut = keyboardEventToShortcut(e);
      if (shortcut) {
        setRecordingHotkey(false);
        setHotkey(shortcut);
      }
    };

    window.addEventListener("keydown", handleKeyDown, true);
    return () => window.removeEventListener("keydown", handleKeyDown, true);
  }, [recordingHotkey, item]);

  if (!item) return null;

  const isEffect = item.category === "efeitos";

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);

    await updateSound({
      id: item.id,
      name: name.trim() || item.name,
      gainDb,
      color,
    });

    if (isEffect && hotkey !== item.hotkey) {
      await setSoundHotkey(item.id, hotkey);
    }

    setSaving(false);
    onClose();
  };

  const handleDelete = async () => {
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
    await deleteSound(item.id);
    onClose();
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-md rounded-2xl bg-studio-900 border border-white/10 shadow-2xl overflow-hidden">
        <div className="px-5 py-4 border-b border-white/10 flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold text-zinc-100">
              {isEffect ? "Configurar Pad de Efeito" : "Configurar Som / Beat"}
            </h2>
            <p className="text-[11px] font-mono text-zinc-500 truncate max-w-[300px]">
              {item.relativePath}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/5"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form onSubmit={(e) => void handleSave(e)} className="p-5 space-y-5">
          {/* Display Name */}
          <div className="space-y-1.5">
            <label className="text-xs font-medium text-zinc-300">
              Nome exibido
            </label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Nome do som"
              className="w-full px-3 py-2 rounded-lg bg-studio-950 border border-white/10 text-sm text-zinc-100 focus:outline-none focus:border-indigo-500"
            />
          </div>

          {/* Individual Gain */}
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label className="text-xs font-medium text-zinc-300 flex items-center gap-1.5">
                <Volume2 className="w-3.5 h-3.5 text-indigo-400" />
                <span>Ganho individual</span>
              </label>
              <div className="flex items-center gap-2">
                <span className="text-xs font-mono text-zinc-200 tabular-nums">
                  {formatDb(gainDb)}
                </span>
                <button
                  type="button"
                  onClick={() => setGainDb(0)}
                  title="Resetar ganho para 0 dB"
                  className="p-1 rounded text-zinc-500 hover:text-zinc-200 hover:bg-white/5"
                >
                  <RotateCcw className="w-3 h-3" />
                </button>
              </div>
            </div>
            <input
              type="range"
              min={-24}
              max={12}
              step={0.5}
              value={gainDb}
              onChange={(e) => setGainDb(Number(e.target.value))}
              className="studio-slider w-full"
            />
            <div className="flex justify-between text-[10px] font-mono text-zinc-500">
              <span>-24 dB</span>
              <span>0 dB</span>
              <span>+12 dB</span>
            </div>
          </div>

          {/* Pad Color (SFX) */}
          {isEffect && (
            <div className="space-y-2">
              <label className="text-xs font-medium text-zinc-300">
                Cor do Pad
              </label>
              <div className="flex items-center gap-2 flex-wrap">
                {PAD_COLOR_SWATCHES.map((swatch) => (
                  <button
                    key={swatch}
                    type="button"
                    onClick={() => setColor(swatch)}
                    style={{ backgroundColor: swatch }}
                    className={`w-7 h-7 rounded-lg transition-transform ${
                      color.toLowerCase() === swatch.toLowerCase()
                        ? "ring-2 ring-white scale-110"
                        : "opacity-75 hover:opacity-100"
                    }`}
                    title={swatch}
                  />
                ))}
                <input
                  type="color"
                  value={color}
                  onChange={(e) => setColor(e.target.value)}
                  className="w-7 h-7 rounded-lg bg-transparent border border-white/20 cursor-pointer"
                  title="Cor personalizada"
                />
              </div>
            </div>
          )}

          {/* Global Keyboard Hotkey Recorder (SFX) */}
          {isEffect && (
            <div className="space-y-2">
              <label className="text-xs font-medium text-zinc-300 flex items-center gap-1.5">
                <Keyboard className="w-3.5 h-3.5 text-indigo-400" />
                <span>Atalho global de teclado (Windows)</span>
              </label>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setRecordingHotkey((prev) => !prev)}
                  className={`flex-1 px-3 py-2.5 rounded-lg border text-xs font-mono transition-all ${
                    recordingHotkey
                      ? "bg-indigo-500/20 border-indigo-400 text-indigo-200 animate-pulse"
                      : "bg-studio-950 border-white/10 text-zinc-200 hover:border-white/25"
                  }`}
                >
                  {recordingHotkey
                    ? "Pressione a combinação de teclas (Esc cancela)..."
                    : hotkey
                    ? formatShortcutLabel(hotkey)
                    : "Clique para gravar atalho global"}
                </button>
                {hotkey && !recordingHotkey && (
                  <button
                    type="button"
                    onClick={() => setHotkey(null)}
                    className="px-2.5 py-2.5 rounded-lg bg-studio-850 hover:bg-studio-800 border border-white/10 text-xs text-zinc-400 hover:text-zinc-100"
                  >
                    Limpar
                  </button>
                )}
              </div>
              <p className="text-[11px] text-zinc-500">
                Funciona mesmo com o OpenSound minimizado ou durante jogos em
                tela cheia.
              </p>
            </div>
          )}

          {/* Footer actions */}
          <div className="pt-2 border-t border-white/10 flex items-center justify-between gap-3">
            <button
              type="button"
              onClick={() => void handleDelete()}
              className={`flex items-center gap-1.5 px-3 py-2 rounded-lg text-xs font-medium transition-colors ${
                confirmDelete
                  ? "bg-rose-600 text-white hover:bg-rose-500"
                  : "bg-rose-500/10 text-rose-400 hover:bg-rose-500/20 border border-rose-500/20"
              }`}
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>{confirmDelete ? "Confirmar exclusão" : "Excluir"}</span>
            </button>

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={onClose}
                className="px-3.5 py-2 rounded-lg text-xs font-medium text-zinc-400 hover:text-zinc-100 hover:bg-white/5"
              >
                Cancelar
              </button>
              <button
                type="submit"
                disabled={saving}
                className="flex items-center gap-1.5 px-4 py-2 rounded-lg bg-indigo-500 hover:bg-indigo-400 text-white text-xs font-semibold disabled:opacity-50"
              >
                <Save className="w-3.5 h-3.5" />
                <span>Salvar</span>
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
};
