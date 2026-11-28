import { useState } from "react";
import {
  useAbletonStatus,
  useConfig,
  useObsStatus,
  useSurface,
  useVmStatus,
  useWinAudioStatus,
  useXTouchStatus,
} from "./hooks/useBackend";
import { DialogHost, Toaster } from "./components/feedback";
import { EditorPage } from "./editor/EditorPage";
import { ConnectionsPage } from "./pages/ConnectionsPage";
import { DiagnosticPage } from "./pages/DiagnosticPage";
import { ProfilesPage } from "./pages/ProfilesPage";
import { SettingsPage } from "./pages/SettingsPage";
import { NavRail, type Page } from "./shell/NavRail";
import { abletonSummary, obsSummary, vmSummary, winSummary, xtouchSummary } from "./shell/status";
import { TopBar } from "./shell/TopBar";

export default function App() {
  const config = useConfig();
  const vm = useVmStatus();
  const obs = useObsStatus();
  const ableton = useAbletonStatus();
  const win = useWinAudioStatus();
  const xtouch = useXTouchStatus();
  const surface = useSurface();
  const [page, setPage] = useState<Page>("editor");

  const statuses = [xtouchSummary(xtouch), vmSummary(vm), obsSummary(obs), abletonSummary(ableton), winSummary(win)];

  return (
    <div className="flex h-full">
      <NavRail page={page} onPage={setPage} alert={!xtouch?.connected} />
      <div className="flex min-w-0 flex-1 flex-col">
        <TopBar
          config={config}
          statuses={statuses}
          onManageProfiles={() => setPage("profiles")}
          onConnections={() => setPage("connections")}
        />
        <main className="min-h-0 flex-1">
          {!config ? (
            <div className="grid h-full place-items-center text-sm text-ink-muted">Loading the configuration...</div>
          ) : page === "editor" ? (
            <EditorPage config={config} surface={surface} vm={vm} obs={obs} win={win} onPage={setPage} />
          ) : page === "profiles" ? (
            <ProfilesPage config={config} onEdit={() => setPage("editor")} />
          ) : page === "connections" ? (
            <ConnectionsPage config={config} xtouch={xtouch} vm={vm} obs={obs} ableton={ableton} win={win} />
          ) : page === "diagnostic" ? (
            <DiagnosticPage connected={xtouch?.connected ?? false} />
          ) : (
            <SettingsPage config={config} />
          )}
        </main>
      </div>
      <Toaster />
      <DialogHost />
    </div>
  );
}
