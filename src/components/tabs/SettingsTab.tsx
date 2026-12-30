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
    <div className="h-full overflow-y-auto p-4">
      <div className="max-w-4xl mx-auto space-y-4">
        <div className="border-b border-chassis-700 pb-2.5 flex items-baseline justify-between gap-4">
          <div>
            <h1 className="text-[14px] font-semibold text-ink-primary">
              Configurações do Sistema
            </h1>
            <p className="text-[12px] text-ink-muted mt-0.5">
              Diretório da biblioteca viva, binários de extração e motor de
              áudio lock-free.
            </p>
          </div>
          <span className="text-[10px] font-mono text-ink-muted">
            %APPDATA%\OpenSound\
          </span>
        </div>

        {/* MODULE 1: Live Library Directory & Watcher */}
        <section className="rounded-[4px] bg-chassis-900 border border-chassis-700 overflow-hidden">
          <div className="px-4 py-2.5 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <FolderCog className="w-3.5 h-3.5 text-signal-amber" />
              <h2 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                Biblioteca Viva e Monitoramento
              </h2>
            </div>

            <div className="flex items-center gap-1.5 text-[10px] font-mono text-signal-green">
              <span className="w-1.5 h-1.5 rounded-full bg-signal-green" />
              <span>WATCHER ATIVO</span>
            </div>
          </div>

          <div className="p-4 space-y-3">
            <div className="rounded-[3px] bg-well border border-chassis-700 p-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="min-w-0">
                <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-muted">
                  Diretório da Biblioteca (config.json)
                </span>
                <p className="font-mono text-[12px] text-ink-primary break-all mt-0.5">
                  {config?.libraryDir ?? "Carregando..."}
                </p>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  type="button"
                  onClick={() => void pickLibraryDirectory()}
                  className="px-3 py-1.5 rounded-[3px] bg-signal-amber hover:bg-[#fbbf24] text-chassis-950 text-[12px] font-semibold"
                >
                  Alterar pasta...
                </button>
                <button
                  type="button"
                  onClick={() => void openLibraryInExplorer()}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-ink-primary text-[12px] font-medium"
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                  <span>Abrir pasta</span>
                </button>
              </div>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
              <div className="rounded-[3px] bg-chassis-950 border border-chassis-700 p-2.5">
                <p className="text-[10px] font-mono uppercase text-ink-muted">
                  /efeitos (RAM)
                </p>
                <p className="text-[14px] font-mono tabular-nums font-semibold text-ink-primary mt-0.5">
                  {sfxCount} pad(s)
                </p>
              </div>
              <div className="rounded-[3px] bg-chassis-950 border border-chassis-700 p-2.5">
                <p className="text-[10px] font-mono uppercase text-ink-muted">
                  /sons (Streaming)
                </p>
                <p className="text-[14px] font-mono tabular-nums font-semibold text-ink-primary mt-0.5">
                  {songsCount} faixa(s)
                </p>
              </div>
              <div className="rounded-[3px] bg-chassis-950 border border-chassis-700 p-2.5">
                <p className="text-[10px] font-mono uppercase text-ink-muted">
                  Metadados Portáteis
                </p>
                <p className="text-[11px] font-mono text-signal-blue mt-1">
                  library.json (relativo)
                </p>
              </div>
            </div>

            <p className="text-[11px] text-ink-muted">
              Arquivos <code className="font-mono text-ink-secondary">.mp3</code>
              , <code className="font-mono text-ink-secondary">.wav</code>,{" "}
              <code className="font-mono text-ink-secondary">.ogg</code> e{" "}
              <code className="font-mono text-ink-secondary">.flac</code>{" "}
              colocados manualmente em{" "}
              <code className="font-mono text-ink-secondary">/efeitos</code> ou{" "}
              <code className="font-mono text-ink-secondary">/sons</code> são
              sincronizados automaticamente.
            </p>
          </div>
        </section>

        {/* MODULE 2: External CLI Binaries */}
        <section className="rounded-[4px] bg-chassis-900 border border-chassis-700 overflow-hidden">
          <div className="px-4 py-2.5 border-b border-chassis-700 bg-chassis-950 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <HardDrive className="w-3.5 h-3.5 text-signal-blue" />
              <h2 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                Binários de Extração (yt-dlp &amp; FFmpeg)
              </h2>
            </div>

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => void checkBinaries()}
                className="flex items-center gap-1.5 px-2.5 py-1 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-ink-secondary hover:text-ink-primary text-[11px] font-medium"
              >
                <RefreshCw className="w-3 h-3" />
                <span>Verificar</span>
              </button>

              {missingAnyBinary && (
                <button
                  type="button"
                  disabled={installingBinaries}
                  onClick={() => void installBinaries()}
                  className="flex items-center gap-1.5 px-3 py-1 rounded-[3px] bg-signal-amber hover:bg-[#fbbf24] text-chassis-950 text-[11px] font-semibold disabled:opacity-50"
                >
                  {installingBinaries ? (
                    <Loader2 className="w-3 h-3 animate-spin" />
                  ) : (
                    <Download className="w-3 h-3" />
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

          <div className="p-4 space-y-3">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
              {/* yt-dlp */}
              <div className="rounded-[3px] bg-well border border-chassis-700 p-3 flex items-start gap-2.5">
                {binaryStatus?.ytDlpInstalled ? (
                  <CheckCircle2 className="w-4 h-4 text-signal-green shrink-0 mt-0.5" />
                ) : (
                  <XCircle className="w-4 h-4 text-signal-yellow shrink-0 mt-0.5" />
                )}
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="text-[12px] font-mono font-semibold text-ink-primary">
                      yt-dlp.exe
                    </span>
                    <span
                      className={`text-[9px] font-mono uppercase px-1.5 py-0.5 rounded-[2px] border ${
                        binaryStatus?.ytDlpInstalled
                          ? "border-signal-green/40 text-signal-green bg-chassis-900"
                          : "border-signal-yellow/40 text-signal-yellow bg-chassis-900"
                      }`}
                    >
                      {binaryStatus?.ytDlpInstalled ? "Pronto" : "Ausente"}
                    </span>
                  </div>
                  <p className="text-[10px] font-mono text-ink-muted break-all mt-1">
                    {binaryStatus?.ytDlpPath ??
                      "Instalação automática em %APPDATA%\\OpenSound\\bin\\"}
                  </p>
                </div>
              </div>

              {/* ffmpeg */}
              <div className="rounded-[3px] bg-well border border-chassis-700 p-3 flex items-start gap-2.5">
                {binaryStatus?.ffmpegInstalled ? (
                  <CheckCircle2 className="w-4 h-4 text-signal-green shrink-0 mt-0.5" />
                ) : (
                  <XCircle className="w-4 h-4 text-signal-yellow shrink-0 mt-0.5" />
                )}
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="text-[12px] font-mono font-semibold text-ink-primary">
                      ffmpeg.exe
                    </span>
                    <span
                      className={`text-[9px] font-mono uppercase px-1.5 py-0.5 rounded-[2px] border ${
                        binaryStatus?.ffmpegInstalled
                          ? "border-signal-green/40 text-signal-green bg-chassis-900"
                          : "border-signal-yellow/40 text-signal-yellow bg-chassis-900"
                      }`}
                    >
                      {binaryStatus?.ffmpegInstalled ? "Pronto" : "Ausente"}
                    </span>
                  </div>
                  <p className="text-[10px] font-mono text-ink-muted break-all mt-1">
                    {binaryStatus?.ffmpegPath ??
                      "Necessário para MP3 e recortes por timestamp."}
                  </p>
                </div>
              </div>
            </div>

            {installingBinaries && binaryProgress && (
              <div className="rounded-[3px] bg-well border border-signal-amber/40 p-3 space-y-1.5">
                <div className="flex justify-between text-[11px] font-mono">
                  <span className="text-ink-primary">
                    {binaryProgress.message}
                  </span>
                  <span className="tabular-nums text-signal-amber">
                    {Math.round(binaryProgress.percent)}%
                  </span>
                </div>
                <div className="w-full h-1.5 bg-chassis-900 border border-chassis-700 overflow-hidden">
                  <div
                    className="h-full bg-signal-amber transition-all duration-100"
                    style={{ width: `${Math.max(4, binaryProgress.percent)}%` }}
                  />
                </div>
              </div>
            )}
          </div>
        </section>

        {/* MODULE 3: Real-Time Lock-Free Audio Engine */}
        <section className="rounded-[4px] bg-chassis-900 border border-chassis-700 overflow-hidden">
          <div className="px-4 py-2.5 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <Cpu className="w-3.5 h-3.5 text-signal-green" />
              <h2 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                Motor de Áudio Lock-Free (WASAPI + ringbuf + rubato + Symphonia)
              </h2>
            </div>
            <span className="text-[10px] font-mono tabular-nums text-ink-muted">
              48,000 Hz / 32-bit float / Stereo / Soft Limiter
            </span>
          </div>

          <div className="p-4 flex flex-wrap items-center gap-2.5">
            <div className="flex items-center gap-2 flex-1 min-w-[260px] px-2.5 h-9 bg-well border border-chassis-700 rounded-[3px]">
              <Speaker className="w-3.5 h-3.5 text-ink-muted shrink-0" />
              <select
                value={activeDeviceName ?? ""}
                onChange={(e) => void setOutputDevice(e.target.value)}
                aria-label="Dispositivo de saída"
                className="flex-1 bg-transparent text-[12px] text-ink-primary focus:outline-none cursor-pointer"
              >
                {devices.map((dev) => (
                  <option
                    key={dev.name}
                    value={dev.name}
                    className="bg-chassis-900"
                  >
                    {dev.isDefault ? `${dev.name} (Padrão)` : dev.name}
                  </option>
                ))}
              </select>
            </div>
            <button
              type="button"
              onClick={() => void refreshDevices()}
              className="flex items-center gap-1.5 px-3 h-9 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[12px] text-ink-primary"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              <span>Atualizar dispositivos</span>
            </button>
          </div>
        </section>

        {/* Footer System Spec */}
        <div className="px-3.5 py-2.5 rounded-[4px] bg-chassis-950 border border-chassis-700/70 flex flex-wrap items-center justify-between gap-3 text-[11px] font-mono text-ink-muted">
          <div className="flex items-center gap-2">
            <ShieldCheck className="w-3.5 h-3.5 text-signal-amber" />
            <span>OpenSound v0.2.0 (Fase 2) | dev.opensound.app</span>
          </div>
          <span>Licença MIT</span>
        </div>
      </div>
    </div>
  );
};
