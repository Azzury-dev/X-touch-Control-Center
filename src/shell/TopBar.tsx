// Top bar: the active profile (one click switches it) and the connections' state.
import { AudioWaveform, Clapperboard, Layers, Settings2, SlidersVertical, type LucideIcon } from "lucide-react";
import { api, type AppConfig, type AppKind } from "../lib/api";
import { run } from "../components/feedback";
import { cx, IconButton, StatusDot } from "../components/ui";
import type { StatusSummary } from "./status";

/** Profile kind: its name and icon. */
export const APP_KIND: Record<AppKind, { label: string; icon: LucideIcon }> = {
  voicemeeter: { label: "Voicemeeter", icon: SlidersVertical },
  obs: { label: "OBS", icon: Clapperboard },
  ableton: { label: "Ableton Live", icon: AudioWaveform },
  generic: { label: "Custom", icon: Layers },
};

export function AppIcon({ app, active, size = "sm" }: { app: AppKind; active?: boolean; size?: "sm" | "lg" }) {
  const Icon = APP_KIND[app].icon;
  return (
    <span
      title={APP_KIND[app].label}
      className={cx(
        "grid shrink-0 place-items-center rounded-lg border",
        size === "sm" ? "size-8" : "size-12",
        active ? "border-accent/60 text-accent" : "border-line text-ink-muted",
      )}
    >
      <Icon size={size === "sm" ? 16 : 20} />
    </span>
  );
}

/** The F key (global shortcut) of each profile: `{ voicemeeter: 1 }`. */
export function fkeysByProfile(config: AppConfig): Record<string, number> {
  const map: Record<string, number> = {};
  for (const [control, action] of Object.entries(config.globalBindings)) {
    const match = /^fkey\.(\d)$/.exec(control);
    if (match && action.type === "switchProfile") map[action.profileId] ??= Number(match[1]);
  }
  return map;
}

export function TopBar({
  config,
  statuses,
  onManageProfiles,
  onConnections,
}: {
  config: AppConfig | null;
  statuses: StatusSummary[];
  onManageProfiles: () => void;
  onConnections: () => void;
}) {
  const fkeys = config ? fkeysByProfile(config) : {};
  return (
    <header className="flex h-16 shrink-0 items-center gap-2 border-b border-line px-4">
      <nav className="flex min-w-0 items-center gap-1 overflow-x-auto" aria-label="Profiles">
        {config?.profiles.map((p) => {
          const active = p.id === config.activeProfile;
          return (
            <button
              key={p.id}
              type="button"
              onClick={() => !active && run(api.setActiveProfile(p.id))}
              aria-current={active ? "true" : undefined}
              title={active ? "Active profile" : `Activate ${p.name}`}
              className={cx(
                "flex h-11 shrink-0 items-center gap-2 rounded-lg pr-3 pl-1 text-sm transition-colors",
                active ? "bg-white/8 font-semibold text-ink" : "text-ink-muted hover:bg-white/5 hover:text-ink active:bg-white/10",
              )}
            >
              <AppIcon app={p.app} active={active} />
              <span className="max-w-40 truncate">{p.name}</span>
              {fkeys[p.id] && <span className="text-xs text-ink-muted">F{fkeys[p.id]}</span>}
            </button>
          );
        })}
      </nav>
      <IconButton icon={Settings2} label="Manage profiles" onClick={onManageProfiles} />

      <button
        type="button"
        onClick={onConnections}
        title="Connections"
        className="ml-auto flex h-11 shrink-0 items-center gap-4 rounded-lg px-4 text-xs text-ink-muted transition-colors hover:bg-white/5 hover:text-ink active:bg-white/10"
      >
        {statuses.map((s) => (
          <span key={s.label} className="flex items-center gap-2" title={`${s.label}: ${s.detail}`}>
            <StatusDot tone={s.tone} />
            {s.label}
          </span>
        ))}
      </button>
    </header>
  );
}
