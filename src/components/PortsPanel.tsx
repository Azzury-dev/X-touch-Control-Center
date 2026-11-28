import { useCallback, useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { api, type MidiPorts } from "../lib/api";
import { Button, Card, cx } from "./ui";

const isXTouch = (name: string) => /x-touch/i.test(name) && !/ext/i.test(name);

/** Every MIDI port on the system (the X-Touch is highlighted). */
export function PortsPanel() {
  const [ports, setPorts] = useState<MidiPorts | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(() => {
    api
      .listPorts()
      .then((p) => {
        setPorts(p);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  }, []);

  useEffect(refresh, [refresh]);

  return (
    <Card
      title="System MIDI ports"
      hint="The X-Touch is detected on its own (any port whose name contains X-Touch), every 2 s."
      badge={
        <Button variant="quiet" icon={RefreshCw} onClick={refresh}>
          Refresh
        </Button>
      }
    >
      {error && <p className="text-sm text-danger">{error}</p>}
      {ports && (
        <div className="grid gap-4 sm:grid-cols-2">
          <PortList title="Inputs" names={ports.inputs} />
          <PortList title="Outputs" names={ports.outputs} />
        </div>
      )}
    </Card>
  );
}

function PortList({ title, names }: { title: string; names: string[] }) {
  return (
    <div>
      <h4 className="mb-2 text-sm font-semibold">{title}</h4>
      {names.length === 0 ? (
        <p className="text-sm text-ink-muted">No port</p>
      ) : (
        <ul className="space-y-1">
          {names.map((name, i) => (
            <li
              key={`${name}-${i}`}
              className={cx(
                "truncate rounded-lg border px-3 py-2 font-mono text-xs",
                isXTouch(name) ? "border-accent text-ink" : "border-line text-ink-muted",
              )}
            >
              {name}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
