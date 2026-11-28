// Action library: drag an action onto a control, or click it while a control is selected.
import { useMemo, useState } from "react";
import { useDraggable } from "@dnd-kit/core";
import { ChevronRight, Globe, Search, SlidersVertical, X } from "lucide-react";
import type { Action, AppKind, ObsRef, Profile } from "../lib/api";
import {
  accepts,
  actionKey,
  describeAction,
  isContinuous,
  MEDIA_KEYS,
  OBS_SLOTS,
  RECORDER_COMMANDS,
  stripName,
  VM_KIND_LABEL,
  type ActionCategory,
  type LabelCtx,
} from "../lib/actions";
import type { ControlDef } from "../xtouch/layout";
import { CATEGORY, iconOf } from "../components/actionStyle";
import { toast } from "../components/feedback";
import { Button, cx, Kbd, Segmented } from "../components/ui";

interface Item {
  action: Action;
  label: string;
}

interface Group {
  title: string;
  subtitle?: string;
  items: Item[];
}

type ObsTargeting = "slot" | "name";

const SECTION_OF_APP: Record<AppKind, ActionCategory> = { voicemeeter: "vm", obs: "obs", ableton: "nav", generic: "win" };

function voicemeeterGroups(labels: LabelCtx): Group[] {
  const info = labels.vm;
  const strips: Group[] = info.strips.map((_, strip) => ({
    title: stripName(info, strip),
    subtitle: `Strip ${strip + 1}`,
    items: [
      { action: { type: "vmStripGain", strip }, label: "Gain" },
      { action: { type: "vmStripPan", strip }, label: "Pan" },
      { action: { type: "vmStripMute", strip }, label: "Mute" },
      { action: { type: "vmStripSolo", strip }, label: "Solo" },
      { action: { type: "vmStripGainReset", strip }, label: "0 dB" },
      ...info.buses.map(({ bus }) => ({ action: { type: "vmStripBus", strip, bus } as Action, label: `to ${bus}` })),
    ],
  }));
  const buses: Group = {
    title: "Output buses",
    items: info.buses.flatMap(({ bus }) => [
      { action: { type: "vmBusGain", bus } as Action, label: `Gain ${bus}` },
      { action: { type: "vmBusMute", bus } as Action, label: `Mute ${bus}` },
      { action: { type: "vmBusGainReset", bus } as Action, label: `0 dB ${bus}` },
    ]),
  };
  const recorder: Group = {
    title: "Player / recorder",
    subtitle: "Banana, Potato",
    items: RECORDER_COMMANDS.map((c) => ({ action: { type: "vmRecorder", command: c.id } as Action, label: c.short })),
  };
  return [...strips, buses, recorder];
}

function obsGroups(labels: LabelCtx, targeting: ObsTargeting): Group[] {
  const { scenes, inputs } = labels.obs;
  // By position: 8 slots (more when OBS has more); by name: the ones OBS reports.
  const refs = (names: string[]): { ref: ObsRef; title: string; subtitle?: string }[] =>
    targeting === "slot"
      ? Array.from({ length: Math.max(OBS_SLOTS, names.length) }, (_, i) => ({
          ref: i + 1,
          title: names[i] ?? `#${i + 1}`,
          subtitle: names[i] ? `#${i + 1}` : undefined,
        }))
      : names.map((name) => ({ ref: name, title: name }));

  const scenesGroup: Group = {
    title: "Scenes",
    items: refs(scenes).map(({ ref, title }) => ({
      action: { type: "obsSwitchScene", scene: ref } as Action,
      label: typeof ref === "number" && title.startsWith("#") ? `Scene ${ref}` : title,
    })),
  };
  const sources: Group[] = refs(inputs).map(({ ref, title, subtitle }) => ({
    title: `Source ${title}`,
    subtitle,
    items: [
      { action: { type: "obsSourceVolume", source: ref }, label: "Volume" },
      { action: { type: "obsToggleSourceMute", source: ref }, label: "Mute" },
    ],
  }));
  const output: Group = {
    title: "Output",
    items: [
      { action: { type: "obsToggleStream" }, label: "Stream" },
      { action: { type: "obsToggleRecord" }, label: "Recording" },
    ],
  };
  return [scenesGroup, ...sources, output];
}

function windowsGroups(labels: LabelCtx): Group[] {
  return [
    {
      title: "Default output",
      items: [
        { action: { type: "winMasterVolume" }, label: "Volume" },
        { action: { type: "winMasterMute" }, label: "Mute" },
      ],
    },
    ...labels.win.apps.map((app) => ({
      title: app.name,
      subtitle: `${app.id}.exe`,
      items: [
        { action: { type: "winAppVolume", app: app.id } as Action, label: "Volume" },
        { action: { type: "winAppMute", app: app.id } as Action, label: "Mute" },
      ],
    })),
  ];
}

function systemGroups(): Group[] {
  return [
    {
      title: "Macro",
      subtitle: "several actions from one press",
      items: [{ action: { type: "macro", name: "", steps: [] }, label: "New macro" }],
    },
    {
      title: "Applications",
      items: [{ action: { type: "launchApp", target: "", args: "" }, label: "Open an application..." }],
    },
    {
      title: "Keyboard",
      subtitle: "sent to Windows",
      items: [
        { action: { type: "keyPress", keys: "" }, label: "Shortcut..." },
        ...MEDIA_KEYS.map((k) => ({ action: { type: "keyPress", keys: k.keys } as Action, label: k.label })),
      ],
    },
  ];
}

function navGroups(profiles: Profile[]): Group[] {
  return [
    {
      title: "Activate a profile",
      items: profiles.map((p) => ({ action: { type: "switchProfile", profileId: p.id } as Action, label: p.name })),
    },
    {
      title: "Layers of the profile",
      items: [
        { action: { type: "layerPrev" }, label: "Previous layer" },
        { action: { type: "layerNext" }, label: "Next layer" },
      ],
    },
  ];
}

/** The chip shown while dragging (it follows the pointer). */
export function DragChip({ action, labels, fillRow }: { action: Action; labels: LabelCtx; fillRow: boolean }) {
  const Icon = iconOf(action);
  return (
    <div className="flex w-max max-w-80 flex-col gap-2">
      <div className="flex items-center gap-2 rounded-lg border border-accent bg-bg px-4 py-3 text-sm font-semibold shadow-2xl shadow-black">
        <Icon size={16} className="shrink-0 text-accent" />
        {describeAction(action, labels).long}
      </div>
      <div className="flex w-max items-center gap-2 rounded-lg border border-line bg-bg px-3 py-2 text-xs text-ink-muted">
        {fillRow ? (
          <b className="text-accent">Fill all 8 channels of the row</b>
        ) : (
          <>
            <Kbd>Shift</Kbd> to fill all 8 channels
          </>
        )}
      </div>
    </div>
  );
}

function Tile({ item, labels, dimmed, onClick }: { item: Item; labels: LabelCtx; dimmed: boolean; onClick: () => void }) {
  const { attributes, listeners, setNodeRef, isDragging } = useDraggable({
    id: actionKey(item.action),
    data: { action: item.action },
  });
  const Icon = isContinuous(item.action) ? SlidersVertical : null;
  return (
    <button
      ref={setNodeRef}
      type="button"
      {...listeners}
      {...attributes}
      onClick={onClick}
      title={describeAction(item.action, labels).long}
      className={cx(
        "flex h-11 min-w-0 cursor-grab items-center gap-2 rounded-lg border border-line px-3 text-left text-sm text-ink transition-colors hover:border-line-strong hover:bg-white/5 active:cursor-grabbing active:bg-white/10",
        (isDragging || dimmed) && "opacity-40",
      )}
    >
      {Icon && <Icon size={16} className="shrink-0 text-ink-muted" />}
      <span className="truncate">{item.label}</span>
    </button>
  );
}

export function Library({
  labels,
  profiles,
  app,
  relayed,
  selected,
  onAssign,
  onShowGlobal,
}: {
  labels: LabelCtx;
  profiles: Profile[];
  /** Kind of the active profile: which section opens by default. */
  app: AppKind;
  /** An Ableton profile outside the global shortcuts: nothing to bind. */
  relayed: boolean;
  selected: ControlDef | null;
  onAssign: (control: string, action: Action) => void;
  onShowGlobal: () => void;
}) {
  const [query, setQuery] = useState("");
  const [targeting, setTargeting] = useState<ObsTargeting>("slot");
  const [open, setOpen] = useState<Set<ActionCategory>>(() => new Set([SECTION_OF_APP[app]]));

  const sections = useMemo(
    () =>
      [
        {
          id: "vm" as const,
          subtitle: labels.vm.connected && labels.vm.kind ? VM_KIND_LABEL[labels.vm.kind] : "Closed, showing the full list",
          groups: voicemeeterGroups(labels),
        },
        {
          id: "obs" as const,
          subtitle: labels.obs.connected ? `${labels.obs.scenes.length} scenes, ${labels.obs.inputs.length} sources` : "Not connected",
          groups: obsGroups(labels, targeting),
        },
        {
          id: "win" as const,
          subtitle: labels.win.available ? "Volume mixer" : "Unavailable",
          groups: windowsGroups(labels),
        },
        { id: "sys" as const, subtitle: "Macros, applications, keyboard", groups: systemGroups() },
        { id: "nav" as const, subtitle: "Switch profile or layer", groups: navGroups(profiles) },
      ] satisfies { id: ActionCategory; subtitle: string; groups: Group[] }[],
    [labels, targeting, profiles],
  );

  const needle = query.trim().toLowerCase();
  const filtered = sections
    .map((s) => ({
      ...s,
      groups: s.groups
        .map((g) =>
          !needle || `${CATEGORY[s.id].label} ${g.title} ${g.subtitle ?? ""}`.toLowerCase().includes(needle)
            ? g
            : { ...g, items: g.items.filter((i) => i.label.toLowerCase().includes(needle)) },
        )
        .filter((g) => g.items.length > 0),
    }))
    .filter((s) => !needle || s.groups.length > 0);

  const click = (action: Action) => {
    if (!selected) {
      toast("Select a control on the surface first, or drag the action onto it.", "info");
    } else if (!accepts(selected.kind, action)) {
      toast(
        isContinuous(action)
          ? "A continuous action goes on a fader, a V-Pot or the jog wheel."
          : "A toggle action goes on a button or a V-Pot push.",
        "info",
      );
    } else {
      onAssign(selected.id, action);
    }
  };

  const toggle = (id: ActionCategory) =>
    setOpen((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  return (
    <aside className="flex min-h-0 flex-col border-r border-line" aria-label="Action library">
      <div className="space-y-2 border-b border-line p-4">
        <h2 className="text-base font-semibold">Library</h2>
        <label className="flex h-11 items-center gap-2 rounded-lg border border-line-strong px-3 text-ink-muted transition-colors focus-within:border-accent hover:border-ink-muted">
          <Search size={16} className="shrink-0" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search for an action"
            aria-label="Search for an action"
            spellCheck={false}
            className="min-w-0 flex-1 bg-transparent text-sm text-ink outline-none placeholder:text-ink-muted"
          />
          {query && (
            <button type="button" aria-label="Clear" onClick={() => setQuery("")} className="-mr-3 grid size-11 place-items-center hover:text-ink">
              <X size={16} />
            </button>
          )}
        </label>
      </div>

      {relayed ? (
        <div className="flex-1 space-y-4 p-4 text-sm text-ink-muted">
          <p>
            <b className="text-ink">Ableton Live</b> profile: the whole surface is relayed to Live. There is nothing to bind
            here, except the global shortcuts (the F keys that switch profiles).
          </p>
          <Button icon={Globe} onClick={onShowGlobal} className="w-full">
            Global shortcuts
          </Button>
        </div>
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto p-2">
          {filtered.map((section) => {
            const cat = CATEGORY[section.id];
            const expanded = !!needle || open.has(section.id);
            return (
              <section key={section.id} className="mb-1">
                <button
                  type="button"
                  aria-expanded={expanded}
                  onClick={() => toggle(section.id)}
                  className="flex h-14 w-full items-center gap-3 rounded-lg px-2 text-left transition-colors hover:bg-white/5 active:bg-white/10"
                >
                  <span className="grid size-10 shrink-0 place-items-center rounded-lg border border-line text-ink-muted">
                    <cat.icon size={18} />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm font-semibold text-ink">{cat.label}</span>
                    <span className="block truncate text-xs text-ink-muted">{section.subtitle}</span>
                  </span>
                  <ChevronRight size={16} className={cx("shrink-0 text-ink-muted transition-transform", expanded && "rotate-90")} />
                </button>
                {expanded && (
                  <div className="space-y-4 px-2 pt-2 pb-4">
                    {section.id === "obs" && (
                      <Segmented
                        value={targeting}
                        onChange={setTargeting}
                        className="w-full"
                        options={[
                          { id: "slot", label: "By position", title: "Follows the order of scenes and sources in OBS" },
                          { id: "name", label: "By name", title: "Always the same scene or source, even when it moves" },
                        ]}
                      />
                    )}
                    {section.groups.map((g) => (
                      <div key={g.title + (g.subtitle ?? "")}>
                        <h3 className="mb-2 flex items-baseline gap-2 text-xs">
                          <span className="truncate font-semibold text-ink">{g.title}</span>
                          {g.subtitle && <span className="shrink-0 text-ink-muted">{g.subtitle}</span>}
                        </h3>
                        <div className="grid grid-cols-2 gap-2">
                          {g.items.map((item) => (
                            <Tile
                              key={actionKey(item.action)}
                              item={item}
                              labels={labels}
                              dimmed={!!selected && !accepts(selected.kind, item.action)}
                              onClick={() => click(item.action)}
                            />
                          ))}
                        </div>
                      </div>
                    ))}
                    {section.groups.length === 0 && (
                      <p className="text-sm text-ink-muted">
                        {section.id === "obs" ? "Connect OBS to target its scenes and sources by name." : "Nothing here right now."}
                      </p>
                    )}
                    {section.id === "win" && !needle && (
                      <p className="text-xs text-ink-muted">
                        Only applications currently playing sound show up. For any other one, drop the Volume of whichever is
                        listed, then change the executable in the inspector.
                      </p>
                    )}
                  </div>
                )}
              </section>
            );
          })}
          {filtered.length === 0 && <p className="py-12 text-center text-sm text-ink-muted">No action matches.</p>}
        </div>
      )}

      {!relayed && (
        <p className="flex items-center gap-2 border-t border-line px-4 py-3 text-xs text-ink-muted">
          <Kbd>Shift</Kbd> while dropping fills all 8 channels
        </p>
      )}
    </aside>
  );
}
