import React, { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { GlobalFooter } from "./components/layout/GlobalFooter";
import { ToastStack } from "./components/layout/ToastStack";
import { TopNav } from "./components/layout/TopNav";
import { ChangeLibraryDirModal } from "./components/modals/ChangeLibraryDirModal";
import { DownloadModal } from "./components/modals/DownloadModal";
import { DjPanelTab } from "./components/tabs/DjPanelTab";
import { MixerTab } from "./components/tabs/MixerTab";
import { SettingsTab } from "./components/tabs/SettingsTab";
import { VoicepadTab } from "./components/tabs/VoicepadTab";
import { useAppStore } from "./store/useAppStore";
import type { SoundItem, VoiceStateEvent } from "./types";

export const App: React.FC = () => {
  const activeTab = useAppStore((s) => s.activeTab);
  const initialize = useAppStore((s) => s.initialize);
  const setItemsFromEvent = useAppStore((s) => s.setItemsFromEvent);
  const setVoiceStateFromEvent = useAppStore((s) => s.setVoiceStateFromEvent);

  useEffect(() => {
    void initialize();

    const unlistenLibrary = listen<SoundItem[]>("library:updated", (event) => {
      setItemsFromEvent(event.payload);
    });

    const unlistenVoice = listen<VoiceStateEvent>(
      "audio:voice-state",
      (event) => {
        setVoiceStateFromEvent(event.payload);
      }
    );

    return () => {
      void unlistenLibrary.then((fn) => fn());
      void unlistenVoice.then((fn) => fn());
    };
  }, [initialize, setItemsFromEvent, setVoiceStateFromEvent]);

  return (
    <div className="h-screen w-screen flex flex-col bg-chassis-950 text-ink-primary overflow-hidden">
      <TopNav />

      <main className="flex-1 min-h-0 overflow-hidden bg-chassis-950">
        {activeTab === "mixador" && <MixerTab />}
        {activeTab === "voicepad" && <VoicepadTab />}
        {activeTab === "dj" && <DjPanelTab />}
        {activeTab === "configuracoes" && <SettingsTab />}
      </main>

      <GlobalFooter />

      <DownloadModal />
      <ChangeLibraryDirModal />
      <ToastStack />
    </div>
  );
};

export default App;
