import React, { useEffect, useState } from "react";
import {
  AlertTriangle,
  Cable,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Cpu,
  Download,
  ExternalLink,
  FileText,
  FolderCog,
  HardDrive,
  Keyboard,
  Loader2,
  Mic,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Speaker,
  XCircle,
} from "lucide-react";
import { useAppStore } from "../../store/useAppStore";
import type {
  ApoEndpointStatus,
  ApoInjectionMode,
  DjKeyboardBindings,
} from "../../types";

const DEFAULT_DJ_KEYBINDINGS: DjKeyboardBindings = {
  deckACues: ["Digit1", "Digit2", "Digit3", "Digit4"],
  deckBCues: ["Digit5", "Digit6", "Digit7", "Digit8"],
  deckABeatCut: "KeyQ",
  deckBBeatCut: "KeyP",
  deckARoll8: "KeyW",
  deckARoll16: "KeyE",
  deckBRoll8: "KeyI",
  deckBRoll16: "KeyO",
  deckABackspin: "KeyA",
  deckBBackspin: "KeyL",
  deckABrake: "KeyS",
  deckBBrake: "KeyK",
  deckAReverse: "KeyD",
  deckBReverse: "KeyJ",
  crossfaderLeft: "ArrowLeft",
  crossfaderCenter: "ArrowDown",
  crossfaderRight: "ArrowRight",
  miniDockKeys: ["F1", "F2", "F3", "F4", "F5", "F6"],
};

function apoStatusBadge(status: ApoEndpointStatus): {
  label: string;
  classes: string;
} {
  switch (status) {
    case "active":
      return {
        label: "APO Ativo no Microfone",
        classes: "border-signal-green/50 text-signal-green bg-signal-green/10",
      };
    case "waitingAudio":
      return {
        label: "Instalado · Aguardando Áudio",
        classes: "border-signal-amber/50 text-signal-amber bg-signal-amber/10",
      };
    case "enhancementsDisabled":
      return {
        label: "Aprimoramentos Desativados",
        classes: "border-signal-red/60 text-signal-red bg-signal-red/10",
      };
    case "needsReapply":
      return {
        label: "Precisa Reaplicar (Win Update)",
        classes: "border-signal-red/60 text-signal-red bg-signal-red/10",
      };
    default:
      return {
        label: "Não Instalado",
        classes: "border-chassis-700 text-ink-muted bg-chassis-900",
      };
  }
}

export const SettingsTab: React.FC = () => {
  const config = useAppStore((s) => s.config);
  const items = useAppStore((s) => s.items);
  const devices = useAppStore((s) => s.devices);
  const activeDeviceName = useAppStore((s) => s.activeDeviceName);
  const binaryStatus = useAppStore((s) => s.binaryStatus);
  const binaryProgress = useAppStore((s) => s.binaryProgress);
  const installingBinaries = useAppStore((s) => s.installingBinaries);
  const apoStatus = useAppStore((s) => s.apoStatus);
  const apoBusy = useAppStore((s) => s.apoBusy);
  const djConfig = useAppStore((s) => s.djConfig);

  const pickLibraryDirectory = useAppStore((s) => s.pickLibraryDirectory);
  const openLibraryInExplorer = useAppStore((s) => s.openLibraryInExplorer);
  const checkBinaries = useAppStore((s) => s.checkBinaries);
  const installBinaries = useAppStore((s) => s.installBinaries);
  const setOutputDevice = useAppStore((s) => s.setOutputDevice);
  const refreshDevices = useAppStore((s) => s.refreshDevices);
  const refreshApoStatus = useAppStore((s) => s.refreshApoStatus);
  const installApoMicrophone = useAppStore((s) => s.installApoMicrophone);
  const uninstallApoMicrophone = useAppStore((s) => s.uninstallApoMicrophone);
  const setApoMode = useAppStore((s) => s.setApoMode);
  const openApoDebugLog = useAppStore((s) => s.openApoDebugLog);
  const openVbCablePage = useAppStore((s) => s.openVbCablePage);
  const updateDjConfig = useAppStore((s) => s.updateDjConfig);

  const [selectedMicId, setSelectedMicId] = useState<string>("");
  const [selectedApoMode, setSelectedApoMode] =
    useState<ApoInjectionMode>("mixAdditive");
  const [capturingBinding, setCapturingBinding] = useState<string | null>(null);
  const [apoDiagOpen, setApoDiagOpen] = useState<boolean>(false);

  useEffect(() => {
    void checkBinaries();
    void refreshApoStatus();
  }, [checkBinaries, refreshApoStatus]);

  useEffect(() => {
    if (!apoStatus) return;
    setSelectedApoMode(
      apoStatus.config.mode === "passThrough"
        ? "mixAdditive"
        : apoStatus.config.mode
    );
    if (!selectedMicId) {
      const target =
        apoStatus.config.targetEndpointId ??
        apoStatus.microphones.find((m) => m.isDefault)?.endpointId ??
        apoStatus.microphones[0]?.endpointId ??
        "";
      if (target) setSelectedMicId(target);
    }
  }, [apoStatus, selectedMicId]);

  // Capture key for DJ keyboard shortcut customization
  useEffect(() => {
    if (!capturingBinding || !djConfig) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") {
        setCapturingBinding(null);
        return;
      }
      const nextKb: DjKeyboardBindings = {
        ...djConfig.keybindings,
        deckACues: [...djConfig.keybindings.deckACues] as [
          string,
          string,
          string,
          string,
        ],
        deckBCues: [...djConfig.keybindings.deckBCues] as [
          string,
          string,
          string,
          string,
        ],
        miniDockKeys: [...djConfig.keybindings.miniDockKeys] as [
          string,
          string,
          string,
          string,
          string,
          string,
        ],
      };

      if (capturingBinding.startsWith("deckACues.")) {
        nextKb.deckACues[Number(capturingBinding.split(".")[1])] = e.code;
      } else if (capturingBinding.startsWith("deckBCues.")) {
        nextKb.deckBCues[Number(capturingBinding.split(".")[1])] = e.code;
      } else if (capturingBinding.startsWith("miniDockKeys.")) {
        nextKb.miniDockKeys[Number(capturingBinding.split(".")[1])] = e.code;
      } else {
        (nextKb as unknown as Record<string, string>)[capturingBinding] =
          e.code;
      }

      void updateDjConfig({ ...djConfig, keybindings: nextKb });
      setCapturingBinding(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [capturingBinding, djConfig, updateDjConfig]);

  const sfxCount = items.filter((i) => i.category === "efeitos").length;
  const songsCount = items.filter((i) => i.category === "sons").length;
  const missingAnyBinary =
    binaryStatus !== null &&
    (!binaryStatus.ytDlpInstalled || !binaryStatus.ffmpegInstalled);

  const selectedMic =
    apoStatus?.microphones.find((m) => m.endpointId === selectedMicId) ?? null;
  const selectedMicInstalled =
    selectedMic !== null &&
    (selectedMic.status === "active" ||
      selectedMic.status === "waitingAudio" ||
      selectedMic.status === "enhancementsDisabled");

  const kb = djConfig?.keybindings ?? DEFAULT_DJ_KEYBINDINGS;
  const keyBindingRows: Array<{ id: string; label: string; code: string }> = [
    { id: "deckACues.0", label: "Deck A · Hot Cue 1", code: kb.deckACues[0] },
    { id: "deckACues.1", label: "Deck A · Hot Cue 2", code: kb.deckACues[1] },
    { id: "deckACues.2", label: "Deck A · Hot Cue 3", code: kb.deckACues[2] },
    { id: "deckACues.3", label: "Deck A · Hot Cue 4", code: kb.deckACues[3] },
    { id: "deckBCues.0", label: "Deck B · Hot Cue 1", code: kb.deckBCues[0] },
    { id: "deckBCues.1", label: "Deck B · Hot Cue 2", code: kb.deckBCues[1] },
    { id: "deckBCues.2", label: "Deck B · Hot Cue 3", code: kb.deckBCues[2] },
    { id: "deckBCues.3", label: "Deck B · Hot Cue 4", code: kb.deckBCues[3] },
    { id: "deckABeatCut", label: "Deck A · Beat Cut", code: kb.deckABeatCut },
    { id: "deckBBeatCut", label: "Deck B · Beat Cut", code: kb.deckBBeatCut },
    { id: "deckARoll8", label: "Deck A · Roll 1/8", code: kb.deckARoll8 },
    { id: "deckARoll16", label: "Deck A · Roll 1/16", code: kb.deckARoll16 },
    { id: "deckBRoll8", label: "Deck B · Roll 1/8", code: kb.deckBRoll8 },
    { id: "deckBRoll16", label: "Deck B · Roll 1/16", code: kb.deckBRoll16 },
    { id: "deckABackspin", label: "Deck A · Backspin", code: kb.deckABackspin },
    { id: "deckBBackspin", label: "Deck B · Backspin", code: kb.deckBBackspin },
    { id: "deckABrake", label: "Deck A · Vinyl Brake", code: kb.deckABrake },
    { id: "deckBBrake", label: "Deck B · Vinyl Brake", code: kb.deckBBrake },
    { id: "deckAReverse", label: "Deck A · Reverse", code: kb.deckAReverse },
    { id: "deckBReverse", label: "Deck B · Reverse", code: kb.deckBReverse },
    { id: "crossfaderLeft", label: "Crossfader ← A", code: kb.crossfaderLeft },
    {
      id: "crossfaderCenter",
      label: "Crossfader Centro",
      code: kb.crossfaderCenter,
    },
    {
      id: "crossfaderRight",
      label: "Crossfader B →",
      code: kb.crossfaderRight,
    },
    { id: "miniDockKeys.0", label: "Mini-Dock Pad 1", code: kb.miniDockKeys[0] },
    { id: "miniDockKeys.1", label: "Mini-Dock Pad 2", code: kb.miniDockKeys[1] },
    { id: "miniDockKeys.2", label: "Mini-Dock Pad 3", code: kb.miniDockKeys[2] },
    { id: "miniDockKeys.3", label: "Mini-Dock Pad 4", code: kb.miniDockKeys[3] },
    { id: "miniDockKeys.4", label: "Mini-Dock Pad 5", code: kb.miniDockKeys[4] },
    { id: "miniDockKeys.5", label: "Mini-Dock Pad 6", code: kb.miniDockKeys[5] },
  ];

  return (
    <div className="h-full overflow-y-auto p-4">
      <div className="max-w-4xl mx-auto space-y-4">
        <div className="border-b border-chassis-700 pb-2.5 flex items-baseline justify-between gap-4">
          <div>
            <h1 className="text-[14px] font-semibold text-ink-primary">
              Configurações do Sistema
            </h1>
            <p className="text-[12px] text-ink-muted mt-0.5">
              Saída Virtual / Injeção Direta APO, Biblioteca Viva, Binários CLI,
              Motor de Áudio e Atalhos DJ.
            </p>
          </div>
          <span className="text-[10px] font-mono text-ink-muted">
            %APPDATA%\OpenSound\
          </span>
        </div>

        {/* MODULE 0: Saída Virtual / Injeção Direta no Microfone (Windows APO — Sem VB-CABLE) */}
        <section className="rounded-[4px] bg-chassis-900 border border-chassis-700 overflow-hidden">
          <div className="px-4 py-2.5 border-b border-chassis-700 bg-chassis-950 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <Mic className="w-3.5 h-3.5 text-signal-amber" />
              <h2 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                Saída Virtual / Injeção Direta no Microfone (Windows APO — Sem
                VB-CABLE)
              </h2>
            </div>

            <div className="flex items-center gap-2">
              {selectedMic && (
                <span
                  className={`text-[9.5px] font-mono uppercase px-2 py-0.5 rounded-[2px] border ${
                    apoStatusBadge(selectedMic.status).classes
                  }`}
                >
                  {apoStatusBadge(selectedMic.status).label}
                </span>
              )}
              <button
                type="button"
                onClick={() => void refreshApoStatus()}
                className="flex items-center gap-1 px-2 py-1 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[10.5px] text-ink-secondary hover:text-ink-primary"
              >
                <RefreshCw className="w-3 h-3" />
                <span>Status</span>
              </button>
            </div>
          </div>

          <div className="p-4 space-y-3">
            <p className="text-[12px] text-ink-secondary leading-relaxed">
              O módulo nativo{" "}
              <code className="font-mono text-ink-primary">
                OpenSoundAPO.dll
              </code>{" "}
              injeta o barramento{" "}
              <code className="font-mono text-signal-amber">B1</code>{" "}
              (Voicepad, Painel DJ e Mixador) diretamente no seu microfone
              padrão do Windows em User-Mode. Se o OpenSound estiver fechado, o
              APO entra automaticamente em{" "}
              <span className="text-signal-green font-medium">
                Pass-Through seguro
              </span>{" "}
              e seu microfone nunca fica mudo.
            </p>

            {apoStatus && !apoStatus.dllAvailable && (
              <div className="p-2.5 rounded-[3px] bg-well border border-signal-red/50 text-[11px] text-signal-red flex items-center gap-2">
                <AlertTriangle className="w-4 h-4 shrink-0" />
                <span>
                  OpenSoundAPO.dll não localizado na pasta resources da
                  instalação.
                </span>
              </div>
            )}

            {/* Physical Microphone Selector + Injection Mode */}
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              <div className="rounded-[3px] bg-well border border-chassis-700 p-3 space-y-1.5">
                <label
                  htmlFor="apo-mic-select"
                  className="text-[9.5px] font-mono uppercase tracking-[0.08em] text-ink-muted block"
                >
                  Microfone Físico Alvo
                </label>
                <select
                  id="apo-mic-select"
                  value={selectedMicId}
                  onChange={(e) => setSelectedMicId(e.target.value)}
                  className="w-full h-8 px-2 rounded-[2px] bg-chassis-900 border border-chassis-600 text-[12px] text-ink-primary focus:outline-none focus:border-signal-amber"
                >
                  {(apoStatus?.microphones ?? []).length === 0 && (
                    <option value="" className="bg-chassis-900">
                      Nenhum microfone físico encontrado
                    </option>
                  )}
                  {(apoStatus?.microphones ?? []).map((mic) => (
                    <option
                      key={mic.endpointId}
                      value={mic.endpointId}
                      className="bg-chassis-900"
                    >
                      {mic.name}
                      {mic.isDefault ? " (Padrão)" : ""}
                    </option>
                  ))}
                </select>
                {apoStatus && apoStatus.micSampleRate > 0 && (
                  <p className="text-[10px] font-mono tabular-nums text-ink-muted">
                    Formato detectado pelo APO:{" "}
                    {(apoStatus.micSampleRate / 1000).toFixed(1)} kHz ·{" "}
                    {apoStatus.micChannels === 1
                      ? "Mono"
                      : `${apoStatus.micChannels}ch`}
                  </p>
                )}
              </div>

              <div className="rounded-[3px] bg-well border border-chassis-700 p-3 space-y-1.5">
                <span className="text-[9.5px] font-mono uppercase tracking-[0.08em] text-ink-muted block">
                  Modo de Injeção do Barramento B1
                </span>
                <div className="grid grid-cols-2 gap-1.5">
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedApoMode("mixAdditive");
                      if (apoStatus?.config.enabled) {
                        void setApoMode("mixAdditive", true);
                      }
                    }}
                    className={`p-2 rounded-[2px] border text-left transition-colors duration-75 ${
                      selectedApoMode === "mixAdditive"
                        ? "bg-signal-amber/15 border-signal-amber text-ink-primary"
                        : "bg-chassis-900 border-chassis-700 text-ink-secondary hover:text-ink-primary"
                    }`}
                  >
                    <p className="text-[11px] font-semibold">
                      Modo Soma (Padrão)
                    </p>
                    <p className="text-[9.5px] text-ink-muted leading-tight mt-0.5">
                      Soma B1 ao mic bruto (sem eco)
                    </p>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedApoMode("replaceWithBus");
                      if (apoStatus?.config.enabled) {
                        void setApoMode("replaceWithBus", true);
                      }
                    }}
                    className={`p-2 rounded-[2px] border text-left transition-colors duration-75 ${
                      selectedApoMode === "replaceWithBus"
                        ? "bg-signal-blue/15 border-signal-blue text-ink-primary"
                        : "bg-chassis-900 border-chassis-700 text-ink-secondary hover:text-ink-primary"
                    }`}
                  >
                    <p className="text-[11px] font-semibold">Modo Processado</p>
                    <p className="text-[9.5px] text-ink-muted leading-tight mt-0.5">
                      Usa Gate/Comp/EQ do OpenSound na voz
                    </p>
                  </button>
                </div>
              </div>
            </div>

            {/* Action Buttons: Install / Reapply + 1-Click Restore Original + Optional VB-CABLE */}
            <div className="flex flex-wrap items-center justify-between gap-2.5 pt-1">
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={apoBusy || !selectedMic || !apoStatus?.dllAvailable}
                  onClick={() => {
                    if (!selectedMic) return;
                    void installApoMicrophone(
                      selectedMic.endpointId,
                      selectedMic.name,
                      selectedApoMode
                    );
                  }}
                  className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-[3px] bg-signal-amber hover:bg-[#fbbf24] text-chassis-950 text-[12px] font-semibold disabled:opacity-45"
                >
                  {apoBusy ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Mic className="w-3.5 h-3.5" />
                  )}
                  <span>
                    {selectedMic?.status === "needsReapply"
                      ? "Reaplicar no Microfone (UAC)"
                      : selectedMicInstalled
                        ? "Reativar / Atualizar no Microfone"
                        : "Ativar no Microfone (UAC)"}
                  </span>
                </button>

                {selectedMic &&
                  (selectedMicInstalled ||
                    selectedMic.status === "needsReapply") && (
                    <button
                      type="button"
                      disabled={apoBusy}
                      onClick={() =>
                        void uninstallApoMicrophone(selectedMic.endpointId)
                      }
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded-[3px] bg-chassis-800 hover:bg-signal-red/20 border border-signal-red/50 text-signal-red text-[12px] font-medium disabled:opacity-45"
                    >
                      <RotateCcw className="w-3.5 h-3.5" />
                      <span>Desativar e Restaurar Microfone</span>
                    </button>
                  )}
              </div>

              <button
                type="button"
                onClick={() => void openVbCablePage()}
                className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-[3px] bg-well hover:bg-chassis-800 border border-chassis-700 text-[11px] text-ink-secondary hover:text-ink-primary"
              >
                <Cable className="w-3.5 h-3.5 text-ink-muted" />
                <span>Alternativa: VB-CABLE (B1 + B2)</span>
                <ExternalLink className="w-3 h-3 text-ink-muted" />
              </button>
            </div>

            {/* Expandable APO Diagnostics Drawer */}
            <div className="rounded-[3px] bg-well border border-chassis-700 overflow-hidden">
              <button
                type="button"
                onClick={() => setApoDiagOpen((prev) => !prev)}
                aria-expanded={apoDiagOpen}
                className="w-full px-3 py-2 flex items-center justify-between text-left hover:bg-chassis-800/50 transition-colors duration-75"
              >
                <div className="flex items-center gap-2">
                  {apoDiagOpen ? (
                    <ChevronDown className="w-3.5 h-3.5 text-ink-muted" />
                  ) : (
                    <ChevronRight className="w-3.5 h-3.5 text-ink-muted" />
                  )}
                  <span className="text-[10px] font-mono uppercase tracking-[0.08em] text-ink-secondary font-semibold">
                    Diagnóstico APO
                  </span>
                </div>
                <div className="flex items-center gap-2 text-[10px] font-mono tabular-nums">
                  <span
                    className={
                      apoStatus?.diagnostics.sharedMemReady
                        ? "text-signal-green"
                        : "text-signal-amber"
                    }
                  >
                    SHM:{" "}
                    {apoStatus?.diagnostics.sharedMemReady
                      ? "OK"
                      : "INDISPONÍVEL"}
                  </span>
                  <span className="text-chassis-600">|</span>
                  <span className="text-ink-muted">
                    FRAMES:{" "}
                    {(
                      apoStatus?.diagnostics.framesProcessed ?? 0
                    ).toLocaleString("pt-BR")}
                  </span>
                </div>
              </button>

              {apoDiagOpen && (
                <div className="px-3 pb-3 pt-2 border-t border-chassis-700 space-y-2 text-[11px]">
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    <div className="p-2 rounded-[2px] bg-chassis-950 border border-chassis-700">
                      <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-muted block">
                        DLL Instalada (Session 0)
                      </span>
                      <p className="font-mono text-[10.5px] text-ink-primary break-all mt-0.5">
                        {apoStatus?.diagnostics.installedDllPath ??
                          "C:\\ProgramData\\OpenSound\\bin\\OpenSoundAPO.dll"}
                      </p>
                      <span
                        className={`inline-block mt-1 text-[9px] font-mono uppercase px-1.5 py-0.5 rounded-[2px] border ${
                          apoStatus?.diagnostics.dllInstalled
                            ? "border-signal-green/40 text-signal-green bg-signal-green/10"
                            : "border-chassis-700 text-ink-muted bg-chassis-900"
                        }`}
                      >
                        {apoStatus?.diagnostics.dllInstalled
                          ? "Instalada"
                          : "Aguardando ativação"}
                      </span>
                    </div>

                    <div className="p-2 rounded-[2px] bg-chassis-950 border border-chassis-700">
                      <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-muted block">
                        Compilação / Assinatura
                      </span>
                      <p className="font-mono text-[10.5px] text-ink-primary mt-0.5">
                        {apoStatus?.diagnostics.dllBuildStatus ??
                          "Verificando..."}
                      </p>
                      <p className="font-mono text-[9.5px] tabular-nums text-ink-muted mt-1">
                        Frames APO:{" "}
                        <span className="text-ink-primary">
                          {(
                            apoStatus?.diagnostics.framesProcessed ?? 0
                          ).toLocaleString("pt-BR")}
                        </span>{" "}
                        · HB APO:{" "}
                        <span className="text-ink-primary">
                          {apoStatus?.diagnostics.apoHeartbeatMs
                            ? `${apoStatus.diagnostics.apoHeartbeatMs} ms`
                            : "0"}
                        </span>
                      </p>
                    </div>
                  </div>

                  <div className="p-2 rounded-[2px] bg-chassis-950 border border-chassis-700 flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0">
                      <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-muted block">
                        Memória Compartilhada (apo_bridge.shm)
                      </span>
                      <p className="font-mono text-[10.5px] text-ink-primary break-all mt-0.5">
                        {apoStatus?.diagnostics.sharedMemPath ??
                          "C:\\ProgramData\\OpenSound\\apo_bridge.shm"}
                      </p>
                    </div>
                    <span
                      className={`text-[9px] font-mono uppercase px-1.5 py-0.5 rounded-[2px] border shrink-0 ${
                        apoStatus?.diagnostics.sharedMemReady
                          ? "border-signal-green/40 text-signal-green bg-signal-green/10"
                          : "border-signal-red/50 text-signal-red bg-signal-red/10"
                      }`}
                    >
                      {apoStatus?.diagnostics.sharedMemReady
                        ? "Mapeada (Session 0/1)"
                        : "Não mapeada"}
                    </span>
                  </div>

                  {apoStatus?.diagnostics.lastLogLine && (
                    <div className="p-2 rounded-[2px] bg-chassis-950 border border-chassis-700">
                      <span className="text-[9px] font-mono uppercase tracking-[0.08em] text-ink-muted block">
                        Último Registro (apo_debug.log)
                      </span>
                      <p className="font-mono text-[10px] text-ink-secondary break-all mt-0.5">
                        {apoStatus.diagnostics.lastLogLine}
                      </p>
                    </div>
                  )}

                  <div className="flex items-center justify-between gap-2 pt-0.5">
                    <span className="text-[9.5px] font-mono text-ink-muted truncate">
                      {apoStatus?.diagnostics.debugLogPath ??
                        "C:\\ProgramData\\OpenSound\\apo_debug.log"}
                    </span>
                    <div className="flex items-center gap-1.5 shrink-0">
                      <button
                        type="button"
                        onClick={() => void refreshApoStatus()}
                        className="flex items-center gap-1 px-2 py-1 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[10px] text-ink-secondary hover:text-ink-primary"
                      >
                        <RefreshCw className="w-3 h-3" />
                        <span>Atualizar</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => void openApoDebugLog()}
                        className="flex items-center gap-1 px-2.5 py-1 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[10px] font-medium text-ink-primary"
                      >
                        <FileText className="w-3 h-3 text-signal-amber" />
                        <span>Abrir Log</span>
                      </button>
                    </div>
                  </div>
                </div>
              )}
            </div>
          </div>
        </section>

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
                  /sons (Decks &amp; Beats)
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
                  library.json (BPM + Cues)
                </p>
              </div>
            </div>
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
                Motor de Áudio Lock-Free (WASAPI + Pure Rust DJ DSP + APO)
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

        {/* MODULE 4: Customizable DJ Keyboard Performance Bindings */}
        <section className="rounded-[4px] bg-chassis-900 border border-chassis-700 overflow-hidden">
          <div className="px-4 py-2.5 border-b border-chassis-700 bg-chassis-950 flex items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <Keyboard className="w-3.5 h-3.5 text-signal-blue" />
              <h2 className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold">
                Atalhos do Modo Teclado DJ (Customizáveis)
              </h2>
            </div>

            <button
              type="button"
              onClick={() => {
                if (djConfig) {
                  void updateDjConfig({
                    ...djConfig,
                    keybindings: DEFAULT_DJ_KEYBINDINGS,
                  });
                }
              }}
              className="flex items-center gap-1 px-2.5 py-1 rounded-[3px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-[10.5px] text-ink-secondary hover:text-ink-primary"
            >
              <RotateCcw className="w-3 h-3" />
              <span>Restaurar Padrão</span>
            </button>
          </div>

          <div className="p-4">
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-1.5">
              {keyBindingRows.map((row) => {
                const isCapturing = capturingBinding === row.id;
                return (
                  <div
                    key={row.id}
                    className="px-2.5 py-1.5 rounded-[3px] bg-well border border-chassis-700 flex items-center justify-between gap-2"
                  >
                    <span className="text-[10.5px] text-ink-secondary truncate">
                      {row.label}
                    </span>
                    <button
                      type="button"
                      onClick={() =>
                        setCapturingBinding(isCapturing ? null : row.id)
                      }
                      className={`px-2 py-0.5 rounded-[2px] border text-[10px] font-mono font-semibold shrink-0 ${
                        isCapturing
                          ? "bg-signal-amber text-chassis-950 border-signal-amber"
                          : "bg-chassis-900 border-chassis-600 text-ink-primary hover:border-signal-amber"
                      }`}
                    >
                      {isCapturing ? "PRESSIONE..." : row.code}
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        </section>

        {/* Footer System Spec */}
        <div className="px-3.5 py-2.5 rounded-[4px] bg-chassis-950 border border-chassis-700/70 flex flex-wrap items-center justify-between gap-3 text-[11px] font-mono text-ink-muted">
          <div className="flex items-center gap-2">
            <ShieldCheck className="w-3.5 h-3.5 text-signal-amber" />
            <span>OpenSound v0.3.4 (Fase 3) | dev.opensound.app</span>
          </div>
          <span>Licença MIT</span>
        </div>
      </div>
    </div>
  );
};
