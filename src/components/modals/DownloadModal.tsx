import React, { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  FolderOpen,
  HardDriveUpload,
  Loader2,
  Play,
  Scissors,
  Search,
  Sparkles,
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
  const voiceState = useAppStore((s) => s.voiceState);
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

  useEffect(() => {
    if (!isOpen) return;

    const unlistenPromise = listen<DownloadProgressEvent>(
      "download:progress",
      (event) => {
        setDownloadProgress(event.payload);
      }
    );

    return () => {
      void unlistenPromise.then((fn) => fn());
    };
  }, [isOpen]);

  if (!isOpen) return null;

  const missingBinaries =
    binaryStatus !== null &&
    (!binaryStatus.ytDlpInstalled || !binaryStatus.ffmpegInstalled);

  const handleClose = () => {
    if (voiceState.preview.remoteUrl) {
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
      status: "Preparando download...",
      done: false,
      error: null,
    });
    try {
      await tauriApi.downloadYoutubeAudio({
        url: selectedVideo.url,
        fileName: ytFileName.trim() || selectedVideo.title,
        category: ytCategory,
        startTime: ytStartTime.trim() || null,
        endTime: ytEndTime.trim() || null,
      });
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
        pushToast("info", "Nenhum botão encontrado no MyInstants.");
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
        miCategory
      );
      pushToast("success", `"${item.title}" salvo em /${miCategory}!`);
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
    <div className="fixed inset-0 z-40 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-4xl h-[82vh] max-h-[760px] rounded-2xl bg-studio-900 border border-white/10 shadow-2xl flex flex-col overflow-hidden">
        {/* Header */}
        <div className="px-5 py-4 border-b border-white/10 flex items-center justify-between gap-4 shrink-0">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-9 h-9 rounded-xl bg-indigo-500/15 border border-indigo-500/30 flex items-center justify-center text-indigo-400 shrink-0">
              <Download className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <h2 className="text-sm font-semibold text-zinc-100">
                Baixar ou Importar Som
              </h2>
              <div className="flex items-center gap-2 text-[11px] text-zinc-400">
                <span className="truncate font-mono max-w-[380px]">
                  Destino: {config?.libraryDir ?? "..."}
                </span>
                <button
                  type="button"
                  onClick={() => void pickLibraryDirectory()}
                  className="shrink-0 text-indigo-400 hover:text-indigo-300 underline underline-offset-2"
                >
                  Alterar pasta
                </button>
              </div>
            </div>
          </div>

          <button
            type="button"
            onClick={handleClose}
            className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/5"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Missing Binaries Banner */}
        {missingBinaries && (
          <div className="mx-5 mt-4 p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/30 flex flex-col gap-2.5 shrink-0">
            <div className="flex items-center justify-between gap-4">
              <div className="flex items-start gap-2.5">
                <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
                <div className="text-xs">
                  <p className="font-semibold text-amber-200">
                    Binários necessários ausentes para downloads do YouTube
                  </p>
                  <p className="text-amber-200/75 mt-0.5">
                    Faltando:{" "}
                    {[
                      !binaryStatus.ytDlpInstalled && "yt-dlp.exe",
                      !binaryStatus.ffmpegInstalled && "ffmpeg.exe",
                    ]
                      .filter(Boolean)
                      .join(" e ")}
                    . Serão instalados em{" "}
                    <code className="font-mono text-amber-100">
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
                className="shrink-0 flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-amber-500 hover:bg-amber-400 text-studio-950 font-semibold text-xs transition-colors disabled:opacity-60"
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
                <div className="flex justify-between text-[11px] text-amber-100/90">
                  <span>{binaryProgress.message}</span>
                  <span className="font-mono">
                    {Math.round(binaryProgress.percent)}%
                  </span>
                </div>
                <div className="w-full h-1.5 rounded-full bg-black/40 overflow-hidden">
                  <div
                    className="h-full bg-amber-400 transition-all duration-200"
                    style={{ width: `${Math.max(4, binaryProgress.percent)}%` }}
                  />
                </div>
              </div>
            )}
          </div>
        )}

        {/* Source Tabs */}
        <div className="px-5 pt-4 flex items-center gap-2 border-b border-white/10 shrink-0">
          <button
            type="button"
            onClick={() => setTab("youtube")}
            className={`flex items-center gap-2 px-4 py-2.5 text-xs font-medium border-b-2 transition-colors ${
              tab === "youtube"
                ? "border-rose-500 text-zinc-100"
                : "border-transparent text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <Youtube className="w-4 h-4 text-rose-500" />
            <span>YouTube</span>
          </button>

          <button
            type="button"
            onClick={() => setTab("myinstants")}
            className={`flex items-center gap-2 px-4 py-2.5 text-xs font-medium border-b-2 transition-colors ${
              tab === "myinstants"
                ? "border-indigo-400 text-zinc-100"
                : "border-transparent text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <Sparkles className="w-4 h-4 text-indigo-400" />
            <span>MyInstants</span>
          </button>

          <button
            type="button"
            onClick={() => setTab("local")}
            className={`flex items-center gap-2 px-4 py-2.5 text-xs font-medium border-b-2 transition-colors ${
              tab === "local"
                ? "border-emerald-400 text-zinc-100"
                : "border-transparent text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <HardDriveUpload className="w-4 h-4 text-emerald-400" />
            <span>Importar Local</span>
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5">
          {/* TAB 1: YOUTUBE */}
          {tab === "youtube" && (
            <div className="space-y-4">
              <form
                onSubmit={(e) => void handleYoutubeSearch(e)}
                className="flex items-center gap-2"
              >
                <div className="relative flex-1">
                  <Search className="w-4 h-4 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2" />
                  <input
                    type="text"
                    value={ytQuery}
                    onChange={(e) => setYtQuery(e.target.value)}
                    placeholder="Pesquisar música, beat ou efeito sonoro no YouTube..."
                    className="w-full pl-9 pr-3 py-2.5 rounded-xl bg-studio-950 border border-white/10 text-sm text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-indigo-500"
                  />
                </div>
                <button
                  type="submit"
                  disabled={ytLoading || !binaryStatus?.ytDlpInstalled}
                  className="px-4 py-2.5 rounded-xl bg-indigo-500 hover:bg-indigo-400 text-white text-xs font-semibold flex items-center gap-2 disabled:opacity-45"
                >
                  {ytLoading ? (
                    <Loader2 className="w-4 h-4 animate-spin" />
                  ) : (
                    <Search className="w-4 h-4" />
                  )}
                  <span>Buscar</span>
                </button>
              </form>

              {/* Selected video download & trim drawer */}
              {selectedVideo && (
                <form
                  onSubmit={(e) => void handleYoutubeDownload(e)}
                  className="rounded-xl bg-studio-850 border border-indigo-500/35 p-4 space-y-4"
                >
                  <div className="flex items-start justify-between gap-3">
                    <div className="flex items-center gap-3 min-w-0">
                      {selectedVideo.thumbnail && (
                        <img
                          src={selectedVideo.thumbnail}
                          alt={selectedVideo.title}
                          className="w-20 h-12 rounded-lg object-cover bg-studio-950 shrink-0"
                        />
                      )}
                      <div className="min-w-0">
                        <p className="text-xs font-semibold text-zinc-100 truncate">
                          {selectedVideo.title}
                        </p>
                        <p className="text-[11px] text-zinc-400">
                          {selectedVideo.channel} • {selectedVideo.durationText}
                        </p>
                      </div>
                    </div>
                    <button
                      type="button"
                      disabled={ytDownloading}
                      onClick={() => setSelectedVideo(null)}
                      className="text-zinc-500 hover:text-zinc-200 p-1"
                    >
                      <X className="w-4 h-4" />
                    </button>
                  </div>

                  <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                    <div className="space-y-1">
                      <label className="text-[11px] font-medium text-zinc-300">
                        Nome do arquivo (.mp3)
                      </label>
                      <input
                        type="text"
                        value={ytFileName}
                        onChange={(e) => setYtFileName(e.target.value)}
                        className="w-full px-3 py-2 rounded-lg bg-studio-950 border border-white/10 text-xs text-zinc-100 focus:outline-none focus:border-indigo-500"
                      />
                    </div>

                    <div className="space-y-1">
                      <label className="text-[11px] font-medium text-zinc-300">
                        Categoria de destino
                      </label>
                      <div className="grid grid-cols-2 gap-2">
                        <button
                          type="button"
                          onClick={() => setYtCategory("efeitos")}
                          className={`py-2 rounded-lg text-xs font-medium border transition-colors ${
                            ytCategory === "efeitos"
                              ? "bg-indigo-500/20 border-indigo-400 text-indigo-200"
                              : "bg-studio-950 border-white/10 text-zinc-400 hover:text-zinc-200"
                          }`}
                        >
                          Efeitos (/efeitos)
                        </button>
                        <button
                          type="button"
                          onClick={() => setYtCategory("sons")}
                          className={`py-2 rounded-lg text-xs font-medium border transition-colors ${
                            ytCategory === "sons"
                              ? "bg-indigo-500/20 border-indigo-400 text-indigo-200"
                              : "bg-studio-950 border-white/10 text-zinc-400 hover:text-zinc-200"
                          }`}
                        >
                          Sons / Beats (/sons)
                        </button>
                      </div>
                    </div>
                  </div>

                  {/* Optional trim timestamps */}
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 items-end">
                    <div className="space-y-1">
                      <label className="text-[11px] font-medium text-zinc-400 flex items-center gap-1">
                        <Scissors className="w-3 h-3 text-indigo-400" />
                        <span>Início opcional (MM:SS)</span>
                      </label>
                      <input
                        type="text"
                        placeholder="ex: 00:15"
                        value={ytStartTime}
                        onChange={(e) => setYtStartTime(e.target.value)}
                        className="w-full px-3 py-2 rounded-lg bg-studio-950 border border-white/10 text-xs font-mono text-zinc-100 placeholder:text-zinc-600 focus:outline-none focus:border-indigo-500"
                      />
                    </div>
                    <div className="space-y-1">
                      <label className="text-[11px] font-medium text-zinc-400">
                        Fim opcional (MM:SS)
                      </label>
                      <input
                        type="text"
                        placeholder="ex: 00:25"
                        value={ytEndTime}
                        onChange={(e) => setYtEndTime(e.target.value)}
                        className="w-full px-3 py-2 rounded-lg bg-studio-950 border border-white/10 text-xs font-mono text-zinc-100 placeholder:text-zinc-600 focus:outline-none focus:border-indigo-500"
                      />
                    </div>
                    <button
                      type="submit"
                      disabled={
                        ytDownloading ||
                        !binaryStatus?.ytDlpInstalled ||
                        !binaryStatus?.ffmpegInstalled
                      }
                      className="py-2 px-4 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-semibold flex items-center justify-center gap-2 disabled:opacity-45"
                    >
                      {ytDownloading ? (
                        <Loader2 className="w-4 h-4 animate-spin" />
                      ) : (
                        <Download className="w-4 h-4" />
                      )}
                      <span>
                        {ytDownloading ? "Baixando..." : "Baixar MP3"}
                      </span>
                    </button>
                  </div>

                  {/* Real-time download progress bar */}
                  {downloadProgress && downloadProgress.source === "youtube" && (
                    <div className="space-y-1.5 pt-1">
                      <div className="flex justify-between text-[11px]">
                        <span
                          className={
                            downloadProgress.error
                              ? "text-rose-400"
                              : "text-zinc-300"
                          }
                        >
                          {downloadProgress.status}
                        </span>
                        <span className="font-mono text-zinc-400">
                          {Math.round(downloadProgress.percent)}%
                        </span>
                      </div>
                      <div className="w-full h-1.5 rounded-full bg-studio-950 overflow-hidden">
                        <div
                          className={`h-full transition-all duration-200 ${
                            downloadProgress.error
                              ? "bg-rose-500"
                              : downloadProgress.done
                              ? "bg-emerald-400"
                              : "bg-indigo-500"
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

              {/* Results list */}
              {ytResults.length > 0 ? (
                <div className="space-y-2">
                  {ytResults.map((video) => {
                    const isSelected = selectedVideo?.id === video.id;
                    return (
                      <div
                        key={video.id}
                        onClick={() => handleSelectVideo(video)}
                        className={`flex items-center gap-3.5 p-2.5 rounded-xl border cursor-pointer transition-all ${
                          isSelected
                            ? "bg-indigo-500/15 border-indigo-400/50"
                            : "bg-studio-950/70 border-white/5 hover:border-white/15 hover:bg-studio-850"
                        }`}
                      >
                        <div className="relative w-24 h-14 rounded-lg overflow-hidden bg-studio-900 shrink-0">
                          {video.thumbnail && (
                            <img
                              src={video.thumbnail}
                              alt={video.title}
                              className="w-full h-full object-cover"
                            />
                          )}
                          <span className="absolute bottom-1 right-1 px-1.5 py-0.5 rounded bg-black/80 text-[10px] font-mono text-zinc-200">
                            {video.durationText}
                          </span>
                        </div>
                        <div className="flex-1 min-w-0">
                          <h4 className="text-xs font-semibold text-zinc-100 truncate">
                            {video.title}
                          </h4>
                          <p className="text-[11px] text-zinc-400 truncate mt-0.5">
                            {video.channel}
                          </p>
                        </div>
                        <span className="px-3 py-1.5 rounded-lg bg-white/5 text-xs font-medium text-zinc-300 shrink-0">
                          Selecionar
                        </span>
                      </div>
                    );
                  })}
                </div>
              ) : (
                !ytLoading && (
                  <div className="py-12 text-center text-xs text-zinc-500">
                    Digite um termo acima para pesquisar no YouTube via{" "}
                    <code className="text-zinc-400">yt-dlp</code> e baixar com
                    recorte opcional.
                  </div>
                )
              )}
            </div>
          )}

          {/* TAB 2: MYINSTANTS */}
          {tab === "myinstants" && (
            <div className="space-y-4">
              <div className="flex flex-wrap items-center gap-3">
                <form
                  onSubmit={(e) => void handleMyInstantsSearch(e)}
                  className="flex-1 min-w-[260px] flex items-center gap-2"
                >
                  <div className="relative flex-1">
                    <Search className="w-4 h-4 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2" />
                    <input
                      type="text"
                      value={miQuery}
                      onChange={(e) => setMiQuery(e.target.value)}
                      placeholder="Buscar efeitos no MyInstants (ex: vine boom, cavalo, rapaz)..."
                      className="w-full pl-9 pr-3 py-2.5 rounded-xl bg-studio-950 border border-white/10 text-sm text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-indigo-500"
                    />
                  </div>
                  <button
                    type="submit"
                    disabled={miLoading}
                    className="px-4 py-2.5 rounded-xl bg-indigo-500 hover:bg-indigo-400 text-white text-xs font-semibold flex items-center gap-2 disabled:opacity-50"
                  >
                    {miLoading ? (
                      <Loader2 className="w-4 h-4 animate-spin" />
                    ) : (
                      <Search className="w-4 h-4" />
                    )}
                    <span>Buscar</span>
                  </button>
                </form>

                {/* Destination category toggle */}
                <div className="flex items-center gap-1.5 bg-studio-950 p-1 rounded-xl border border-white/10">
                  <button
                    type="button"
                    onClick={() => setMiCategory("efeitos")}
                    className={`px-3 py-1.5 rounded-lg text-xs font-medium transition-colors ${
                      miCategory === "efeitos"
                        ? "bg-indigo-500/20 text-indigo-200 border border-indigo-400/40"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    Salvar em Efeitos
                  </button>
                  <button
                    type="button"
                    onClick={() => setMiCategory("sons")}
                    className={`px-3 py-1.5 rounded-lg text-xs font-medium transition-colors ${
                      miCategory === "sons"
                        ? "bg-indigo-500/20 text-indigo-200 border border-indigo-400/40"
                        : "text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    Sons / Beats
                  </button>
                </div>
              </div>

              {miResults.length > 0 ? (
                <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
                  {miResults.map((item) => {
                    const isPreviewing =
                      voiceState.preview.remoteUrl === item.mp3Url &&
                      voiceState.preview.isPlaying;
                    const isPreviewLoading =
                      miPreviewLoadingUrl === item.mp3Url;
                    const isDownloading = miDownloadingUrl === item.mp3Url;

                    return (
                      <div
                        key={item.mp3Url}
                        className="rounded-xl bg-studio-950/80 border border-white/10 p-3.5 flex flex-col justify-between gap-3 hover:border-white/20 transition-colors"
                      >
                        <div className="flex items-center gap-3">
                          <span
                            className="w-8 h-8 rounded-full shrink-0 border-2 border-white/20 shadow-inner"
                            style={{ backgroundColor: item.color }}
                          />
                          <p
                            className="text-xs font-semibold text-zinc-100 line-clamp-2"
                            title={item.title}
                          >
                            {item.title}
                          </p>
                        </div>

                        <div className="flex items-center gap-2">
                          <button
                            type="button"
                            disabled={isPreviewLoading}
                            onClick={() => void handleMyInstantsPreview(item)}
                            className={`flex-1 py-1.5 px-2.5 rounded-lg text-xs font-medium flex items-center justify-center gap-1.5 border transition-colors ${
                              isPreviewing
                                ? "bg-emerald-500/20 border-emerald-400/50 text-emerald-300"
                                : "bg-studio-850 border-white/10 text-zinc-300 hover:text-white hover:bg-studio-800"
                            }`}
                          >
                            {isPreviewLoading ? (
                              <Loader2 className="w-3.5 h-3.5 animate-spin" />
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
                            className="flex-1 py-1.5 px-2.5 rounded-lg bg-indigo-500 hover:bg-indigo-400 text-white text-xs font-semibold flex items-center justify-center gap-1.5 disabled:opacity-50"
                          >
                            {isDownloading ? (
                              <Loader2 className="w-3.5 h-3.5 animate-spin" />
                            ) : (
                              <Download className="w-3.5 h-3.5" />
                            )}
                            <span>Baixar</span>
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              ) : (
                !miLoading && (
                  <div className="py-12 text-center text-xs text-zinc-500">
                    Pesquise sons populares do MyInstants, ouça o{" "}
                    <strong className="text-zinc-300">Preview</strong> sem
                    salvar em disco e baixe em 1 clique.
                  </div>
                )
              )}
            </div>
          )}

          {/* TAB 3: LOCAL IMPORT */}
          {tab === "local" && (
            <div className="max-w-xl mx-auto py-6 space-y-5">
              <div className="space-y-2">
                <label className="text-xs font-medium text-zinc-300">
                  Pasta de destino na biblioteca
                </label>
                <div className="grid grid-cols-2 gap-3">
                  <button
                    type="button"
                    onClick={() => setLocalCategory("efeitos")}
                    className={`p-3.5 rounded-xl border text-left transition-all ${
                      localCategory === "efeitos"
                        ? "bg-indigo-500/15 border-indigo-400/60"
                        : "bg-studio-950 border-white/10 hover:border-white/20"
                    }`}
                  >
                    <p className="text-xs font-semibold text-zinc-100">
                      Efeitos (SFX)
                    </p>
                    <p className="text-[11px] text-zinc-400 mt-0.5">
                      Salva em /efeitos e pré-carrega em RAM
                    </p>
                  </button>
                  <button
                    type="button"
                    onClick={() => setLocalCategory("sons")}
                    className={`p-3.5 rounded-xl border text-left transition-all ${
                      localCategory === "sons"
                        ? "bg-indigo-500/15 border-indigo-400/60"
                        : "bg-studio-950 border-white/10 hover:border-white/20"
                    }`}
                  >
                    <p className="text-xs font-semibold text-zinc-100">
                      Sons / Beats
                    </p>
                    <p className="text-[11px] text-zinc-400 mt-0.5">
                      Salva em /sons para preview e Painel DJ
                    </p>
                  </button>
                </div>
              </div>

              <div className="rounded-2xl border-2 border-dashed border-white/15 bg-studio-950/60 p-8 text-center space-y-3">
                <div className="w-12 h-12 rounded-2xl bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400 mx-auto">
                  <FolderOpen className="w-6 h-6" />
                </div>
                <div>
                  <p className="text-sm font-medium text-zinc-100">
                    Selecionar arquivos do computador
                  </p>
                  <p className="text-xs text-zinc-400 mt-1">
                    Suporta <code>.mp3</code>, <code>.wav</code>,{" "}
                    <code>.ogg</code> e <code>.flac</code> (múltipla seleção)
                  </p>
                </div>
                <button
                  type="button"
                  disabled={importingLocal}
                  onClick={() => void handleImportLocal()}
                  className="inline-flex items-center gap-2 px-5 py-2.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-semibold transition-colors disabled:opacity-50"
                >
                  {importingLocal ? (
                    <Loader2 className="w-4 h-4 animate-spin" />
                  ) : (
                    <CheckCircle2 className="w-4 h-4" />
                  )}
                  <span>
                    {importingLocal
                      ? "Importando arquivos..."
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
