import React from "react";
import { ArrowRight, FolderInput, FolderPlus, Loader2, X } from "lucide-react";
import { useAppStore } from "../../store/useAppStore";

export const ChangeLibraryDirModal: React.FC = () => {
  const pendingDir = useAppStore((s) => s.pendingLibraryDir);
  const currentDir = useAppStore((s) => s.config?.libraryDir ?? "");
  const changing = useAppStore((s) => s.changingLibraryDir);
  const cancel = useAppStore((s) => s.cancelPendingLibraryDir);
  const confirm = useAppStore((s) => s.confirmLibraryDirChange);

  if (!pendingDir) return null;

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-lg rounded-2xl bg-studio-900 border border-white/10 shadow-2xl overflow-hidden">
        <div className="px-5 py-4 border-b border-white/10 flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-indigo-500/15 border border-indigo-500/30 flex items-center justify-center text-indigo-400">
              <FolderInput className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">
                Alterar pasta da biblioteca
              </h2>
              <p className="text-[11px] text-zinc-400">
                Como deseja lidar com os arquivos já existentes?
              </p>
            </div>
          </div>
          <button
            type="button"
            disabled={changing}
            onClick={cancel}
            className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/5 disabled:opacity-40"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4">
          <div className="rounded-xl bg-studio-950 border border-white/10 p-3.5 space-y-2 text-xs">
            <div>
              <span className="text-[10px] uppercase tracking-wider text-zinc-500">
                Pasta atual
              </span>
              <p className="font-mono text-zinc-300 break-all mt-0.5">
                {currentDir}
              </p>
            </div>
            <div className="flex justify-center text-zinc-600">
              <ArrowRight className="w-3.5 h-3.5 rotate-90" />
            </div>
            <div>
              <span className="text-[10px] uppercase tracking-wider text-indigo-400">
                Nova pasta selecionada
              </span>
              <p className="font-mono text-indigo-200 break-all mt-0.5">
                {pendingDir}
              </p>
            </div>
          </div>

          <p className="text-xs text-zinc-400 leading-relaxed">
            As subpastas{" "}
            <code className="px-1.5 py-0.5 rounded bg-white/5 text-zinc-200">
              /efeitos
            </code>{" "}
            e{" "}
            <code className="px-1.5 py-0.5 rounded bg-white/5 text-zinc-200">
              /sons
            </code>{" "}
            serão garantidas automaticamente no novo diretório, mantendo todos os
            caminhos relativos em{" "}
            <code className="text-zinc-300">library.json</code>.
          </p>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-1">
            <button
              type="button"
              disabled={changing}
              onClick={() => void confirm(true)}
              className="flex flex-col items-start gap-1.5 p-3.5 rounded-xl bg-indigo-500/15 hover:bg-indigo-500/25 border border-indigo-400/40 text-left transition-colors disabled:opacity-50"
            >
              <div className="flex items-center gap-2 text-indigo-300 font-semibold text-xs">
                {changing ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <FolderInput className="w-4 h-4" />
                )}
                <span>Mover arquivos existentes</span>
              </div>
              <span className="text-[11px] text-zinc-400 leading-snug">
                Transfere todos os áudios de /efeitos e /sons para a nova pasta
                e preserva atalhos e cores.
              </span>
            </button>

            <button
              type="button"
              disabled={changing}
              onClick={() => void confirm(false)}
              className="flex flex-col items-start gap-1.5 p-3.5 rounded-xl bg-studio-850 hover:bg-studio-800 border border-white/10 text-left transition-colors disabled:opacity-50"
            >
              <div className="flex items-center gap-2 text-zinc-200 font-semibold text-xs">
                <FolderPlus className="w-4 h-4 text-zinc-400" />
                <span>Apenas novos downloads</span>
              </div>
              <span className="text-[11px] text-zinc-400 leading-snug">
                Mantém os arquivos antigos intocados e usa o novo local para a
                biblioteca daqui em diante.
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
