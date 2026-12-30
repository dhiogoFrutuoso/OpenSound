import React, { useEffect, useMemo, useState } from "react";
import {
  AppWindow,
  CheckCircle2,
  Mic,
  Plus,
  RefreshCw,
  Sliders,
} from "lucide-react";
import { clearMixerMeters, ingestMixerMeterFrame } from "../../lib/mixerMeters";
import { tauriApi } from "../../lib/tauri";
import { useAppStore } from "../../store/useAppStore";
import type { MixerBusId } from "../../types";
import { DspInspectorRack } from "../mixer/DspInspectorRack";
import { MasterBusStrip } from "../mixer/MasterBusStrip";
import { MixerChannelStrip } from "../mixer/MixerChannelStrip";
import { VirtualCableBanner } from "../mixer/VirtualCableBanner";

type SelectedChannel =
  | { kind: "strip"; id: string }
  | { kind: "master"; id: MixerBusId };

export const MixerTab: React.FC = () => {
  const mixer = useAppStore((s) => s.mixer);
  const mixerDevices = useAppStore((s) => s.mixerDevices);
  const audioSessions = useAppStore((s) => s.audioSessions);
  const refreshingMixer = useAppStore((s) => s.refreshingMixer);
  const apoStatus = useAppStore((s) => s.apoStatus);

  const refreshMixerHardware = useAppStore((s) => s.refreshMixerHardware);
  const refreshAudioSessions = useAppStore((s) => s.refreshAudioSessions);
  const refreshApoStatus = useAppStore((s) => s.refreshApoStatus);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const setStripHardwareDevice = useAppStore((s) => s.setStripHardwareDevice);
  const setStripAppProcess = useAppStore((s) => s.setStripAppProcess);
  const updateStripParams = useAppStore((s) => s.updateStripParams);
  const addAppStrip = useAppStore((s) => s.addAppStrip);
  const removeAppStrip = useAppStore((s) => s.removeAppStrip);
  const setMasterBusDevice = useAppStore((s) => s.setMasterBusDevice);
  const updateMasterParams = useAppStore((s) => s.updateMasterParams);
  const clearAllSolo = useAppStore((s) => s.clearAllSolo);
  const openVbCablePage = useAppStore((s) => s.openVbCablePage);

  const [selected, setSelected] = useState<SelectedChannel>({
    kind: "strip",
    id: "hw-1",
  });

  // Subscribe to ~45 FPS zero-rerender VU meter Tauri Channel while Mixer tab is mounted
  useEffect(() => {
    void refreshMixerHardware(false);
    void refreshAudioSessions();
    void refreshApoStatus();

    void tauriApi.subscribeMixerMeters((frame) => {
      ingestMixerMeterFrame(frame);
    });

    return () => {
      void tauriApi.unsubscribeMixerMeters();
      clearMixerMeters();
    };
  }, [refreshMixerHardware, refreshAudioSessions, refreshApoStatus]);

  const appStripCount = useMemo(
    () => mixer?.strips.filter((s) => s.kind === "app").length ?? 0,
    [mixer]
  );

  const anySoloActive = useMemo(
    () => mixer?.strips.some((s) => s.solo) ?? false,
    [mixer]
  );

  const selectedStrip = useMemo(() => {
    if (!mixer || selected.kind !== "strip") return null;
    return (
      mixer.strips.find((s) => s.id === selected.id) ?? mixer.strips[0] ?? null
    );
  }, [mixer, selected]);

  const selectedMaster = useMemo(() => {
    if (!mixer || selected.kind !== "master") return null;
    return mixer.masters.find((m) => m.id === selected.id) ?? null;
  }, [mixer, selected]);

  const captureDevices = mixerDevices?.captureDevices ?? [];
  const renderDevices = mixerDevices?.renderDevices ?? [];
  const virtualCableDetected = mixerDevices?.virtualCable.detected ?? false;
  const apoActiveOrInstalled =
    Boolean(apoStatus?.anyInstalled) || Boolean(apoStatus?.config.enabled);
  const apoTargetEndpoint = apoStatus?.config.targetEndpointId ?? null;
  const apoAdditiveMode =
    Boolean(apoStatus?.config.enabled) &&
    apoStatus?.config.mode === "mixAdditive";

  if (!mixer) {
    return (
      <div className="h-full flex items-center justify-center text-[12px] font-mono text-ink-muted">
        Inicializando motor de mixagem WASAPI 48 kHz...
      </div>
    );
  }

  return (
    <div className="h-full flex flex-col bg-chassis-950 overflow-hidden">
      {/* Top Console Control Bar */}
      <div className="shrink-0 h-10 px-3 border-b border-chassis-700 bg-chassis-900 flex items-center justify-between gap-3">
        <div className="flex items-center gap-2.5 min-w-0">
          <Sliders className="w-3.5 h-3.5 text-signal-amber shrink-0" />
          <span className="text-[11px] font-mono uppercase tracking-[0.08em] text-ink-primary font-semibold truncate">
            MIXADOR EM TEMPO REAL · WASAPI + LOOPBACK
          </span>
          <span className="hidden md:inline text-[10px] font-mono tabular-nums px-1.5 py-0.5 rounded-[2px] bg-well border border-chassis-700 text-ink-muted">
            {mixer.strips.length} ENTRADAS · {mixer.masters.length} MASTERS · 48.0 kHz
          </span>

          {apoStatus?.config.enabled ? (
            <button
              type="button"
              onClick={() => setActiveTab("configuracoes")}
              title="Injeção Direta APO configurada no microfone físico"
              className={`hidden xl:flex items-center gap-1 text-[10px] font-mono px-1.5 py-0.5 rounded-[2px] bg-well border ${
                apoStatus.apoFlowing
                  ? "border-signal-green/50 text-signal-green"
                  : "border-signal-amber/50 text-signal-amber"
              }`}
            >
              <Mic className="w-3 h-3" />
              {apoStatus.apoFlowing
                ? "APO ATIVO NO MICROFONE"
                : "APO · AGUARDANDO ÁUDIO"}
            </button>
          ) : (
            mixerDevices?.virtualCable.detected && (
              <span
                title={mixerDevices.virtualCable.detectedDevices.join(", ")}
                className="hidden xl:flex items-center gap-1 text-[10px] font-mono px-1.5 py-0.5 rounded-[2px] bg-well border border-signal-green/40 text-signal-green"
              >
                <CheckCircle2 className="w-3 h-3" />
                CABO VIRTUAL PRONTO
              </span>
            )
          )}

          {anySoloActive && (
            <button
              type="button"
              onClick={clearAllSolo}
              className="px-2 py-0.5 rounded-[2px] bg-signal-yellow text-chassis-950 text-[10px] font-mono font-bold hover:bg-[#facc15]"
            >
              SOLO ATIVO · LIMPAR
            </button>
          )}
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            disabled={appStripCount >= 6}
            onClick={() => void addAppStrip()}
            title="Adicionar novo strip de captura de aplicativo (até 6)"
            className="flex items-center gap-1 px-2.5 py-1 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-ink-primary text-[11px] font-medium disabled:opacity-40 transition-colors duration-75"
          >
            <Plus className="w-3 h-3 text-signal-blue" />
            <span>App Strip</span>
          </button>

          <button
            type="button"
            onClick={() => void refreshAudioSessions()}
            title="Atualizar lista de processos com sessões de áudio ativas (IAudioSessionManager2)"
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-ink-secondary hover:text-ink-primary text-[11px] transition-colors duration-75"
          >
            <AppWindow className="w-3 h-3 text-signal-blue" />
            <span className="hidden sm:inline">Atualizar Apps</span>
          </button>

          <button
            type="button"
            disabled={refreshingMixer}
            onClick={() => void refreshMixerHardware(false)}
            title="Reescanear dispositivos WASAPI de entrada, saída e cabos virtuais"
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-[2px] bg-chassis-800 hover:bg-chassis-700 border border-chassis-600 text-ink-secondary hover:text-ink-primary text-[11px] disabled:opacity-50 transition-colors duration-75"
          >
            <RefreshCw
              className={`w-3 h-3 ${refreshingMixer ? "animate-spin" : ""}`}
            />
            <span className="hidden sm:inline">Dispositivos</span>
          </button>
        </div>
      </div>

      {/* Virtual Output Assistant Banner (Direct Mic APO Recommended, VB-CABLE optional) */}
      {mixerDevices !== null && !virtualCableDetected && !apoActiveOrInstalled && (
        <VirtualCableBanner
          refreshing={refreshingMixer}
          onConfigureDirectApo={() => setActiveTab("configuracoes")}
          onOpenVbCable={() => void openVbCablePage()}
          onRecheck={() => {
            void refreshMixerHardware(true);
            void refreshApoStatus();
          }}
        />
      )}

      {/* Main Horizontal Mixing Console Bay (Inputs scrollable if expanded | Masters pinned on right) */}
      <div className="flex-1 min-h-0 flex items-stretch gap-2.5 px-3 py-2 overflow-y-auto overflow-x-hidden">
        {/* Input Strips Bank */}
        <div className="flex-1 min-w-0 flex flex-col gap-1.5">
          <div className="flex items-center justify-between px-0.5 text-[9.5px] font-mono uppercase tracking-[0.06em] text-ink-muted">
            <span className="truncate">
              ENTRADAS · HARDWARE (1–3) · APPS (LOOPBACK) · INTERNO
            </span>
            <span className="hidden xl:inline shrink-0">
              CLIQUE NO CANAL PARA AJUSTAR DSP
            </span>
          </div>

          <div className="flex-1 min-h-0 overflow-x-auto pb-0.5">
            <div className="flex items-stretch gap-1.5 h-full w-full min-w-max">
              {mixer.strips.map((strip) => (
                <MixerChannelStrip
                  key={strip.id}
                  strip={strip}
                  captureDevices={captureDevices}
                  audioSessions={audioSessions}
                  canRemove={strip.kind === "app" && appStripCount > 2}
                  isSelected={
                    selected.kind === "strip" && selected.id === strip.id
                  }
                  anySoloActive={anySoloActive}
                  apoB1AutoExcluded={
                    apoAdditiveMode &&
                    strip.kind === "hardware" &&
                    strip.deviceId !== null &&
                    (strip.deviceId === "default" ||
                      strip.deviceId === apoTargetEndpoint)
                  }
                  onSelect={() => setSelected({ kind: "strip", id: strip.id })}
                  onUpdate={updateStripParams}
                  onSelectHardwareDevice={(devId, devName) =>
                    void setStripHardwareDevice(strip.id, devId, devName)
                  }
                  onSelectAppProcess={(pid, appName) =>
                    void setStripAppProcess(strip.id, pid, appName)
                  }
                  onRemove={() => {
                    if (selected.kind === "strip" && selected.id === strip.id) {
                      setSelected({ kind: "strip", id: "hw-1" });
                    }
                    void removeAppStrip(strip.id);
                  }}
                />
              ))}
            </div>
          </div>
        </div>

        {/* Machined Console Divider */}
        <div className="w-px bg-chassis-600 my-4 shrink-0" />

        {/* Master Output Buses Bank (A1–A3 Physical | B1–B2 Virtual) — Always visible on right */}
        <div className="shrink-0 flex flex-col gap-1.5">
          <div className="flex items-center justify-between px-0.5 text-[9.5px] font-mono uppercase tracking-[0.06em]">
            <span className="text-signal-blue">FÍSICAS (A1–A3)</span>
            <span className="text-signal-amber">VIRTUAIS (B1–B2)</span>
          </div>

          <div className="flex items-stretch gap-1.5 flex-1">
            {mixer.masters.map((master) => (
              <MasterBusStrip
                key={master.id}
                master={master}
                renderDevices={renderDevices}
                apoStatus={apoStatus}
                isSelected={
                  selected.kind === "master" && selected.id === master.id
                }
                onSelect={() => setSelected({ kind: "master", id: master.id })}
                onSelectDevice={(devId) => {
                  void setMasterBusDevice(master.id, devId).then(() => {
                    if (master.id === "B1") void refreshApoStatus();
                  });
                }}
                onOpenApoSettings={() => setActiveTab("configuracoes")}
                onUpdate={updateMasterParams}
              />
            ))}
          </div>
        </div>
      </div>

      {/* Bottom Selected-Channel DSP Rack Inspector */}
      <DspInspectorRack
        selectedStrip={selectedStrip}
        selectedMaster={selectedMaster}
        onUpdateStrip={updateStripParams}
        onUpdateMaster={updateMasterParams}
      />
    </div>
  );
};
