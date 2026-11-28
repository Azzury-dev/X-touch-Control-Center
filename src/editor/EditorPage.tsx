// Editor: action library, the live X-Touch, and the inspector, with drag and drop.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  DndContext,
  DragOverlay,
  PointerSensor,
  pointerWithin,
  useSensor,
  useSensors,
  type CollisionDetection,
  type DragEndEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import { Box, Crosshair, Globe, PanelLeftClose, PanelLeftOpen, Plus, X } from "lucide-react";
import {
  api,
  slotKey,
  type Action,
  type AppConfig,
  type Gesture,
  type Layer,
  type Modifier,
  type ObsStatus,
  type Profile,
  type SurfaceSnapshot,
  type VmStatus,
  type WinAudioStatus,
} from "../lib/api";
import { accepts, describeAction, isContinuous, obsInfo, shiftAction, vmInfo, winInfo, type LabelCtx } from "../lib/actions";
import { useControlActivity } from "../hooks/useBackend";
import { CONTROL_BY_ID, type ControlDef } from "../xtouch/layout";
import { XTouchView } from "../xtouch/XTouchView";
import { iconOf } from "../components/actionStyle";
import { confirmDialog, run, toast } from "../components/feedback";
import { Button, cx, IconButton, Kbd, Segmented } from "../components/ui";
import type { Page } from "../shell/NavRail";
import { Inspector, type InspectorTools, type SlotUse } from "./Inspector";
import { DragChip, Library } from "./Library";
import {
  ALL_SLOTS,
  GESTURES,
  MODIFIER_IDS,
  MODIFIERS,
  slotOf,
  slotTitle,
  STRIP_PREFIXES,
  type Clipboard,
  type Scope,
} from "./model";

interface BindingEditReq {
  control: string;
  action: Action | null;
}

/** Of the targets under the pointer, the smallest one (a V-Pot's push sits inside its ring). */
const smallestUnderPointer: CollisionDetection = (args) => {
  const area = (id: string | number) => {
    const r = args.droppableRects.get(id);
    return r ? r.width * r.height : Infinity;
  };
  return pointerWithin(args).sort((a, b) => area(a.id) - area(b.id));
};

function useStoredFlag(key: string, initial: boolean) {
  const [value, setValue] = useState(() => {
    try {
      const stored = localStorage.getItem(key);
      return stored === null ? initial : stored === "1";
    } catch {
      return initial;
    }
  });
  const update = (next: boolean) => {
    setValue(next);
    try {
      localStorage.setItem(key, next ? "1" : "0");
    } catch {
      /* storage unavailable: the preference is simply not remembered */
    }
  };
  return [value, update] as const;
}

/** Whether Shift is held (during a drag it means fill the row). */
function useShiftKey() {
  const ref = useRef(false);
  const [held, setHeld] = useState(false);
  useEffect(() => {
    const update = (e: KeyboardEvent | PointerEvent) => {
      if (ref.current !== e.shiftKey) {
        ref.current = e.shiftKey;
        setHeld(e.shiftKey);
      }
    };
    window.addEventListener("keydown", update);
    window.addEventListener("keyup", update);
    window.addEventListener("pointermove", update);
    return () => {
      window.removeEventListener("keydown", update);
      window.removeEventListener("keyup", update);
      window.removeEventListener("pointermove", update);
    };
  }, []);
  return [held, ref] as const;
}

export function EditorPage({
  config,
  surface,
  vm,
  obs,
  win,
  onPage,
}: {
  config: AppConfig;
  surface: SurfaceSnapshot | null;
  vm: VmStatus | null;
  obs: ObsStatus | null;
  win: WinAudioStatus | null;
  onPage: (page: Page) => void;
}) {
  const profile = config.profiles.find((p) => p.id === config.activeProfile) ?? config.profiles[0];
  const layerIndex = surface?.profileId === profile.id ? Math.min(surface.layer, profile.layers.length - 1) : 0;
  const layer = profile.layers[layerIndex];
  const labels: LabelCtx = useMemo(
    () => ({
      vm: vmInfo(vm),
      obs: obsInfo(obs),
      win: winInfo(win),
      profileNames: Object.fromEntries(config.profiles.map((p) => [p.id, p.name])),
    }),
    [vm, obs, win, config.profiles],
  );

  const [selected, setSelected] = useState<string | null>(null);
  const [hovered, setHovered] = useState<string | null>(null);
  const [scope, setScope] = useState<Scope>("layer");
  const [modifier, setModifier] = useState<Modifier | null>(null);
  const [gesture, setGesture] = useState<Gesture>("press");
  const [learn, setLearn] = useState(false);
  const [tilt, setTilt] = useStoredFlag("xtcc.tilt", true);
  const [libraryOpen, setLibraryOpen] = useStoredFlag("xtcc.library", true);
  const [flashing, setFlashing] = useState<Set<string>>(() => new Set());
  const [dragAction, setDragAction] = useState<Action | null>(null);
  const [clipboard, setClipboard] = useState<Clipboard | null>(null);
  const [shiftHeld, shiftRef] = useShiftKey();
  const learnRef = useRef(learn);
  learnRef.current = learn;

  // Ableton profile: the surface is relayed to Live, so only global shortcuts matter.
  const relayed = profile.app === "ableton" && scope === "layer";
  const layered = scope === "layer" && !relayed;
  const mod = layered ? modifier : null;
  const ges = layered ? gesture : "press";
  const currentSlot = slotKey(mod, ges);
  const slotLabel = slotTitle(mod, ges);

  const globals = config.globalBindings;
  const globalIds = useMemo(() => new Set(Object.keys(globals)), [globals]);

  // What each control does in the slot being edited, in the engine's own order: the
  // modifier's slot, then the global shortcuts (single press), then the base slot.
  const view = useMemo(() => {
    const none = new Set<string>();
    if (scope === "global") return { map: globals, own: globals, inherited: none, locked: none };
    if (relayed) return { map: globals, own: {}, inherited: none, locked: globalIds };
    const own = slotOf(layer, currentSlot);
    if (!mod && ges === "press") return { map: { ...own, ...globals }, own, inherited: none, locked: globalIds };
    const fallback: Record<string, Action> = mod ? { ...slotOf(layer, slotKey(null, ges)), ...(ges === "press" ? globals : {}) } : {};
    const inherited = new Set(Object.keys(fallback).filter((id) => !(id in own)));
    return { map: { ...fallback, ...own }, own, inherited, locked: none };
  }, [scope, relayed, globals, globalIds, layer, currentSlot, mod, ges]);

  /** Whether a control can be bound in the slot being edited. */
  const canAssign = useCallback(
    (def: ControlDef) => !MODIFIER_IDS.has(def.id) && (ges === "press" || def.kind === "button" || def.kind === "vpotPush"),
    [ges],
  );

  const selectedDef: ControlDef | null = (selected && CONTROL_BY_ID.get(selected)) || null;
  const selectedAction = selected ? (view.map[selected] ?? null) : null;
  const selectedLocked = !!selected && view.locked.has(selected);

  const assign = useCallback(
    (control: string, action: Action | null) => {
      const def = CONTROL_BY_ID.get(control);
      const name = def?.name ?? control;
      if (MODIFIER_IDS.has(control)) {
        toast(`${name} is a modifier key: click it to edit its slot.`, "info");
        return Promise.resolve(undefined);
      }
      if (scope === "global") return run(api.setGlobalBinding(control, action));
      if (view.locked.has(control)) {
        toast(`${name} is a global shortcut: change it under Globals, or in a SHIFT / OPTION slot.`, "info");
        return Promise.resolve(undefined);
      }
      if (relayed) {
        toast("Ableton profile: the surface is relayed to Live, so there is nothing to bind here.", "info");
        return Promise.resolve(undefined);
      }
      if (def && !canAssign(def)) {
        toast("Long press and double press only work on a button or a V-Pot push.", "info");
        return Promise.resolve(undefined);
      }
      return run(api.setBinding(profile.id, layerIndex, currentSlot, control, action));
    },
    [scope, relayed, view.locked, canAssign, profile.id, layerIndex, currentSlot],
  );

  /** Several bindings at once; returns how many actions landed (`null` when nothing happened). */
  const assignMany = useCallback(
    async (edits: BindingEditReq[]) => {
      if (relayed) {
        toast("Ableton profile: the surface is relayed to Live, so there is nothing to bind here.", "info");
        return null;
      }
      const allowed = edits.filter((e) => {
        const def = CONTROL_BY_ID.get(e.control);
        return !!def && canAssign(def) && !view.locked.has(e.control) && (!e.action || accepts(def.kind, e.action));
      });
      if (allowed.length === 0) {
        toast("Nothing to bind here.", "info");
        return null;
      }
      const done =
        scope === "global"
          ? await run(api.setBindings(null, 0, allowed.map((e) => ({ ...e, slot: "" }))))
          : await run(api.setBindings(profile.id, layerIndex, allowed.map((e) => ({ ...e, slot: currentSlot }))));
      return done ? allowed.filter((e) => e.action).length : null;
    },
    [relayed, canAssign, view.locked, scope, profile.id, layerIndex, currentSlot],
  );

  /** The same action across the row's 8 channels, with the target shifted channel by channel. */
  const fillRow = useCallback(
    async (def: ControlDef, action: Action) => {
      if (def.column === undefined) return;
      const prefix = def.id.replace(/\d+$/, "");
      const edits: BindingEditReq[] = [];
      for (let c = 0; c < 8; c++) {
        const shifted = shiftAction(action, c - def.column, labels);
        if (shifted) edits.push({ control: `${prefix}${c + 1}`, action: shifted });
      }
      const n = await assignMany(edits);
      if (n) toast(`${n} channel${n > 1 ? "s" : ""} filled · ${describeAction(action, labels).short || "action"}`, "info");
    },
    [assignMany, labels],
  );

  const copy = useCallback(
    (control: string) => {
      const action = view.map[control];
      if (!action) return;
      setClipboard({ kind: "action", action });
      toast(`Copied: ${describeAction(action, labels).long}`, "info");
    },
    [view.map, labels],
  );

  const paste = useCallback(
    (control: string) => {
      const def = CONTROL_BY_ID.get(control);
      if (clipboard?.kind !== "action" || !def) return;
      if (!accepts(def.kind, clipboard.action)) {
        toast(`${def.name}: this action does not fit that kind of control.`, "info");
        return;
      }
      assign(control, clipboard.action);
    },
    [clipboard, assign],
  );

  const copyStrip = useCallback(
    (column: number) => {
      const actions = Object.fromEntries(STRIP_PREFIXES.map((p) => [p, view.own[`${p}${column + 1}`] ?? null]));
      setClipboard({ kind: "strip", column, actions });
      toast(`Channel ${column + 1} copied${slotLabel ? ` (${slotLabel} slot)` : ""}`, "info");
    },
    [view.own, slotLabel],
  );

  const pasteStrip = useCallback(
    async (column: number) => {
      if (clipboard?.kind !== "strip") return;
      const delta = column - clipboard.column;
      const edits: BindingEditReq[] = [];
      for (const prefix of STRIP_PREFIXES) {
        const control = `${prefix}${column + 1}`;
        const action = clipboard.actions[prefix];
        if (!action) {
          edits.push({ control, action: null });
          continue;
        }
        const shifted = shiftAction(action, delta, labels);
        if (shifted) edits.push({ control, action: shifted });
      }
      if ((await assignMany(edits)) !== null) toast(`Channel ${clipboard.column + 1} pasted onto channel ${column + 1}`, "info");
    },
    [clipboard, labels, assignMany],
  );

  // Clicking the surface: a modifier key opens its slot instead of being selected.
  const select = useCallback(
    (id: string | null) => {
      const m = id ? MODIFIERS.find((x) => x.control === id) : undefined;
      if (!m) return setSelected(id);
      if (!layered) {
        toast(
          relayed
            ? "Ableton profile: the modifier keys go to Live."
            : `${m.label}: modifier slots live in the layers, not in the global shortcuts.`,
          "info",
        );
        return;
      }
      setModifier((current) => (current === m.id ? null : m.id));
    },
    [layered, relayed],
  );

  const jump = useCallback((m: Modifier | null, g: Gesture) => {
    setScope("layer");
    setModifier(m);
    setGesture(g);
  }, []);

  // Physical activity: highlight, plus selection while Learn is on.
  useControlActivity((control) => {
    if (!CONTROL_BY_ID.has(control)) return;
    setFlashing((prev) => new Set(prev).add(control));
    window.setTimeout(
      () =>
        setFlashing((prev) => {
          const next = new Set(prev);
          next.delete(control);
          return next;
        }),
      450,
    );
    if (learnRef.current && !MODIFIER_IDS.has(control)) setSelected(control);
  });

  // Keyboard: Ctrl+C / Ctrl+V, Delete clears the binding, Escape deselects.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).closest("input, select, textarea, [role=dialog]")) return;
      if (e.key === "Escape") setSelected(null);
      if (!selected) return;
      const column = CONTROL_BY_ID.get(selected)?.column;
      if (e.ctrlKey && e.key.toLowerCase() === "c") {
        e.preventDefault();
        copy(selected);
      } else if (e.ctrlKey && e.key.toLowerCase() === "v") {
        e.preventDefault();
        if (clipboard?.kind === "strip") {
          if (column !== undefined) pasteStrip(column);
        } else paste(selected);
      } else if ((e.key === "Delete" || e.key === "Backspace") && view.own[selected] && !view.locked.has(selected)) {
        assign(selected, null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected, view, clipboard, assign, copy, paste, pasteStrip]);

  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } }));

  const onDragStart = (e: DragStartEvent) => setDragAction((e.active.data.current?.action as Action) ?? null);
  const onDragEnd = (e: DragEndEvent) => {
    const action = e.active.data.current?.action as Action | undefined;
    const def = e.over?.data.current?.def as ControlDef | undefined;
    setDragAction(null);
    if (!action || !def) return;
    if (view.locked.has(def.id) || MODIFIER_IDS.has(def.id) || !canAssign(def)) {
      assign(def.id, action); // shows the explanation
      return;
    }
    if (!accepts(def.kind, action)) {
      toast(
        isContinuous(action)
          ? `${def.name}: a continuous action goes on a fader, a V-Pot or the jog wheel.`
          : `${def.name}: a toggle action goes on a button or a V-Pot push.`,
        "info",
      );
      return;
    }
    if (shiftRef.current && def.column !== undefined) fillRow(def, action);
    else assign(def.id, action);
    setSelected(def.id);
  };

  const tools: InspectorTools = {
    onCopy: () => selected && copy(selected),
    onPaste:
      clipboard?.kind === "action" && selectedDef && canAssign(selectedDef) && accepts(selectedDef.kind, clipboard.action)
        ? () => paste(selectedDef.id)
        : undefined,
    onFillRow: selectedAction && selectedDef?.column !== undefined ? () => fillRow(selectedDef, selectedAction) : undefined,
    onCopyStrip: selectedDef?.column !== undefined ? () => copyStrip(selectedDef.column!) : undefined,
    onPasteStrip: clipboard?.kind === "strip" && selectedDef?.column !== undefined ? () => pasteStrip(selectedDef.column!) : undefined,
    clipboard: clipboard ? (clipboard.kind === "action" ? describeAction(clipboard.action, labels).long : `channel ${clipboard.column + 1}`) : null,
  };

  // What the selected control does in each slot of the layer.
  const uses: SlotUse[] = [];
  if (selectedDef && layered) {
    for (const s of ALL_SLOTS) {
      const action = slotOf(layer, s.key)[selectedDef.id];
      if (action) {
        uses.push({
          modifier: s.modifier,
          gesture: s.gesture,
          label: slotTitle(s.modifier, s.gesture) ?? "Base",
          action,
          current: s.key === currentSlot,
        });
      }
    }
  }

  const summary = {
    where:
      scope === "global"
        ? "Global shortcuts"
        : relayed
          ? "Ableton Live relay"
          : `${layer.name || `Layer ${layerIndex + 1}`} · ${slotLabel ? `${slotLabel} slot` : "base slot"}`,
    count: Object.keys(view.own).length,
    detail: relayed ? "The whole surface is relayed to Live" : undefined,
  };

  const activeModifier = mod ? (MODIFIERS.find((m) => m.id === mod)?.control ?? null) : null;

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={smallestUnderPointer}
      onDragStart={onDragStart}
      onDragEnd={onDragEnd}
      onDragCancel={() => setDragAction(null)}
    >
      <div
        className={cx(
          "grid h-full",
          libraryOpen ? "grid-cols-[272px_minmax(0,1fr)_304px]" : "grid-cols-[minmax(0,1fr)_304px]",
        )}
      >
        {libraryOpen && (
          <Library
            key={profile.id}
            labels={labels}
            profiles={config.profiles}
            app={profile.app}
            relayed={relayed}
            selected={selectedLocked || (selectedDef && !canAssign(selectedDef)) ? null : selectedDef}
            onAssign={assign}
            onShowGlobal={() => setScope("global")}
          />
        )}

        <section className="flex min-w-0 flex-col">
          <EditorHeader
            profile={profile}
            layerIndex={layerIndex}
            scope={scope}
            onScope={setScope}
            libraryOpen={libraryOpen}
            onLibrary={setLibraryOpen}
            onProfiles={() => onPage("profiles")}
          />
          <div className="relative min-h-0 flex-1">
            {layered && (
              <LayerBar layer={layer} modifier={modifier} gesture={gesture} onModifier={setModifier} onGesture={setGesture} />
            )}
            {scope === "global" && (
              <div className="absolute top-4 left-1/2 z-10 flex w-max -translate-x-1/2 items-center gap-3 rounded-xl border border-line bg-bg py-1 pr-1 pl-4 text-sm whitespace-nowrap shadow-xl shadow-black/50">
                <Globe size={16} className="text-ink-muted" />
                <span>
                  <b>Global shortcuts</b>, active in every profile
                </span>
                <Button variant="quiet" onClick={() => setScope("layer")}>
                  Back to the layer
                </Button>
              </div>
            )}
            <div className="absolute inset-0 px-4 pt-20 pb-16">
              <XTouchView
                snapshot={surface}
                bindings={view.map}
                labels={labels}
                lockedIds={view.locked}
                inheritedIds={view.inherited}
                modifierIds={MODIFIER_IDS}
                activeModifier={activeModifier}
                canAssign={canAssign}
                selected={selected}
                onSelect={select}
                onHover={setHovered}
                flashing={flashing}
                dragAction={dragAction}
                tilt={tilt}
              />
            </div>
            <div className="absolute right-4 bottom-4 flex gap-2">
              <ToggleButton active={learn} onClick={() => setLearn(!learn)} title="Select a control by touching it on the surface">
                <Crosshair size={16} /> Learn
              </ToggleButton>
              <ToggleButton active={tilt} onClick={() => setTilt(!tilt)} title="Tilted perspective view">
                <Box size={16} /> 3D
              </ToggleButton>
            </div>
          </div>
          <StatusBar
            hovered={hovered}
            view={view}
            labels={labels}
            summary={
              learn
                ? "Learn: touch a control on the X-Touch to select it."
                : !surface?.connected
                  ? "X-Touch disconnected. You can still edit; the surface syncs as soon as it is plugged in."
                  : summary.where
            }
            clipboard={tools.clipboard}
          />
        </section>

        <Inspector
          def={selectedDef}
          action={selectedAction}
          inherited={!!selected && view.inherited.has(selected)}
          slotLabel={slotLabel}
          labels={labels}
          profile={profile}
          profiles={config.profiles}
          layer={layerIndex}
          scope={scope}
          locked={selectedLocked}
          surface={surface}
          protectCritical={config.ui?.protectCritical ?? true}
          tools={tools}
          uses={uses.some((u) => !u.current) ? uses : []}
          summary={summary}
          onJump={jump}
          onAssign={(action) => selected && assign(selected, action)}
          onClose={() => setSelected(null)}
          onShowGlobal={() => setScope("global")}
          onLcdLabel={(channel, text) => run(api.setLcdLabel(profile.id, layerIndex, channel, text))}
          onLcdColor={(channels, color) => run(api.setLcdColor(profile.id, layerIndex, channels, color))}
        />
      </div>
      <DragOverlay dropAnimation={null}>
        {dragAction ? <DragChip action={dragAction} labels={labels} fillRow={shiftHeld} /> : null}
      </DragOverlay>
    </DndContext>
  );
}

/** Picks the slot being edited (held modifier x gesture), above the surface. */
function LayerBar({
  layer,
  modifier,
  gesture,
  onModifier,
  onGesture,
}: {
  layer: Layer;
  modifier: Modifier | null;
  gesture: Gesture;
  onModifier: (m: Modifier | null) => void;
  onGesture: (g: Gesture) => void;
}) {
  const count = (m: Modifier | null, g: Gesture) => Object.keys(slotOf(layer, slotKey(m, g))).length;
  return (
    <div className="absolute top-4 left-1/2 z-10 flex w-max -translate-x-1/2 items-center gap-2 rounded-xl border border-line bg-bg p-1 shadow-xl shadow-black/50">
      <Segmented
        bare
        value={modifier}
        onChange={onModifier}
        options={[
          { id: null, label: "Base", title: "The base slot: no modifier key held" },
          ...MODIFIERS.map((m) => ({
            id: m.id,
            label: m.label,
            badge: count(m.id, gesture),
            title: `While ${m.label} is held on the surface (unbound controls keep their usual action)`,
          })),
        ]}
      />
      <span className="h-6 w-px bg-line" aria-hidden />
      <Segmented
        bare
        value={gesture}
        onChange={onGesture}
        options={GESTURES.map((g) => ({
          id: g.id,
          label: g.short,
          title: g.hint,
          badge: g.id === "press" ? 0 : count(modifier, g.id),
        }))}
      />
    </div>
  );
}

/** Bottom of the view: what the hovered control does, otherwise what is being edited. */
function StatusBar({
  hovered,
  view,
  labels,
  summary,
  clipboard,
}: {
  hovered: string | null;
  view: { map: Record<string, Action>; inherited: Set<string>; locked: Set<string> };
  labels: LabelCtx;
  summary: string;
  clipboard: string | null;
}) {
  let content: React.ReactNode = <span className="text-ink-muted">{summary}</span>;
  if (hovered?.startsWith("lcd.")) {
    content = <span className="text-ink-muted">Display {hovered.slice(4)}: shows the target of the channel's fader. Click to set it.</span>;
  } else if (hovered && MODIFIER_IDS.has(hovered)) {
    content = (
      <span className="text-ink-muted">
        <b className="text-ink">{CONTROL_BY_ID.get(hovered)?.name}</b>: a modifier key. Holding it on the surface activates its
        slot. Click to edit it.
      </span>
    );
  } else if (hovered) {
    const def = CONTROL_BY_ID.get(hovered);
    const action = view.map[hovered];
    const Icon = action ? iconOf(action) : null;
    content = (
      <span className="flex min-w-0 items-center gap-2">
        <b className="shrink-0 text-ink">{def?.name ?? hovered}</b>
        {action && Icon ? (
          <>
            <Icon size={16} className="shrink-0 text-ink-muted" />
            <span className="truncate text-ink-muted">{describeAction(action, labels, def?.column).long}</span>
            {view.inherited.has(hovered) && <span className="shrink-0 text-ink-muted">(inherited)</span>}
            {view.locked.has(hovered) && <span className="shrink-0 text-ink-muted">(global shortcut)</span>}
          </>
        ) : (
          <span className="text-ink-muted">unassigned</span>
        )}
      </span>
    );
  }
  return (
    <footer className="flex h-12 shrink-0 items-center gap-4 border-t border-line px-4 text-sm">
      <div className="min-w-0 flex-1 truncate">{content}</div>
      {clipboard && (
        <span className="hidden max-w-56 shrink-0 truncate text-xs text-ink-muted xl:inline" title={clipboard}>
          Copied: {clipboard}
        </span>
      )}
      <span className="flex shrink-0 items-center gap-1 text-xs text-ink-muted">
        <Kbd>Ctrl</Kbd>
        <Kbd>C</Kbd>
        <Kbd>V</Kbd>
        <span className="ml-2">
          <Kbd>Del</Kbd>
        </span>
      </span>
    </footer>
  );
}

function EditorHeader({
  profile,
  layerIndex,
  scope,
  onScope,
  libraryOpen,
  onLibrary,
  onProfiles,
}: {
  profile: Profile;
  layerIndex: number;
  scope: Scope;
  onScope: (scope: Scope) => void;
  libraryOpen: boolean;
  onLibrary: (open: boolean) => void;
  onProfiles: () => void;
}) {
  const [editingLayer, setEditingLayer] = useState<number | null>(null);

  const removeLayer = async (index: number) => {
    const ok = await confirmDialog({
      title: `Delete the layer ${profile.layers[index].name}?`,
      message: "Its bindings, across every slot, will be lost.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (ok) run(api.removeLayer(profile.id, index));
  };

  return (
    <header className="flex h-16 shrink-0 items-center gap-2 border-b border-line px-2">
      <IconButton
        icon={libraryOpen ? PanelLeftClose : PanelLeftOpen}
        label={libraryOpen ? "Hide the library" : "Show the library"}
        onClick={() => onLibrary(!libraryOpen)}
      />
      <button
        type="button"
        onClick={onProfiles}
        title="Manage profiles"
        className="h-11 max-w-48 shrink-0 truncate rounded-lg px-2 text-base font-semibold text-ink transition-colors hover:bg-white/5 active:bg-white/10"
      >
        {profile.name}
      </button>

      {profile.app === "ableton" ? (
        <span className="px-2 text-sm text-ink-muted">Mackie relay to Ableton Live</span>
      ) : (
        <div className="flex min-w-0 items-center gap-1 overflow-x-auto" role="tablist" aria-label="Layers">
          {profile.layers.map((l, i) =>
            editingLayer === i ? (
              <input
                key={i}
                autoFocus
                defaultValue={l.name}
                aria-label="Layer name"
                onBlur={(e) => {
                  setEditingLayer(null);
                  if (e.target.value.trim() && e.target.value !== l.name) run(api.renameLayer(profile.id, i, e.target.value));
                }}
                onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
                className="h-11 w-36 rounded-lg border border-accent bg-bg px-3 text-sm outline-none"
              />
            ) : (
              <div key={i} className="flex shrink-0 items-center">
                <button
                  type="button"
                  role="tab"
                  aria-selected={scope === "layer" && i === layerIndex}
                  onClick={() => {
                    onScope("layer");
                    run(api.setLayer(i));
                  }}
                  onDoubleClick={() => setEditingLayer(i)}
                  title="A layer. Click to show it on the surface, double-click to rename it."
                  className={cx(
                    "h-11 max-w-36 truncate rounded-lg px-3 text-sm transition-colors",
                    scope === "layer" && i === layerIndex
                      ? "bg-white/10 font-semibold text-ink"
                      : "text-ink-muted hover:bg-white/5 hover:text-ink active:bg-white/10",
                  )}
                >
                  {l.name || `Layer ${i + 1}`}
                </button>
                {profile.layers.length > 1 && scope === "layer" && i === layerIndex && (
                  <IconButton icon={X} size={16} tone="danger" label="Delete the layer" onClick={() => removeLayer(i)} />
                )}
              </div>
            ),
          )}
          <IconButton icon={Plus} label="Add a layer" onClick={() => run(api.addLayer(profile.id))} />
        </div>
      )}

      <div className="ml-auto pr-2">
        <ToggleButton
          active={scope === "global"}
          onClick={() => onScope(scope === "global" ? "layer" : "global")}
          title="Shortcuts active in every profile (F1, F2, ... switch profiles)"
        >
          <Globe size={16} /> Globals
        </ToggleButton>
      </div>
    </header>
  );
}

function ToggleButton({
  active,
  onClick,
  title,
  children,
}: {
  active: boolean;
  onClick: () => void;
  title: string;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      aria-pressed={active}
      className={cx(
        "flex h-11 items-center gap-2 rounded-lg border bg-bg px-4 text-sm font-semibold transition-colors",
        active ? "border-accent text-accent" : "border-line-strong text-ink hover:bg-white/6 active:bg-white/10",
      )}
    >
      {children}
    </button>
  );
}
