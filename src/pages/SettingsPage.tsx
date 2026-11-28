// Application settings: startup, tray, safety, help.
import { useEffect, useState, type ReactNode } from "react";
import { AppWindow, Power, ShieldCheck, type LucideIcon } from "lucide-react";
import { api, type AppConfig, type UiSettings } from "../lib/api";
import { run, toast } from "../components/feedback";
import { Kbd, PageHeader, Switch } from "../components/ui";

function SettingRow({ icon: Icon, title, children, control }: { icon: LucideIcon; title: string; children: ReactNode; control: ReactNode }) {
  return (
    <div className="flex items-start gap-4 px-6 py-4">
      <span className="grid size-10 shrink-0 place-items-center rounded-lg border border-line text-ink-muted">
        <Icon size={18} />
      </span>
      <div className="min-w-0 flex-1">
        <h3 className="text-sm font-semibold">{title}</h3>
        <p className="mt-1 max-w-[65ch] text-sm text-ink-muted">{children}</p>
      </div>
      {control}
    </div>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mb-8">
      <h2 className="mb-2 text-base font-semibold">{title}</h2>
      <div className="divide-y divide-line rounded-xl border border-line">{children}</div>
    </section>
  );
}

const SHORTCUTS: [ReactNode, string][] = [
  [
    <>
      <Kbd>Ctrl</Kbd> <Kbd>C</Kbd>
    </>,
    "Copy the selected control's binding",
  ],
  [
    <>
      <Kbd>Ctrl</Kbd> <Kbd>V</Kbd>
    </>,
    "Paste a binding, or a copied channel",
  ],
  [<Kbd>Del</Kbd>, "Clear the binding"],
  [<Kbd>Esc</Kbd>, "Deselect"],
  [
    <>
      <Kbd>Shift</Kbd> while dragging
    </>,
    "Fill all 8 channels of the row",
  ],
];

export function SettingsPage({ config }: { config: AppConfig }) {
  const settings: UiSettings = config.ui ?? { minimizeToTray: true, protectCritical: true };
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [version, setVersion] = useState<string | null>(null);

  useEffect(() => {
    api.getAutostart().then(setAutostart).catch(() => setAutostart(null));
    api.getVersion().then(setVersion).catch(() => setVersion(null));
  }, []);

  const toggleAutostart = async (enabled: boolean) => {
    const result = await run(api.setAutostart(enabled));
    if (result !== undefined) {
      setAutostart(result);
      toast(result ? "The app will start with Windows, straight into the tray" : "Autostart disabled", "info");
    }
  };

  const patch = (p: Partial<UiSettings>) => run(api.setUiSettings({ ...settings, ...p }));

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto max-w-3xl px-8 py-8">
        <PageHeader title="Settings" subtitle="Saved right away, like the rest of the configuration." />

        <Group title="Startup">
          <SettingRow
            icon={Power}
            title="Start with Windows"
            control={<Switch checked={!!autostart} disabled={autostart === null} onChange={toggleAutostart} label="Start with Windows" />}
          >
            The app starts when the Windows session opens, straight into the tray. Turn this on from the installed build.
          </SettingRow>
          <SettingRow
            icon={AppWindow}
            title="Closing minimizes to the tray"
            control={
              <Switch
                checked={settings.minimizeToTray}
                onChange={(minimizeToTray) => patch({ minimizeToTray })}
                label="Closing minimizes to the tray"
              />
            }
          >
            The close button hides the window and the surface stays driven. To quit, right-click the icon next to the clock,
            then pick Quit.
          </SettingRow>
        </Group>

        <Group title="Safety">
          <SettingRow
            icon={ShieldCheck}
            title="Protect critical actions"
            control={
              <Switch checked={settings.protectCritical} onChange={(protectCritical) => patch({ protectCritical })} label="Protect critical actions" />
            }
          >
            Starting or stopping the OBS stream or recording requires holding the button for 1 s. Its LED blinks while you
            wait and the main display reads HOLD.
          </SettingRow>
        </Group>

        <Group title="Surface gestures">
          <ul className="max-w-[65ch] space-y-2 px-6 py-4 text-sm text-ink-muted">
            <li>
              <b className="text-ink">Long press</b>: hold a button for 0.6 s (1 s for a critical action).
            </li>
            <li>
              <b className="text-ink">Double press</b>: two presses less than 0.3 s apart.
            </li>
            <li>
              Holding <b className="text-ink">SHIFT, OPTION, CONTROL or ALT</b> overlays that slot on the layer's bindings.
            </li>
            <li>
              A button that only has a single press always reacts <b className="text-ink">instantly</b>.
            </li>
          </ul>
        </Group>

        <Group title="Editor shortcuts">
          <ul className="px-6 py-2 text-sm">
            {SHORTCUTS.map(([keys, label], i) => (
              <li key={i} className="flex min-h-11 items-center justify-between gap-4">
                <span className="text-ink-muted">{label}</span>
                <span className="flex items-center gap-1 text-ink-muted">{keys}</span>
              </li>
            ))}
          </ul>
        </Group>

        <p className="text-sm text-ink-muted">
          X-Touch Control Center{version ? ` ${version}` : ""}. Configuration: %APPDATA%\com.xtouch-cc.desktop\config.json
        </p>
      </div>
    </div>
  );
}
