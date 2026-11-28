// Diagnostics: hardware tests, MIDI log, system ports.
import { useState } from "react";
import { RotateCcw, Sparkles, TriangleAlert } from "lucide-react";
import { api } from "../lib/api";
import { MidiLog } from "../components/MidiLog";
import { PortsPanel } from "../components/PortsPanel";
import { TestPanel } from "../components/TestPanel";
import { Button, Note, PageHeader } from "../components/ui";

export function DiagnosticPage({ connected }: { connected: boolean }) {
  const [actionError, setActionError] = useState<string | null>(null);

  const run = (action: () => Promise<void>) => {
    setActionError(null);
    action().catch((e) => setActionError(String(e)));
  };

  return (
    <div className="grid h-full grid-cols-[minmax(0,1fr)_416px]">
      <section className="min-h-0 overflow-y-auto px-8 py-8">
        <PageHeader
          title="Diagnostics"
          subtitle="Messages sent straight to the surface, visible in the log. The active profile takes over again on its next refresh."
          actions={
            <>
              <Button icon={RotateCcw} variant="quiet" disabled={!connected} onClick={() => run(api.resetSurface)}>
                Reset and resync
              </Button>
              <Button icon={Sparkles} variant="primary" disabled={!connected} onClick={() => run(api.runDemo)}>
                Run the demo
              </Button>
            </>
          }
        />
        {!connected && (
          <Note tone="warn" icon={TriangleAlert} className="mb-4">
            X-Touch not connected: the tests are disabled.
          </Note>
        )}
        {actionError && (
          <Note tone="error" className="mb-4">
            {actionError}
          </Note>
        )}
        <TestPanel connected={connected} />
        <div className="mt-4">
          <PortsPanel />
        </div>
      </section>
      <aside className="min-h-0 border-l border-line">
        <MidiLog />
      </aside>
    </div>
  );
}
