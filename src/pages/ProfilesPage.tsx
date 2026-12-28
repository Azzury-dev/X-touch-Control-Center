// Profiles: one per driven application (or per use case), each with its layers and F key.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Check, Copy, Download, Ellipsis, FilePlus2, Pencil, Plus, Trash, Upload } from "lucide-react";
import { api, type AppConfig, type AppKind, type Preset, type Profile } from "../lib/api";
import { countBindings } from "../lib/actions";
import { confirmDialog, run, toast } from "../components/feedback";
import { Badge, Button, cx, IconButton, PageHeader, Select } from "../components/ui";
import { APP_KIND, AppIcon, fkeysByProfile } from "../shell/TopBar";

const PROFILE_FILTERS = [{ name: "X-Touch Control Center profile", extensions: ["json"] }];

export const PRESETS: { id: Preset; label: string; name: string; hint: string; app: AppKind }[] = [
  { id: "vmBanana", label: "Voicemeeter Banana", name: "Voicemeeter", hint: "5 strips, buses A1 to B2, player on the transport", app: "voicemeeter" },
  { id: "vmPotato", label: "Voicemeeter Potato", name: "Voicemeeter Potato", hint: "8 strips, plus a layer for the 8 buses", app: "voicemeeter" },
  { id: "obs", label: "OBS", name: "OBS", hint: "8 audio sources, scenes on SELECT, REC and PLAY", app: "obs" },
  { id: "ableton", label: "Ableton Live", name: "Ableton", hint: "Full Mackie relay to Live", app: "ableton" },
];

async function importProfile() {
  const path = await open({ multiple: false, directory: false, filters: PROFILE_FILTERS });
  if (typeof path === "string" && (await run(api.importProfile(path)))) toast("Profile imported and activated", "info");
}

/** Profile name turned into a valid Windows file name. */
function exportFileName(name: string) {
  const safe = name.replace(/[\\/:*?"<>|\p{Cc}]/gu, "-").replace(/[. ]+$/, "") || "profile";
  // Reserved device names stay reserved when an extension follows.
  const reserved = /^(con|prn|aux|nul|com[1-9]|lpt[1-9]) *(\.|$)/i.test(safe);
  return `${reserved ? "_" : ""}${safe}.xtouch.json`;
}

async function exportProfile(profile: Profile) {
  const path = await save({ defaultPath: exportFileName(profile.name), filters: PROFILE_FILTERS });
  if (!path) return;
  try {
    await api.exportProfile(profile.id, path);
    toast(`${profile.name} exported`, "info");
  } catch (e) {
    toast(String(e));
  }
}

/** Dropdown menu (closes on an outside click or with Escape). */
function Menu({ trigger, children }: { trigger: (toggle: () => void) => ReactNode; children: (close: () => void) => ReactNode }) {
  const [opened, setOpened] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!opened) return;
    const onDown = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpened(false);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setOpened(false);
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [opened]);
  return (
    <div ref={ref} className="relative">
      {trigger(() => setOpened((o) => !o))}
      {opened && (
        <div
          role="menu"
          className="animate-fade-in absolute top-full right-0 z-30 mt-2 w-72 rounded-xl border border-line-strong bg-bg p-1 shadow-2xl shadow-black"
        >
          {children(() => setOpened(false))}
        </div>
      )}
    </div>
  );
}

function MenuItem({ label, hint, icon, danger, onClick }: { label: string; hint?: string; icon?: ReactNode; danger?: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      role="menuitem"
      onClick={onClick}
      className={cx(
        "flex min-h-11 w-full items-center gap-3 rounded-lg px-3 py-2 text-left transition-colors active:bg-white/10",
        danger ? "text-danger hover:bg-danger/10" : "text-ink hover:bg-white/6",
      )}
    >
      {icon && <span className="shrink-0 text-ink-muted">{icon}</span>}
      <span className="min-w-0">
        <span className="block text-sm">{label}</span>
        {hint && <span className="block text-xs text-ink-muted">{hint}</span>}
      </span>
    </button>
  );
}

const MenuSeparator = () => <div className="my-1 h-px bg-line" />;

export function ProfilesPage({ config, onEdit }: { config: AppConfig; onEdit: () => void }) {
  const fkeys = fkeysByProfile(config);

  const create = (preset: Preset | null) =>
    run(api.createProfile(PRESETS.find((p) => p.id === preset)?.name ?? "New profile", preset));

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto max-w-6xl px-8 py-8">
        <PageHeader
          title="Profiles"
          subtitle="A profile is a complete configuration of the surface, with its layers and slots. An F key activates it from the X-Touch."
          actions={
            <>
              <Button variant="quiet" icon={Upload} onClick={importProfile}>
                Import
              </Button>
              <Menu
                trigger={(toggle) => (
                  <Button icon={Plus} onClick={toggle}>
                    New profile
                  </Button>
                )}
              >
                {(close) => (
                  <>
                    <MenuItem icon={<FilePlus2 size={16} />} label="Empty profile" hint="No bindings at all" onClick={() => (close(), create(null))} />
                    <MenuSeparator />
                    {PRESETS.map((p) => (
                      <MenuItem
                        key={p.id}
                        icon={<AppIcon app={p.app} />}
                        label={`From ${p.label}`}
                        hint={p.hint}
                        onClick={() => (close(), create(p.id))}
                      />
                    ))}
                  </>
                )}
              </Menu>
            </>
          }
        />

        <div className="grid grid-cols-[repeat(auto-fill,minmax(320px,1fr))] gap-4">
          {config.profiles.map((p) => (
            <ProfileCard
              key={p.id}
              profile={p}
              config={config}
              active={p.id === config.activeProfile}
              fkey={fkeys[p.id] ?? null}
              canDelete={config.profiles.length > 1}
              onEdit={onEdit}
            />
          ))}
        </div>
      </div>
    </div>
  );
}

function ProfileCard({
  profile,
  config,
  active,
  fkey,
  canDelete,
  onEdit,
}: {
  profile: Profile;
  config: AppConfig;
  active: boolean;
  fkey: number | null;
  canDelete: boolean;
  onEdit: () => void;
}) {
  const [renaming, setRenaming] = useState(false);
  const bindings = profile.layers.reduce((n, l) => n + countBindings(l), 0);

  const rename = (name: string) => {
    setRenaming(false);
    if (name.trim() && name !== profile.name) run(api.renameProfile(profile.id, name));
  };

  const remove = async () => {
    const ok = await confirmDialog({
      title: `Delete ${profile.name}?`,
      message: "Its layers and bindings will be lost. Export it first if you want to keep it.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (ok) run(api.deleteProfile(profile.id));
  };

  const loadPreset = async (preset: (typeof PRESETS)[number]) => {
    const ok = await confirmDialog({
      title: `Load the ${preset.label} preset?`,
      message: `The layers of the ${profile.name} profile will be replaced with the preset's.`,
      confirmLabel: "Load",
    });
    if (ok) run(api.loadPreset(profile.id, preset.id));
  };

  /** The F key that activates this profile: the old one is freed, the new one replaced. */
  const setFkey = (key: number | null) => {
    const edits = [];
    if (fkey !== null) edits.push({ control: `fkey.${fkey}`, slot: "", action: null });
    if (key !== null) edits.push({ control: `fkey.${key}`, slot: "", action: { type: "switchProfile" as const, profileId: profile.id } });
    run(api.setBindings(null, 0, edits));
  };

  const occupant = (key: number) => {
    const action = config.globalBindings[`fkey.${key}`];
    if (!action) return null;
    if (action.type === "switchProfile") return config.profiles.find((p) => p.id === action.profileId)?.name ?? "?";
    return "another shortcut";
  };

  return (
    <article className={cx("flex flex-col rounded-xl border p-6", active ? "border-accent" : "border-line")}>
      <div className="flex items-start gap-4">
        <AppIcon app={profile.app} active={active} size="lg" />
        <div className="min-w-0 flex-1">
          {renaming ? (
            <input
              autoFocus
              defaultValue={profile.name}
              aria-label="Profile name"
              onBlur={(e) => rename(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                if (e.key === "Escape") setRenaming(false);
              }}
              className="h-11 w-full rounded-lg border border-accent bg-bg px-3 text-base font-semibold outline-none"
            />
          ) : (
            <h2 className="truncate pt-1 text-base font-semibold">{profile.name}</h2>
          )}
          <p className="text-sm text-ink-muted">
            {APP_KIND[profile.app].label}
            {profile.app !== "ableton" &&
              `, ${profile.layers.length} layer${profile.layers.length > 1 ? "s" : ""}, ${bindings} binding${bindings > 1 ? "s" : ""}`}
          </p>
        </div>
        {active && (
          <Badge tone="accent">
            <Check size={12} /> Active
          </Badge>
        )}
      </div>

      {profile.app !== "ableton" && profile.layers.length > 1 && (
        <div className="mt-4 flex flex-wrap gap-2">
          {profile.layers.map((l, i) => (
            <Badge key={i}>{l.name || `Layer ${i + 1}`}</Badge>
          ))}
        </div>
      )}

      <label className="mt-6 flex items-center justify-between gap-4">
        <span className="shrink-0 text-sm text-ink-muted">F key</span>
        <Select
          value={fkey ?? ""}
          onChange={(e) => setFkey(e.target.value === "" ? null : Number(e.target.value))}
          className="min-w-0 flex-1"
          title="The X-Touch key that activates this profile"
        >
          <option value="">None</option>
          {[1, 2, 3, 4, 5, 6, 7, 8].map((k) => {
            const who = occupant(k);
            return (
              <option key={k} value={k}>
                F{k}
                {who && k !== fkey ? ` (replaces ${who})` : ""}
              </option>
            );
          })}
        </Select>
      </label>

      <div className="mt-6 flex items-center gap-2">
        {active ? (
          <Button variant="primary" className="flex-1" onClick={onEdit}>
            Edit
          </Button>
        ) : (
          <>
            <Button className="flex-1" onClick={() => run(api.setActiveProfile(profile.id))}>
              Activate
            </Button>
            <Button
              variant="quiet"
              className="flex-1"
              onClick={async () => {
                if (await run(api.setActiveProfile(profile.id))) onEdit();
              }}
            >
              Edit
            </Button>
          </>
        )}
        <Menu trigger={(toggle) => <IconButton icon={Ellipsis} label="More actions" onClick={toggle} />}>
          {(close) => (
            <>
              <MenuItem icon={<Pencil size={16} />} label="Rename" onClick={() => (close(), setRenaming(true))} />
              <MenuItem icon={<Copy size={16} />} label="Duplicate" onClick={() => (close(), run(api.duplicateProfile(profile.id)))} />
              <MenuItem icon={<Download size={16} />} label="Export as JSON" onClick={() => (close(), exportProfile(profile))} />
              <MenuSeparator />
              <p className="px-3 pt-2 pb-1 text-xs font-semibold text-ink-muted">Replace with a preset</p>
              {PRESETS.map((p) => (
                <MenuItem key={p.id} label={p.label} hint={p.hint} onClick={() => (close(), loadPreset(p))} />
              ))}
              {canDelete && (
                <>
                  <MenuSeparator />
                  <MenuItem icon={<Trash size={16} />} label="Delete" danger onClick={() => (close(), remove())} />
                </>
              )}
            </>
          )}
        </Menu>
      </div>
    </article>
  );
}
