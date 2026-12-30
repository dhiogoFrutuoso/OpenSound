import React from "react";
import { ArrowDown, FolderInput, FolderPlus, Loader2, X } from "lucide-react";
import { useAppStore } from "../../store/useAppStore";

export const ChangeLibraryDirModal: React.FC = () => {
  const pendingDir = useAppStore((s) => s.pendingLibraryDir);
  const currentDir = useAppStore((s) => s.config?.libraryDir ?? "");
  const changing = useAppStore((s) => s.changingLibraryDir);
  const cancel = useAppStore((s) => s.cancelPendingLibraryDir);
  const confirm = useAppStore((s) => s.confirmLibraryDirChange);

  if (!pendingDir) return null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Alterar pasta da biblioteca"
      className="fixed inset-0 z-50 bg-black/80 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-lg rounded-[4px] bg-chassis-900 border border-chassis-600 shadow-2xl overflow-hidden">
        <div className="px-4 py-3 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-[3px] bg-chassis-800 border border-chassis-600 flex items-center justify-center text-signal-amber">
              <FolderInput className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-[13px] font-semibold text-ink-primary">
                Alterar Pasta da Biblioteca
              </h2>
              <p className="text-[11px] text-ink-muted">
                Escolha o comportamento para os arquivos de áudio atuais.
              </p>
            </div>
          </div>
          <button
            type="button"
            disabled={changing}
            onClick={cancel}
            aria-label="Fechar"
            className="p-1.5 rounded-[3px] text-ink-muted hover:text-ink-primary hover:bg-chassis-800 disabled:opacity-40"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-4">
          <div className="rounded-[3px] bg-well border border-chassis-700 p-3 space-y-2 text-[11px]">
            <div>
              <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-muted">
                Diretório Atual
              </span>
              <p className="font-mono text-ink-secondary break-all mt-0.5">
                {currentDir}
              </p>
            </div>
            <div className="flex justify-center text-ink-muted">
              <ArrowDown className="w-3.5 h-3.5" />
            </div>
            <div>
              <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-signal-amber">
                Novo Diretório
              </span>
              <p className="font-mono text-ink-primary break-all mt-0.5">
                {pendingDir}
              </p>
            </div>
          </div>

          <p className="text-[12px] text-ink-secondary leading-relaxed">
            As subpastas{" "}
            <code className="font-mono text-ink-primary">/efeitos</code> e{" "}
            <code className="font-mono text-ink-primary">/sons</code> serão
            criadas automaticamente no destino, preservando os caminhos
            relativos de{" "}
            <code className="font-mono text-ink-primary">library.json</code>.
          </p>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <button
              type="button"
              disabled={changing}
              onClick={() => void confirm(true)}
              className="flex flex-col items-start gap-1.5 p-3 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-signal-amber/60 text-left disabled:opacity-50"
            >
              <div className="flex items-center gap-2 text-signal-amber font-semibold text-[12px]">
                {changing ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <FolderInput className="w-4 h-4" />
                )}
                <span>Mover arquivos existentes</span>
              </div>
              <span className="text-[11px] text-ink-secondary leading-snug">
                Transfere todos os áudios de /efeitos e /sons para o novo local
                mantendo atalhos, ganhos e cores.
              </span>
            </button>

            <button
              type="button"
              disabled={changing}
              onClick={() => void confirm(false)}
              className="flex flex-col items-start gap-1.5 p-3 rounded-[3px] bg-chassis-950 hover:bg-chassis-800 border border-chassis-700 text-left disabled:opacity-50"
            >
              <div className="flex items-center gap-2 text-ink-primary font-semibold text-[12px]">
                <FolderPlus className="w-4 h-4 text-ink-secondary" />
                <span>Apenas novos downloads</span>
              </div>
              <span className="text-[11px] text-ink-secondary leading-snug">
                Mantém a pasta anterior intacta e passa a monitorar apenas o
                novo diretório.
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
