// Connections: X-Touch, Voicemeeter, OBS, Ableton Live, Windows audio. Status and settings.
import { useEffect, useState, type ReactNode } from "react";
import { AudioWaveform, Clapperboard, MonitorSpeaker, RefreshCw, SlidersVertical, TriangleAlert, Usb, type LucideIcon } from "lucide-react";
import {
  api,
  type AbletonSettings,
  type AbletonStatus,
  type AppConfig,
  type MidiPorts,
  type ObsSettings,
  type ObsStatus,
  type VmStatus,
  type WinAudioStatus,
  type XTouchStatus,
} from "../lib/api";
import { run, toast } from "../components/feedback";
import { Badge, Button, cx, Field, Note, PageHeader, Select, StatusDot, Switch, TextInput } from "../components/ui";
import { abletonSummary, obsSummary, vmSummary, winSummary, xtouchSummary, type StatusSummary } from "../shell/status";

function ConnectionCard({
  icon: Icon,
  title,
  status,
  children,
  className = "",
}: {
  icon: LucideIcon;
  title: string;
  status: StatusSummary;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cx("flex flex-col rounded-xl border border-line", className)}>
      <header className="flex items-center gap-3 border-b border-line px-6 py-4">
        <span className="grid size-10 shrink-0 place-items-center rounded-lg border border-line text-ink-muted">
          <Icon size={18} />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="text-base font-semibold">{title}</h2>
          <p className="flex items-center gap-2 truncate text-sm text-ink-muted">
            <StatusDot tone={status.tone} />
            {status.detail}
          </p>
        </div>
      </header>
      <div className="flex-1 space-y-4 px-6 py-4">{children}</div>
    </section>
  );
}

function Facts({ items }: { items: [string, ReactNode][] }) {
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-sm">
      {items.map(([k, v]) => (
        <div key={k} className="contents">
          <dt className="text-ink-muted">{k}</dt>
          <dd className="min-w-0 truncate select-text">{v}</dd>
        </div>
      ))}
    </dl>
  );
}

export function ConnectionsPage({
  config,
  xtouch,
  vm,
  obs,
  ableton,
  win,
}: {
  config: AppConfig;
  xtouch: XTouchStatus | null;
  vm: VmStatus | null;
  obs: ObsStatus | null;
  ableton: AbletonStatus | null;
  win: WinAudioStatus | null;
}) {
  const table = xtouchSummary(xtouch);
  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto max-w-6xl px-8 py-8">
        <PageHeader
          title="Connections"
          subtitle="Everything connects and reconnects on its own: the surface when you plug it in, Voicemeeter and OBS as soon as they run."
        />

        <section
          className={cx("mb-8 flex flex-wrap items-center gap-6 rounded-xl border p-6", xtouch?.connected ? "border-accent" : "border-line-strong")}
        >
          <span className={cx("grid size-12 shrink-0 place-items-center rounded-xl border", xtouch?.connected ? "border-accent text-accent" : "border-line text-ink-muted")}>
            <Usb size={24} />
          </span>
          <div className="min-w-0 flex-1">
            <h2 className="text-xl leading-8 font-semibold">{xtouch?.connected ? "X-Touch connected" : "X-Touch not connected"}</h2>
            <p className="max-w-[65ch] text-sm text-ink-muted">
              {xtouch?.connected
                ? `Input ${xtouch.inputPort ?? "?"}, output ${xtouch.outputPort ?? "?"}.`
                : table.detail}
            </p>
          </div>
          <Note className="basis-full">
            Required mode: <b>MC</b> (Mackie Control) over <b>USB</b>. To set it, power the surface on while holding the
            SELECT button of channel 1, pick MC, then confirm. Only this app should open the X-Touch.
          </Note>
        </section>

        <div className="grid gap-4 lg:grid-cols-2">
          <ConnectionCard icon={SlidersVertical} title="Voicemeeter" status={vmSummary(vm)}>
            <Facts
              items={[
                ["Edition", vm?.kind ? vm.kind[0].toUpperCase() + vm.kind.slice(1) : "None"],
                ["Version", vm?.version ?? "Unknown"],
                ["Strips and buses", vm?.connected ? `${vm.strips.length} and ${vm.buses.length}` : "None"],
                ["DLL", vm?.dllPath ?? "Not found"],
              ]}
            />
            {vm?.error && <Note tone="error">{vm.error}</Note>}
            <p className="max-w-[65ch] text-sm text-ink-muted">
              Nothing to set up: the app connects as soon as Voicemeeter (Standard, Banana or Potato) is running.
            </p>
          </ConnectionCard>

          <ObsCard settings={config.obs} status={obs} />
          <AbletonCard settings={config.ableton} status={ableton} />

          <ConnectionCard icon={MonitorSpeaker} title="Windows audio" status={winSummary(win)}>
            {win?.error && <Note tone="error">{win.error}</Note>}
            <p className="max-w-[65ch] text-sm text-ink-muted">
              Applications currently playing sound; they can be assigned from the editor's library.
            </p>
            <div className="flex flex-wrap gap-2">
              {(win?.apps ?? []).map((a) => (
                <Badge key={a.id}>
                  {a.name} <span className="font-normal">{a.id}.exe</span>
                </Badge>
              ))}
              {win?.apps.length === 0 && <span className="text-sm text-ink-muted">None right now.</span>}
            </div>
          </ConnectionCard>
        </div>
      </div>
    </div>
  );
}

function ObsCard({ settings, status }: { settings: ObsSettings; status: ObsStatus | null }) {
  const [draft, setDraft] = useState(settings);
  useEffect(() => setDraft(settings), [settings]);
  const patch = (p: Partial<ObsSettings>) => setDraft((d) => ({ ...d, ...p }));
  const dirty = JSON.stringify(draft) !== JSON.stringify(settings);

  const save = async (next = draft) => {
    if (await run(api.setObsSettings(next))) toast("OBS settings saved", "info");
  };

  return (
    <ConnectionCard icon={Clapperboard} title="OBS Studio" status={obsSummary(status)}>
      <div className="flex items-center justify-between gap-4">
        <span className="text-sm">Connect to OBS</span>
        <Switch
          checked={draft.enabled}
          label="Connect to OBS"
          onChange={(enabled) => {
            const next = { ...draft, enabled };
            setDraft(next);
            save(next);
          }}
        />
      </div>
      <div className="flex gap-2">
        <Field label="Host" className="flex-1">
          <TextInput value={draft.host} onChange={(e) => patch({ host: e.target.value })} disabled={!draft.enabled} />
        </Field>
        <Field label="Port" className="w-24">
          <TextInput
            value={String(draft.port)}
            inputMode="numeric"
            onChange={(e) => patch({ port: Number(e.target.value.replace(/\D/g, "")) || 0 })}
            disabled={!draft.enabled}
          />
        </Field>
      </div>
      <Field label="Password" hint="Leave empty when authentication is disabled in OBS.">
        <TextInput type="password" value={draft.password} onChange={(e) => patch({ password: e.target.value })} disabled={!draft.enabled} />
      </Field>
      {status?.connected && (
        <Facts
          items={[
            ["Version", status.version ?? "Unknown"],
            ["Scene", status.currentScene ?? "None"],
            ["Contents", `${status.scenes.length} scenes, ${status.inputs.length} audio sources`],
          ]}
        />
      )}
      <div className="flex items-center justify-between gap-4">
        <p className="text-xs text-ink-muted">In OBS: Tools, WebSocket Server Settings.</p>
        <Button variant="primary" disabled={!dirty} onClick={() => save()}>
          Save
        </Button>
      </div>
    </ConnectionCard>
  );
}

function AbletonCard({ settings, status }: { settings: AbletonSettings; status: AbletonStatus | null }) {
  const [draft, setDraft] = useState(settings);
  const [ports, setPorts] = useState<MidiPorts | null>(null);
  useEffect(() => setDraft(settings), [settings]);

  const refresh = () => api.listPorts().then(setPorts).catch((e) => toast(String(e)));
  useEffect(() => {
    refresh();
  }, []);

  const dirty = draft.toLive !== settings.toLive || draft.fromLive !== settings.fromLive;
  const save = async () => {
    if (await run(api.setAbletonSettings(draft))) toast("Ableton ports saved", "info");
  };

  // The X-Touch's own ports must not be offered: that would be a loop.
  const notXTouch = (name: string) => !/x-touch/i.test(name);
  const outputs = (ports?.outputs ?? []).filter(notXTouch);
  const inputs = (ports?.inputs ?? []).filter(notXTouch);

  return (
    <ConnectionCard icon={AudioWaveform} title="Ableton Live (relay)" status={abletonSummary(status)}>
      <div className="flex gap-2">
        <Field label="To Live (the app's output)" className="flex-1">
          <Select value={draft.toLive} onChange={(e) => setDraft((d) => ({ ...d, toLive: e.target.value }))} className="w-full">
            <option value="">Pick a port</option>
            {outputs.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
            {draft.toLive && !outputs.includes(draft.toLive) && <option value={draft.toLive}>{draft.toLive} (missing)</option>}
          </Select>
        </Field>
        <Field label="From Live (the app's input)" className="flex-1">
          <Select value={draft.fromLive} onChange={(e) => setDraft((d) => ({ ...d, fromLive: e.target.value }))} className="w-full">
            <option value="">Pick a port</option>
            {inputs.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
            {draft.fromLive && !inputs.includes(draft.fromLive) && <option value={draft.fromLive}>{draft.fromLive} (missing)</option>}
          </Select>
        </Field>
      </div>
      <div className="flex justify-end gap-2">
        <Button variant="quiet" icon={RefreshCw} onClick={refresh}>
          Re-read the ports
        </Button>
        <Button variant="primary" disabled={!dirty} onClick={save}>
          Save
        </Button>
      </div>
      <details className="rounded-lg border border-line text-sm text-ink-muted">
        <summary className="flex h-11 cursor-pointer items-center px-4 font-semibold text-ink select-none">Setup (loopMIDI and Live)</summary>
        <ol className="max-w-[65ch] list-decimal space-y-2 px-4 pb-4 pl-8">
          <li>In loopMIDI, create two ports, for example "XTCC to Live" and "Live to XTCC".</li>
          <li>Pick them here: "XTCC to Live" on the left, "Live to XTCC" on the right.</li>
          <li>
            In Live, Preferences, Link Tempo MIDI: control surface "MackieControl", input "XTCC to Live", output "Live to
            XTCC".
          </li>
          <li>
            Under MIDI Ports, turn off <b className="text-ink">Track, Sync and Remote</b> for both the input and the output of{" "}
            <b className="text-ink">X-Touch</b>, and <b className="text-ink">Track</b> for "XTCC to Live".
          </li>
        </ol>
      </details>
      <Note tone="warn" icon={TriangleAlert}>
        With the Windows 11 MIDI Service, several applications can open the X-Touch at once. If Live listens to it directly,
        your moves play notes in Live even while another profile is active.
      </Note>
    </ConnectionCard>
  );
}
