import React, { useEffect, useState } from "react";
import {
  Keyboard,
  RotateCcw,
  Save,
  Trash2,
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
import { StudioFader } from "../studio/StudioFader";
import { StudioKnob } from "../studio/StudioKnob";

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
  const setItemLiveGain = useAppStore((s) => s.setItemLiveGain);
  const deleteSound = useAppStore((s) => s.deleteSound);

  const [name, setName] = useState("");
  const [gainDb, setGainDb] = useState(0);
  const [color, setColor] = useState<string>("#F59E0B");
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

  const handleGainChange = (nextDb: number) => {
    setGainDb(nextDb);
    setItemLiveGain(item.id, nextDb);
  };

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
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Configurar item de áudio"
      className="fixed inset-0 z-50 bg-black/80 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-md rounded-[4px] bg-chassis-900 border border-chassis-600 shadow-2xl overflow-hidden">
        <div className="px-4 py-3 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between">
          <div className="min-w-0">
            <h2 className="text-[13px] font-semibold text-ink-primary">
              {isEffect ? "Propriedades do Pad (SFX)" : "Propriedades da Faixa"}
            </h2>
            <p className="text-[10px] font-mono text-ink-muted truncate max-w-[320px] mt-0.5">
              {item.relativePath}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Fechar"
            className="p-1.5 rounded-[3px] text-ink-muted hover:text-ink-primary hover:bg-chassis-800"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form onSubmit={(e) => void handleSave(e)} className="p-4 space-y-4">
          {/* Display Name */}
          <div className="space-y-1">
            <label className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-secondary">
              Nome exibido
            </label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Nome do som"
              className="w-full px-2.5 py-2 rounded-[3px] bg-well border border-chassis-700 text-[13px] text-ink-primary focus:outline-none focus:border-signal-amber"
            />
          </div>

          {/* Individual Trim Gain (StudioKnob + StudioFader) */}
          <div className="rounded-[3px] bg-chassis-950 border border-chassis-700 p-3 space-y-2.5">
            <div className="flex items-center justify-between">
              <span className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-secondary">
                Ganho Individual (Trim)
              </span>
              <div className="flex items-center gap-1.5">
                <span className="text-[12px] font-mono tabular-nums text-signal-amber">
                  {formatDb(gainDb)}
                </span>
                <button
                  type="button"
                  onClick={() => handleGainChange(0)}
                  title="Resetar ganho para 0.0 dB"
                  className="p-1 rounded-[2px] text-ink-muted hover:text-ink-primary hover:bg-chassis-800"
                >
                  <RotateCcw className="w-3 h-3" />
                </button>
              </div>
            </div>

            <div className="flex items-center gap-3">
              <StudioKnob
                value={gainDb}
                min={-24}
                max={12}
                step={0.5}
                defaultValue={0}
                bipolarCenter={0}
                size={42}
                label="Potenciômetro de ganho individual"
                onChange={handleGainChange}
              />
              <div className="flex-1 space-y-1">
                <StudioFader
                  value={gainDb}
                  min={-24}
                  max={12}
                  step={0.5}
                  defaultValue={0}
                  unityValue={0}
                  orientation="horizontal"
                  label="Fader de ganho individual"
                  accentColor={gainDb > 0 ? "#F59E0B" : "#38BDF8"}
                  onChange={handleGainChange}
                />
                <div className="flex justify-between text-[9px] font-mono tabular-nums text-ink-muted">
                  <span>-24 dB</span>
                  <span>0 dB</span>
                  <span>+12 dB</span>
                </div>
              </div>
            </div>
          </div>

          {/* Pad LED Color (SFX) */}
          {isEffect && (
            <div className="space-y-1.5">
              <label className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-secondary">
                Cor do LED do Pad
              </label>
              <div className="flex items-center gap-1.5 flex-wrap">
                {PAD_COLOR_SWATCHES.map((swatch) => (
                  <button
                    key={swatch}
                    type="button"
                    onClick={() => setColor(swatch)}
                    style={{ backgroundColor: swatch }}
                    className={`w-6 h-6 rounded-[2px] border ${
                      color.toLowerCase() === swatch.toLowerCase()
                        ? "border-ink-primary ring-1 ring-ink-primary"
                        : "border-chassis-700 opacity-75 hover:opacity-100"
                    }`}
                    title={swatch}
                  />
                ))}
                <input
                  type="color"
                  value={color}
                  onChange={(e) => setColor(e.target.value)}
                  className="w-6 h-6 rounded-[2px] bg-well border border-chassis-600 cursor-pointer"
                  title="Cor personalizada"
                />
              </div>
            </div>
          )}

          {/* Global Keyboard Hotkey Recorder (SFX) */}
          {isEffect && (
            <div className="space-y-1.5">
              <label className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-secondary flex items-center gap-1.5">
                <Keyboard className="w-3 h-3 text-signal-amber" />
                <span>Atalho Global do Windows</span>
              </label>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setRecordingHotkey((prev) => !prev)}
                  className={`flex-1 px-3 py-2 rounded-[3px] border text-[12px] font-mono ${
                    recordingHotkey
                      ? "bg-chassis-800 border-signal-amber text-signal-amber"
                      : "bg-well border-chassis-700 text-ink-primary hover:border-chassis-600"
                  }`}
                >
                  {recordingHotkey
                    ? "Pressione a combinação (Esc cancela)..."
                    : hotkey
                    ? formatShortcutLabel(hotkey)
                    : "Clique para atribuir tecla"}
                </button>
                {hotkey && !recordingHotkey && (
                  <button
                    type="button"
                    onClick={() => setHotkey(null)}
                    className="px-2.5 py-2 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[11px] text-ink-secondary hover:text-ink-primary"
                  >
                    Limpar
                  </button>
                )}
              </div>
              <p className="text-[11px] text-ink-muted">
                Dispara mesmo com o OpenSound minimizado ou sobre jogos em tela
                cheia.
              </p>
            </div>
          )}

          {/* Footer actions */}
          <div className="pt-3 border-t border-chassis-700 flex items-center justify-between gap-3">
            <button
              type="button"
              onClick={() => void handleDelete()}
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-[3px] text-[12px] font-medium border ${
                confirmDelete
                  ? "bg-signal-red border-signal-red text-ink-primary"
                  : "bg-chassis-950 border-signal-red/40 text-signal-red hover:bg-signal-red/15"
              }`}
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>{confirmDelete ? "Confirmar exclusão" : "Excluir"}</span>
            </button>

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={onClose}
                className="px-3 py-1.5 rounded-[3px] text-[12px] text-ink-secondary hover:text-ink-primary hover:bg-chassis-800"
              >
                Cancelar
              </button>
              <button
                type="submit"
                disabled={saving}
                className="flex items-center gap-1.5 px-4 py-1.5 rounded-[3px] bg-signal-amber hover:bg-[#fbbf24] text-chassis-950 text-[12px] font-semibold disabled:opacity-50"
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
