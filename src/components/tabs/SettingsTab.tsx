import React, { useEffect } from "react";
import {
  CheckCircle2,
  Cpu,
  Download,
  ExternalLink,
  FolderCog,
  HardDrive,
  Loader2,
  RefreshCw,
  ShieldCheck,
  Speaker,
  XCircle,
} from "lucide-react";
import { useAppStore } from "../../store/useAppStore";

export const SettingsTab: React.FC = () => {
  const config = useAppStore((s) => s.config);
  const items = useAppStore((s) => s.items);
  const devices = useAppStore((s) => s.devices);
  const activeDeviceName = useAppStore((s) => s.activeDeviceName);
  const binaryStatus = useAppStore((s) => s.binaryStatus);
  const binaryProgress = useAppStore((s) => s.binaryProgress);
  const installingBinaries = useAppStore((s) => s.installingBinaries);

  const pickLibraryDirectory = useAppStore((s) => s.pickLibraryDirectory);
  const openLibraryInExplorer = useAppStore((s) => s.openLibraryInExplorer);
  const checkBinaries = useAppStore((s) => s.checkBinaries);
  const installBinaries = useAppStore((s) => s.installBinaries);
  const setOutputDevice = useAppStore((s) => s.setOutputDevice);
  const refreshDevices = useAppStore((s) => s.refreshDevices);

  useEffect(() => {
    void checkBinaries();
  }, [checkBinaries]);

  const sfxCount = items.filter((i) => i.category === "efeitos").length;
  const songsCount = items.filter((i) => i.category === "sons").length;
  const missingAnyBinary =
    binaryStatus !== null &&
    (!binaryStatus.ytDlpInstalled || !binaryStatus.ffmpegInstalled);

  return (
    <div className="h-full overflow-y-auto p-6">
      <div className="max-w-4xl mx-auto space-y-6">
        <div>
          <h2 className="text-base font-semibold text-zinc-100">
            Configurações do OpenSound
          </h2>
          <p className="text-xs text-zinc-400 mt-0.5">
            Gerencie a pasta da biblioteca viva, binários de download e o motor
            de áudio de baixa latência.
          </p>
        </div>

        {/* CARD 1: Biblioteca Viva & Pasta de Downloads */}
        <section className="rounded-2xl bg-studio-900/90 border border-white/10 p-5 space-y-4">
          <div className="flex items-start justify-between gap-4">
            <div className="flex items-center gap-3">
              <div className="w-9 h-9 rounded-xl bg-indigo-500/15 border border-indigo-400/30 flex items-center justify-center text-indigo-400">
                <FolderCog className="w-4 h-4" />
              </div>
              <div>
                <h3 className="text-sm font-semibold text-zinc-100">
                  Pasta da Biblioteca & Monitoramento em Tempo Real
                </h3>
                <p className="text-xs text-zinc-400">
                  Qualquer arquivo <code>.mp3</code>, <code>.wav</code>,{" "}
                  <code>.ogg</code> ou <code>.flac</code> adicionado manualmente
                  em <code>/efeitos</code> ou <code>/sons</code> aparece
                  instantaneamente.
                </p>
              </div>
            </div>

            <span className="shrink-0 inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-emerald-500/10 border border-emerald-500/25 text-emerald-400 text-[11px] font-medium">
              <span className="w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />
              Watcher ativo
            </span>
          </div>

          <div className="rounded-xl bg-studio-950 border border-white/10 p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
            <div className="min-w-0">
              <span className="text-[10px] uppercase tracking-wider text-zinc-500">
                Diretório atual (salvo em %APPDATA%\OpenSound\config.json)
              </span>
              <p className="font-mono text-xs text-zinc-100 break-all mt-0.5">
                {config?.libraryDir ?? "Carregando..."}
              </p>
            </div>
            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onClick={() => void pickLibraryDirectory()}
                className="px-3.5 py-2 rounded-lg bg-indigo-500 hover:bg-indigo-400 text-white text-xs font-semibold transition-colors"
              >
                Alterar pasta...
              </button>
              <button
                type="button"
                onClick={() => void openLibraryInExplorer()}
                className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-studio-850 hover:bg-studio-800 border border-white/10 text-zinc-200 text-xs font-medium transition-colors"
              >
                <ExternalLink className="w-3.5 h-3.5" />
                <span>Abrir pasta no Explorador</span>
              </button>
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
            <div className="rounded-xl bg-studio-950/70 border border-white/5 p-3">
              <p className="text-[11px] text-zinc-500">Subpasta /efeitos</p>
              <p className="text-sm font-semibold text-zinc-100 mt-0.5">
                {sfxCount} pad(s) em RAM
              </p>
            </div>
            <div className="rounded-xl bg-studio-950/70 border border-white/5 p-3">
              <p className="text-[11px] text-zinc-500">Subpasta /sons</p>
              <p className="text-sm font-semibold text-zinc-100 mt-0.5">
                {songsCount} faixa(s) / beat(s)
              </p>
            </div>
            <div className="rounded-xl bg-studio-950/70 border border-white/5 p-3">
              <p className="text-[11px] text-zinc-500">Metadados portáteis</p>
              <p className="text-xs font-mono text-indigo-300 mt-1">
                library.json (caminhos relativos)
              </p>
            </div>
          </div>
        </section>

        {/* CARD 2: Binários Externos (yt-dlp & ffmpeg) */}
        <section className="rounded-2xl bg-studio-900/90 border border-white/10 p-5 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-3">
              <div className="w-9 h-9 rounded-xl bg-amber-500/15 border border-amber-400/30 flex items-center justify-center text-amber-400">
                <HardDrive className="w-4 h-4" />
              </div>
              <div>
                <h3 className="text-sm font-semibold text-zinc-100">
                  Binários de Download (YouTube & Recorte)
                </h3>
                <p className="text-xs text-zinc-400">
                  Verifica <code>yt-dlp.exe</code> e <code>ffmpeg.exe</code> em{" "}
                  <code>%APPDATA%\OpenSound\bin\</code> ou no{" "}
                  <code>PATH</code> do Windows.
                </p>
              </div>
            </div>

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => void checkBinaries()}
                className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-studio-850 hover:bg-studio-800 border border-white/10 text-zinc-300 text-xs font-medium"
              >
                <RefreshCw className="w-3.5 h-3.5" />
                <span>Verificar</span>
              </button>

              {missingAnyBinary && (
                <button
                  type="button"
                  disabled={installingBinaries}
                  onClick={() => void installBinaries()}
                  className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-amber-500 hover:bg-amber-400 text-studio-950 text-xs font-semibold disabled:opacity-60"
                >
                  {installingBinaries ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Download className="w-3.5 h-3.5" />
                  )}
                  <span>
                    {installingBinaries
                      ? "Instalando..."
                      : "Instalar automaticamente"}
                  </span>
                </button>
              )}
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            {/* yt-dlp card */}
            <div className="rounded-xl bg-studio-950 border border-white/10 p-3.5 flex items-start gap-3">
              {binaryStatus?.ytDlpInstalled ? (
                <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
              ) : (
                <XCircle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
              )}
              <div className="min-w-0">
                <p className="text-xs font-semibold text-zinc-100">
                  yt-dlp.exe{" "}
                  <span
                    className={`ml-1.5 text-[10px] font-medium px-1.5 py-0.5 rounded ${
                      binaryStatus?.ytDlpInstalled
                        ? "bg-emerald-500/15 text-emerald-300"
                        : "bg-amber-500/15 text-amber-300"
                    }`}
                  >
                    {binaryStatus?.ytDlpInstalled ? "Instalado" : "Ausente"}
                  </span>
                </p>
                <p className="text-[11px] font-mono text-zinc-500 break-all mt-1">
                  {binaryStatus?.ytDlpPath ??
                    "Clique em 'Instalar automaticamente' para baixar a build oficial."}
                </p>
              </div>
            </div>

            {/* ffmpeg card */}
            <div className="rounded-xl bg-studio-950 border border-white/10 p-3.5 flex items-start gap-3">
              {binaryStatus?.ffmpegInstalled ? (
                <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
              ) : (
                <XCircle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
              )}
              <div className="min-w-0">
                <p className="text-xs font-semibold text-zinc-100">
                  ffmpeg.exe{" "}
                  <span
                    className={`ml-1.5 text-[10px] font-medium px-1.5 py-0.5 rounded ${
                      binaryStatus?.ffmpegInstalled
                        ? "bg-emerald-500/15 text-emerald-300"
                        : "bg-amber-500/15 text-amber-300"
                    }`}
                  >
                    {binaryStatus?.ffmpegInstalled ? "Instalado" : "Ausente"}
                  </span>
                </p>
                <p className="text-[11px] font-mono text-zinc-500 break-all mt-1">
                  {binaryStatus?.ffmpegPath ??
                    "Necessário para conversão MP3 e recortes de início/fim no YouTube."}
                </p>
              </div>
            </div>
          </div>

          {installingBinaries && binaryProgress && (
            <div className="rounded-xl bg-studio-950 border border-amber-500/30 p-3.5 space-y-1.5">
              <div className="flex justify-between text-xs">
                <span className="text-amber-200">{binaryProgress.message}</span>
                <span className="font-mono text-amber-300">
                  {Math.round(binaryProgress.percent)}%
                </span>
              </div>
              <div className="w-full h-1.5 rounded-full bg-white/10 overflow-hidden">
                <div
                  className="h-full bg-amber-400 transition-all duration-200"
                  style={{ width: `${Math.max(4, binaryProgress.percent)}%` }}
                />
              </div>
            </div>
          )}
        </section>

        {/* CARD 3: Motor de Áudio & Dispositivo */}
        <section className="rounded-2xl bg-studio-900/90 border border-white/10 p-5 space-y-4">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-emerald-500/15 border border-emerald-400/30 flex items-center justify-center text-emerald-400">
              <Cpu className="w-4 h-4" />
            </div>
            <div>
              <h3 className="text-sm font-semibold text-zinc-100">
                Motor de Áudio Polifônico (CPAL + Symphonia)
              </h3>
              <p className="text-xs text-zinc-400">
                Pipeline interno padronizado em 48.000 Hz, 32-bit float, estéreo
                com limitador suave no barramento master.
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <div className="flex items-center gap-2 flex-1 min-w-[260px]">
              <Speaker className="w-4 h-4 text-zinc-400 shrink-0" />
              <select
                value={activeDeviceName ?? ""}
                onChange={(e) => void setOutputDevice(e.target.value)}
                className="flex-1 bg-studio-950 border border-white/10 rounded-lg px-3 py-2 text-xs text-zinc-100 focus:outline-none focus:border-indigo-500"
              >
                {devices.map((dev) => (
                  <option key={dev.name} value={dev.name}>
                    {dev.isDefault ? `★ ${dev.name} (Padrão)` : dev.name}
                  </option>
                ))}
              </select>
            </div>
            <button
              type="button"
              onClick={() => void refreshDevices()}
              className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-studio-850 hover:bg-studio-800 border border-white/10 text-xs text-zinc-300"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              <span>Atualizar dispositivos</span>
            </button>
          </div>
        </section>

        {/* CARD 4: About */}
        <section className="rounded-2xl bg-studio-900/50 border border-white/5 px-5 py-4 flex flex-wrap items-center justify-between gap-3 text-xs text-zinc-400">
          <div className="flex items-center gap-2">
            <ShieldCheck className="w-4 h-4 text-indigo-400" />
            <span>
              <strong className="text-zinc-200">OpenSound v0.1.0</strong>{" "}
              (Fase 1) • Identificador{" "}
              <code className="text-zinc-300">dev.opensound.app</code>
            </span>
          </div>
          <span>Software livre sob licença MIT</span>
        </section>
      </div>
    </div>
  );
};
