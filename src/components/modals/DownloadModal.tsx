import React, { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  FolderOpen,
  HardDriveUpload,
  Loader2,
  Play,
  Radio,
  Scissors,
  Search,
  Square,
  X,
  Youtube,
} from "lucide-react";
import { tauriApi } from "../../lib/tauri";
import { useAppStore } from "../../store/useAppStore";
import type {
  AudioCategory,
  DownloadProgressEvent,
  MyInstantsResult,
  YouTubeSearchResult,
} from "../../types";

type ModalTab = "youtube" | "myinstants" | "local";

export const DownloadModal: React.FC = () => {
  const isOpen = useAppStore((s) => s.downloadModalOpen);
  const setOpen = useAppStore((s) => s.setDownloadModalOpen);
  const config = useAppStore((s) => s.config);
  const binaryStatus = useAppStore((s) => s.binaryStatus);
  const binaryProgress = useAppStore((s) => s.binaryProgress);
  const installingBinaries = useAppStore((s) => s.installingBinaries);
  const installBinaries = useAppStore((s) => s.installBinaries);
  const pickLibraryDirectory = useAppStore((s) => s.pickLibraryDirectory);
  const previewRemoteUrl = useAppStore((s) => s.voiceState.preview.remoteUrl);
  const previewIsPlaying = useAppStore((s) => s.voiceState.preview.isPlaying);
  const pushToast = useAppStore((s) => s.pushToast);

  const [tab, setTab] = useState<ModalTab>("youtube");

  // YouTube tab state
  const [ytQuery, setYtQuery] = useState("");
  const [ytLoading, setYtLoading] = useState(false);
  const [ytResults, setYtResults] = useState<YouTubeSearchResult[]>([]);
  const [selectedVideo, setSelectedVideo] =
    useState<YouTubeSearchResult | null>(null);
  const [ytFileName, setYtFileName] = useState("");
  const [ytCategory, setYtCategory] = useState<AudioCategory>("sons");
  const [ytStartTime, setYtStartTime] = useState("");
  const [ytEndTime, setYtEndTime] = useState("");
  const [ytDownloading, setYtDownloading] = useState(false);
  const [downloadProgress, setDownloadProgress] =
    useState<DownloadProgressEvent | null>(null);

  // MyInstants tab state
  const [miQuery, setMiQuery] = useState("");
  const [miLoading, setMiLoading] = useState(false);
  const [miResults, setMiResults] = useState<MyInstantsResult[]>([]);
  const [miCategory, setMiCategory] = useState<AudioCategory>("efeitos");
  const [miPreviewLoadingUrl, setMiPreviewLoadingUrl] = useState<string | null>(
    null
  );
  const [miDownloadingUrl, setMiDownloadingUrl] = useState<string | null>(null);

  // Local import tab state
  const [localCategory, setLocalCategory] = useState<AudioCategory>("efeitos");
  const [importingLocal, setImportingLocal] = useState(false);

  if (!isOpen) return null;

  const missingBinaries =
    binaryStatus !== null &&
    (!binaryStatus.ytDlpInstalled || !binaryStatus.ffmpegInstalled);

  const handleClose = () => {
    if (previewRemoteUrl) {
      void tauriApi.stopPreview();
    }
    setOpen(false);
  };

  // --- YouTube Handlers ---
  const handleYoutubeSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!ytQuery.trim()) return;
    setYtLoading(true);
    setSelectedVideo(null);
    setDownloadProgress(null);
    try {
      const results = await tauriApi.searchYoutube(ytQuery.trim());
      setYtResults(results);
      if (results.length === 0) {
        pushToast("info", "Nenhum resultado encontrado no YouTube.");
      }
    } catch (err) {
      pushToast("error", String(err));
    } finally {
      setYtLoading(false);
    }
  };

  const handleSelectVideo = (video: YouTubeSearchResult) => {
    setSelectedVideo(video);
    setYtFileName(video.title);
    setYtStartTime("");
    setYtEndTime("");
    setDownloadProgress(null);
  };

  const handleYoutubeDownload = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedVideo) return;
    setYtDownloading(true);
    setDownloadProgress({
      source: "youtube",
      percent: 2,
      status: "Preparando extração...",
      done: false,
      error: null,
    });
    try {
      await tauriApi.downloadYoutubeAudio(
        {
          url: selectedVideo.url,
          fileName: ytFileName.trim() || selectedVideo.title,
          category: ytCategory,
          startTime: ytStartTime.trim() || null,
          endTime: ytEndTime.trim() || null,
        },
        (progress) => {
          setDownloadProgress(progress);
        }
      );
      pushToast(
        "success",
        `Salvo em /${ytCategory}: ${ytFileName.trim() || selectedVideo.title}.mp3`
      );
      setSelectedVideo(null);
    } catch (err) {
      pushToast("error", String(err));
    } finally {
      setYtDownloading(false);
    }
  };

  // --- MyInstants Handlers ---
  const handleMyInstantsSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!miQuery.trim()) return;
    setMiLoading(true);
    try {
      const results = await tauriApi.searchMyinstants(miQuery.trim());
      setMiResults(results);
      if (results.length === 0) {
        pushToast("info", "Nenhum som encontrado no MyInstants.");
      }
    } catch (err) {
      pushToast("error", String(err));
    } finally {
      setMiLoading(false);
    }
  };

  const handleMyInstantsPreview = async (item: MyInstantsResult) => {
    setMiPreviewLoadingUrl(item.mp3Url);
    try {
      await tauriApi.previewRemoteAudio(item.mp3Url);
    } catch (err) {
      pushToast("error", String(err));
    } finally {
      setMiPreviewLoadingUrl(null);
    }
  };

  const handleMyInstantsDownload = async (item: MyInstantsResult) => {
    setMiDownloadingUrl(item.mp3Url);
    try {
      await tauriApi.downloadMyinstantsSound(
        item.title,
        item.mp3Url,
        miCategory,
        (progress) => {
          setDownloadProgress(progress);
        }
      );
      pushToast("success", `"${item.title}" salvo em /${miCategory}.`);
    } catch (err) {
      pushToast("error", String(err));
    } finally {
      setMiDownloadingUrl(null);
    }
  };

  // --- Local Import Handler ---
  const handleImportLocal = async () => {
    setImportingLocal(true);
    try {
      const files = await tauriApi.pickAudioFilesDialog();
      if (files.length === 0) return;
      await tauriApi.importLocalFiles(files, localCategory);
      pushToast(
        "success",
        `${files.length} arquivo(s) importado(s) para /${localCategory}.`
      );
    } catch (err) {
      pushToast("error", String(err));
    } finally {
      setImportingLocal(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Baixar ou importar áudio"
      className="fixed inset-0 z-40 bg-black/80 flex items-center justify-center p-4"
    >
      <div className="w-full max-w-4xl h-[82vh] max-h-[760px] rounded-[4px] bg-chassis-900 border border-chassis-600 shadow-2xl flex flex-col overflow-hidden">
        {/* Header */}
        <div className="px-4 py-3 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between gap-4 shrink-0">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-8 h-8 rounded-[3px] bg-chassis-800 border border-chassis-600 flex items-center justify-center text-signal-amber shrink-0">
              <Download className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <h2 className="text-[13px] font-semibold text-ink-primary">
                Baixar ou Importar Áudio
              </h2>
              <div className="flex items-center gap-2 text-[11px] text-ink-muted">
                <span className="truncate font-mono max-w-[400px]">
                  Destino: {config?.libraryDir ?? "..."}
                </span>
                <button
                  type="button"
                  onClick={() => void pickLibraryDirectory()}
                  className="shrink-0 text-signal-amber hover:underline underline-offset-2"
                >
                  Alterar pasta
                </button>
              </div>
            </div>
          </div>

          <button
            type="button"
            onClick={handleClose}
            aria-label="Fechar janela"
            className="p-1.5 rounded-[3px] text-ink-muted hover:text-ink-primary hover:bg-chassis-800"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Missing Binaries Hardware Alert */}
        {missingBinaries && (
          <div className="mx-4 mt-3 p-3 rounded-[3px] bg-chassis-950 border border-signal-yellow/50 flex flex-col gap-2 shrink-0">
            <div className="flex items-center justify-between gap-4">
              <div className="flex items-start gap-2.5">
                <AlertTriangle className="w-4 h-4 text-signal-yellow shrink-0 mt-0.5" />
                <div className="text-[12px]">
                  <p className="font-semibold text-ink-primary">
                    Binários obrigatórios ausentes para extração do YouTube
                  </p>
                  <p className="text-ink-secondary mt-0.5">
                    Ausentes:{" "}
                    {[
                      !binaryStatus.ytDlpInstalled && "yt-dlp.exe",
                      !binaryStatus.ffmpegInstalled && "ffmpeg.exe",
                    ]
                      .filter(Boolean)
                      .join(" e ")}
                    . Instalação em{" "}
                    <code className="font-mono text-ink-primary">
                      %APPDATA%\OpenSound\bin\
                    </code>
                    .
                  </p>
                </div>
              </div>
              <button
                type="button"
                disabled={installingBinaries}
                onClick={() => void installBinaries()}
                className="shrink-0 flex items-center gap-1.5 px-3 py-1.5 rounded-[3px] bg-signal-amber hover:bg-[#fbbf24] text-chassis-950 font-semibold text-[12px] disabled:opacity-50"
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
            </div>

            {installingBinaries && binaryProgress && (
              <div className="space-y-1">
                <div className="flex justify-between text-[11px] font-mono">
                  <span className="text-ink-secondary">
                    {binaryProgress.message}
                  </span>
                  <span className="tabular-nums text-signal-amber">
                    {Math.round(binaryProgress.percent)}%
                  </span>
                </div>
                <div className="w-full h-1.5 bg-well border border-chassis-700 overflow-hidden">
                  <div
                    className="h-full bg-signal-amber transition-all duration-100"
                    style={{ width: `${Math.max(4, binaryProgress.percent)}%` }}
                  />
                </div>
              </div>
            )}
          </div>
        )}

        {/* Source Tabs */}
        <div className="px-4 pt-3 flex items-center gap-1 border-b border-chassis-700 shrink-0">
          <button
            type="button"
            onClick={() => setTab("youtube")}
            className={`flex items-center gap-1.5 px-3.5 py-2 text-[12px] font-medium border-b-2 transition-colors duration-75 ${
              tab === "youtube"
                ? "border-signal-amber text-ink-primary"
                : "border-transparent text-ink-secondary hover:text-ink-primary"
            }`}
          >
            <Youtube className="w-3.5 h-3.5 text-signal-red" />
            <span>YouTube (Recorte MP3)</span>
          </button>

          <button
            type="button"
            onClick={() => setTab("myinstants")}
            className={`flex items-center gap-1.5 px-3.5 py-2 text-[12px] font-medium border-b-2 transition-colors duration-75 ${
              tab === "myinstants"
                ? "border-signal-amber text-ink-primary"
                : "border-transparent text-ink-secondary hover:text-ink-primary"
            }`}
          >
            <Radio className="w-3.5 h-3.5 text-signal-blue" />
            <span>MyInstants</span>
          </button>

          <button
            type="button"
            onClick={() => setTab("local")}
            className={`flex items-center gap-1.5 px-3.5 py-2 text-[12px] font-medium border-b-2 transition-colors duration-75 ${
              tab === "local"
                ? "border-signal-amber text-ink-primary"
                : "border-transparent text-ink-secondary hover:text-ink-primary"
            }`}
          >
            <HardDriveUpload className="w-3.5 h-3.5 text-signal-green" />
            <span>Importar Local</span>
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-4">
          {/* TAB 1: YOUTUBE */}
          {tab === "youtube" && (
            <div className="space-y-4">
              <form
                onSubmit={(e) => void handleYoutubeSearch(e)}
                className="flex items-center gap-2"
              >
                <div className="relative flex-1">
                  <Search className="w-3.5 h-3.5 text-ink-muted absolute left-3 top-1/2 -translate-y-1/2" />
                  <input
                    type="text"
                    value={ytQuery}
                    onChange={(e) => setYtQuery(e.target.value)}
                    placeholder="Pesquisar música, beat ou efeito sonoro no YouTube..."
                    className="w-full pl-9 pr-3 py-2 rounded-[3px] bg-well border border-chassis-700 text-[12px] text-ink-primary placeholder:text-ink-muted focus:outline-none focus:border-signal-amber"
                  />
                </div>
                <button
                  type="submit"
                  disabled={ytLoading || !binaryStatus?.ytDlpInstalled}
                  className="px-4 py-2 rounded-[3px] bg-signal-amber hover:bg-[#fbbf24] text-chassis-950 text-[12px] font-semibold flex items-center gap-1.5 disabled:opacity-45"
                >
                  {ytLoading ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Search className="w-3.5 h-3.5" />
                  )}
                  <span>Buscar</span>
                </button>
              </form>

              {/* Selected Video Trim & Download Bay */}
              {selectedVideo && (
                <form
                  onSubmit={(e) => void handleYoutubeDownload(e)}
                  className="rounded-[4px] bg-chassis-850 border border-signal-amber/60 p-3.5 space-y-3.5"
                >
                  <div className="flex items-start justify-between gap-3">
                    <div className="flex items-center gap-3 min-w-0">
                      {selectedVideo.thumbnail && (
                        <img
                          src={selectedVideo.thumbnail}
                          alt={selectedVideo.title}
                          className="w-20 h-11 rounded-[2px] object-cover bg-well border border-chassis-700 shrink-0"
                        />
                      )}
                      <div className="min-w-0">
                        <p className="text-[12px] font-semibold text-ink-primary truncate">
                          {selectedVideo.title}
                        </p>
                        <p className="text-[11px] font-mono tabular-nums text-ink-secondary">
                          {selectedVideo.channel} | {selectedVideo.durationText}
                        </p>
                      </div>
                    </div>
                    <button
                      type="button"
                      disabled={ytDownloading}
                      onClick={() => setSelectedVideo(null)}
                      className="text-ink-muted hover:text-ink-primary p-1"
                    >
                      <X className="w-4 h-4" />
                    </button>
                  </div>

                  <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                    <div className="space-y-1">
                      <label className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-secondary">
                        Nome do arquivo (.mp3)
                      </label>
                      <input
                        type="text"
                        value={ytFileName}
                        onChange={(e) => setYtFileName(e.target.value)}
                        className="w-full px-2.5 py-1.5 rounded-[3px] bg-well border border-chassis-700 text-[12px] text-ink-primary focus:outline-none focus:border-signal-amber"
                      />
                    </div>

                    <div className="space-y-1">
                      <label className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-secondary">
                        Pasta de destino
                      </label>
                      <div className="grid grid-cols-2 gap-1.5">
                        <button
                          type="button"
                          onClick={() => setYtCategory("efeitos")}
                          className={`py-1.5 rounded-[3px] text-[12px] font-medium border ${
                            ytCategory === "efeitos"
                              ? "bg-chassis-800 border-signal-amber text-signal-amber"
                              : "bg-well border-chassis-700 text-ink-secondary hover:text-ink-primary"
                          }`}
                        >
                          Efeitos (/efeitos)
                        </button>
                        <button
                          type="button"
                          onClick={() => setYtCategory("sons")}
                          className={`py-1.5 rounded-[3px] text-[12px] font-medium border ${
                            ytCategory === "sons"
                              ? "bg-chassis-800 border-signal-blue text-signal-blue"
                              : "bg-well border-chassis-700 text-ink-secondary hover:text-ink-primary"
                          }`}
                        >
                          Sons / Beats (/sons)
                        </button>
                      </div>
                    </div>
                  </div>

                  {/* Trim Timestamps & Submit */}
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 items-end">
                    <div className="space-y-1">
                      <label className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-secondary flex items-center gap-1">
                        <Scissors className="w-3 h-3 text-signal-amber" />
                        <span>Início (MM:SS)</span>
                      </label>
                      <input
                        type="text"
                        placeholder="00:15"
                        value={ytStartTime}
                        onChange={(e) => setYtStartTime(e.target.value)}
                        className="w-full px-2.5 py-1.5 rounded-[3px] bg-well border border-chassis-700 text-[12px] font-mono tabular-nums text-ink-primary placeholder:text-ink-muted focus:outline-none focus:border-signal-amber"
                      />
                    </div>
                    <div className="space-y-1">
                      <label className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-secondary">
                        Fim (MM:SS)
                      </label>
                      <input
                        type="text"
                        placeholder="00:25"
                        value={ytEndTime}
                        onChange={(e) => setYtEndTime(e.target.value)}
                        className="w-full px-2.5 py-1.5 rounded-[3px] bg-well border border-chassis-700 text-[12px] font-mono tabular-nums text-ink-primary placeholder:text-ink-muted focus:outline-none focus:border-signal-amber"
                      />
                    </div>
                    <button
                      type="submit"
                      disabled={
                        ytDownloading ||
                        !binaryStatus?.ytDlpInstalled ||
                        !binaryStatus?.ffmpegInstalled
                      }
                      className="py-1.5 px-4 rounded-[3px] bg-signal-green hover:bg-[#16a34a] text-chassis-950 text-[12px] font-semibold flex items-center justify-center gap-1.5 disabled:opacity-45"
                    >
                      {ytDownloading ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Download className="w-3.5 h-3.5" />
                      )}
                      <span>
                        {ytDownloading ? "Extraindo..." : "Baixar MP3"}
                      </span>
                    </button>
                  </div>

                  {/* Channel-streamed Progress Bar */}
                  {downloadProgress && downloadProgress.source === "youtube" && (
                    <div className="space-y-1 pt-1">
                      <div className="flex justify-between text-[11px] font-mono">
                        <span
                          className={
                            downloadProgress.error
                              ? "text-signal-red"
                              : "text-ink-secondary"
                          }
                        >
                          {downloadProgress.status}
                        </span>
                        <span className="tabular-nums text-ink-primary">
                          {Math.round(downloadProgress.percent)}%
                        </span>
                      </div>
                      <div className="w-full h-1.5 bg-well border border-chassis-700 overflow-hidden">
                        <div
                          className={`h-full transition-all duration-100 ${
                            downloadProgress.error
                              ? "bg-signal-red"
                              : downloadProgress.done
                              ? "bg-signal-green"
                              : "bg-signal-amber"
                          }`}
                          style={{
                            width: `${Math.max(3, downloadProgress.percent)}%`,
                          }}
                        />
                      </div>
                    </div>
                  )}
                </form>
              )}

              {/* Search Results */}
              {ytResults.length > 0 ? (
                <div className="rounded-[4px] border border-chassis-700 bg-chassis-950 divide-y divide-chassis-700/80 overflow-hidden">
                  {ytResults.map((video) => {
                    const isSelected = selectedVideo?.id === video.id;
                    return (
                      <div
                        key={video.id}
                        onClick={() => handleSelectVideo(video)}
                        className={`flex items-center gap-3 p-2.5 cursor-pointer transition-colors duration-75 ${
                          isSelected
                            ? "bg-chassis-800"
                            : "hover:bg-chassis-900"
                        }`}
                      >
                        <div className="relative w-24 h-13 rounded-[2px] overflow-hidden bg-well border border-chassis-700 shrink-0">
                          {video.thumbnail && (
                            <img
                              src={video.thumbnail}
                              alt={video.title}
                              className="w-full h-full object-cover"
                            />
                          )}
                          <span className="absolute bottom-0.5 right-0.5 px-1 py-px bg-chassis-950/90 text-[10px] font-mono tabular-nums text-ink-primary">
                            {video.durationText}
                          </span>
                        </div>
                        <div className="flex-1 min-w-0">
                          <h4 className="text-[12px] font-medium text-ink-primary truncate">
                            {video.title}
                          </h4>
                          <p className="text-[11px] text-ink-muted truncate mt-0.5">
                            {video.channel}
                          </p>
                        </div>
                        <span
                          className={`px-2.5 py-1 rounded-[3px] text-[11px] font-mono border shrink-0 ${
                            isSelected
                              ? "border-signal-amber text-signal-amber bg-well"
                              : "border-chassis-700 text-ink-secondary bg-chassis-900"
                          }`}
                        >
                          {isSelected ? "Selecionado" : "Selecionar"}
                        </span>
                      </div>
                    );
                  })}
                </div>
              ) : (
                !ytLoading && (
                  <div className="py-12 text-center text-[12px] text-ink-muted">
                    Informe um termo acima para pesquisar no YouTube via{" "}
                    <code className="font-mono text-ink-secondary">yt-dlp</code>{" "}
                    com recorte opcional de início e fim.
                  </div>
                )
              )}
            </div>
          )}

          {/* TAB 2: MYINSTANTS */}
          {tab === "myinstants" && (
            <div className="space-y-4">
              <div className="flex flex-wrap items-center gap-2.5">
                <form
                  onSubmit={(e) => void handleMyInstantsSearch(e)}
                  className="flex-1 min-w-[260px] flex items-center gap-2"
                >
                  <div className="relative flex-1">
                    <Search className="w-3.5 h-3.5 text-ink-muted absolute left-3 top-1/2 -translate-y-1/2" />
                    <input
                      type="text"
                      value={miQuery}
                      onChange={(e) => setMiQuery(e.target.value)}
                      placeholder="Buscar efeitos no MyInstants (ex: vine boom, cavalo, rapaz)..."
                      className="w-full pl-9 pr-3 py-2 rounded-[3px] bg-well border border-chassis-700 text-[12px] text-ink-primary placeholder:text-ink-muted focus:outline-none focus:border-signal-amber"
                    />
                  </div>
                  <button
                    type="submit"
                    disabled={miLoading}
                    className="px-4 py-2 rounded-[3px] bg-signal-amber hover:bg-[#fbbf24] text-chassis-950 text-[12px] font-semibold flex items-center gap-1.5 disabled:opacity-50"
                  >
                    {miLoading ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Search className="w-3.5 h-3.5" />
                    )}
                    <span>Buscar</span>
                  </button>
                </form>

                {/* Destination Category Toggle */}
                <div className="flex items-center bg-well p-0.5 rounded-[3px] border border-chassis-700 text-[11px]">
                  <button
                    type="button"
                    onClick={() => setMiCategory("efeitos")}
                    className={`px-2.5 py-1.5 rounded-[2px] font-medium ${
                      miCategory === "efeitos"
                        ? "bg-chassis-800 text-signal-amber border border-chassis-600"
                        : "text-ink-secondary hover:text-ink-primary border border-transparent"
                    }`}
                  >
                    /efeitos
                  </button>
                  <button
                    type="button"
                    onClick={() => setMiCategory("sons")}
                    className={`px-2.5 py-1.5 rounded-[2px] font-medium ${
                      miCategory === "sons"
                        ? "bg-chassis-800 text-signal-blue border border-chassis-600"
                        : "text-ink-secondary hover:text-ink-primary border border-transparent"
                    }`}
                  >
                    /sons
                  </button>
                </div>
              </div>

              {miResults.length > 0 ? (
                <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
                  {miResults.map((item) => {
                    const isPreviewing =
                      previewRemoteUrl === item.mp3Url && previewIsPlaying;
                    const isPreviewLoading =
                      miPreviewLoadingUrl === item.mp3Url;
                    const isDownloading = miDownloadingUrl === item.mp3Url;

                    return (
                      <div
                        key={item.mp3Url}
                        className="relative rounded-[4px] bg-chassis-950 border border-chassis-700 p-3 pt-3.5 flex flex-col justify-between gap-3 hover:border-chassis-600"
                      >
                        <div
                          className="absolute top-0 left-0 right-0 h-[3px] rounded-t-[3px]"
                          style={{ backgroundColor: item.color }}
                        />

                        <p
                          className="text-[12px] font-medium text-ink-primary line-clamp-2 leading-snug"
                          title={item.title}
                        >
                          {item.title}
                        </p>

                        <div className="flex items-center gap-1.5">
                          <button
                            type="button"
                            disabled={isPreviewLoading}
                            onClick={() => void handleMyInstantsPreview(item)}
                            className={`flex-1 py-1.5 px-2.5 rounded-[3px] text-[11px] font-medium flex items-center justify-center gap-1.5 border ${
                              isPreviewing
                                ? "bg-signal-green/15 border-signal-green text-signal-green"
                                : "bg-chassis-800 border-chassis-600 text-ink-secondary hover:text-ink-primary"
                            }`}
                          >
                            {isPreviewLoading ? (
                              <Loader2 className="w-3 h-3 animate-spin" />
                            ) : isPreviewing ? (
                              <Square className="w-3 h-3 fill-current" />
                            ) : (
                              <Play className="w-3 h-3 fill-current" />
                            )}
                            <span>{isPreviewing ? "Parar" : "Preview"}</span>
                          </button>

                          <button
                            type="button"
                            disabled={isDownloading}
                            onClick={() => void handleMyInstantsDownload(item)}
                            className="flex-1 py-1.5 px-2.5 rounded-[3px] bg-chassis-800 hover:bg-signal-amber hover:text-chassis-950 border border-signal-amber/60 text-signal-amber text-[11px] font-semibold flex items-center justify-center gap-1.5 disabled:opacity-50 transition-colors duration-75"
                          >
                            {isDownloading ? (
                              <Loader2 className="w-3 h-3 animate-spin" />
                            ) : (
                              <Download className="w-3 h-3" />
                            )}
                            <span>Salvar</span>
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              ) : (
                !miLoading && (
                  <div className="py-12 text-center text-[12px] text-ink-muted">
                    Pesquise efeitos no MyInstants, ouça o{" "}
                    <strong className="text-ink-secondary">Preview</strong>{" "}
                    direto na RAM sem gravar no disco e salve em 1 clique.
                  </div>
                )
              )}
            </div>
          )}

          {/* TAB 3: LOCAL IMPORT */}
          {tab === "local" && (
            <div className="max-w-xl mx-auto py-4 space-y-4">
              <div className="space-y-1.5">
                <label className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-secondary">
                  Pasta de destino na biblioteca
                </label>
                <div className="grid grid-cols-2 gap-2.5">
                  <button
                    type="button"
                    onClick={() => setLocalCategory("efeitos")}
                    className={`p-3 rounded-[4px] border text-left ${
                      localCategory === "efeitos"
                        ? "bg-chassis-800 border-signal-amber"
                        : "bg-chassis-950 border-chassis-700 hover:border-chassis-600"
                    }`}
                  >
                    <p className="text-[12px] font-semibold text-ink-primary">
                      Efeitos (SFX)
                    </p>
                    <p className="text-[11px] text-ink-muted mt-0.5">
                      Salva em /efeitos com pré-carregamento em RAM
                    </p>
                  </button>
                  <button
                    type="button"
                    onClick={() => setLocalCategory("sons")}
                    className={`p-3 rounded-[4px] border text-left ${
                      localCategory === "sons"
                        ? "bg-chassis-800 border-signal-blue"
                        : "bg-chassis-950 border-chassis-700 hover:border-chassis-600"
                    }`}
                  >
                    <p className="text-[12px] font-semibold text-ink-primary">
                      Sons / Beats
                    </p>
                    <p className="text-[11px] text-ink-muted mt-0.5">
                      Salva em /sons para preview e Decks DJ
                    </p>
                  </button>
                </div>
              </div>

              <div className="rounded-[4px] border border-dashed border-chassis-600 bg-chassis-950 p-7 text-center space-y-3">
                <div className="w-10 h-10 rounded-[3px] bg-chassis-800 border border-chassis-600 flex items-center justify-center text-signal-green mx-auto">
                  <FolderOpen className="w-5 h-5" />
                </div>
                <div>
                  <p className="text-[13px] font-medium text-ink-primary">
                    Importar arquivos do computador
                  </p>
                  <p className="text-[11px] font-mono text-ink-muted mt-1">
                    .mp3 · .wav · .ogg · .flac (seleção múltipla)
                  </p>
                </div>
                <button
                  type="button"
                  disabled={importingLocal}
                  onClick={() => void handleImportLocal()}
                  className="inline-flex items-center gap-2 px-4 py-2 rounded-[3px] bg-signal-green hover:bg-[#16a34a] text-chassis-950 text-[12px] font-semibold disabled:opacity-50"
                >
                  {importingLocal ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <CheckCircle2 className="w-3.5 h-3.5" />
                  )}
                  <span>
                    {importingLocal
                      ? "Copiando arquivos..."
                      : `Escolher arquivos para /${localCategory}`}
                  </span>
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
