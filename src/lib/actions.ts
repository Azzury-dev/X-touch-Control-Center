// Catalog of the actions on the UI side: labels, which controls they fit, and the
// names of the Voicemeeter strips / buses and the OBS scenes / sources.
import type {
  Action,
  ActionType,
  ObsRef,
  ObsStatus,
  VmBus,
  VmKind,
  VmRecorderCommand,
  VmStatus,
  WinAudioStatus,
} from "./api";

export type ControlKind = "fader" | "vpot" | "vpotPush" | "button" | "jog";

// --- Voicemeeter ----------------------------------------------------------------------

const LAYOUTS: Record<VmKind, { strips: string[]; buses: VmBus[] }> = {
  standard: { strips: ["In 1", "In 2", "VAIO"], buses: ["A1", "B1"] },
  banana: { strips: ["In 1", "In 2", "In 3", "VAIO", "AUX"], buses: ["A1", "A2", "A3", "B1", "B2"] },
  potato: {
    strips: ["In 1", "In 2", "In 3", "In 4", "In 5", "VAIO", "AUX", "VAIO3"],
    buses: ["A1", "A2", "A3", "A4", "A5", "B1", "B2", "B3"],
  },
};

export const ALL_BUSES: VmBus[] = LAYOUTS.potato.buses;

export interface VmInfo {
  connected: boolean;
  kind: VmKind | null;
  strips: { name: string; label: string }[];
  buses: { bus: VmBus; label: string }[];
}

/** Available strips and buses: Voicemeeter's own while it runs, otherwise the
 * largest layout (Potato). */
export function vmInfo(status: VmStatus | null): VmInfo {
  if (status?.connected && status.kind) {
    return { connected: true, kind: status.kind, strips: status.strips, buses: status.buses };
  }
  const layout = LAYOUTS.potato;
  return {
    connected: false,
    kind: null,
    strips: layout.strips.map((_, i) => ({ name: `Strip ${i + 1}`, label: "" })),
    buses: layout.buses.map((bus) => ({ bus, label: "" })),
  };
}

export function stripName(info: VmInfo, strip: number) {
  const s = info.strips[strip];
  return s?.label.trim() || s?.name || `Strip ${strip + 1}`;
}

export function busName(info: VmInfo, bus: VmBus) {
  const label = info.buses.find((b) => b.bus === bus)?.label.trim();
  return label ? `${bus} · ${label}` : bus;
}

export const VM_KIND_LABEL: Record<VmKind, string> = {
  standard: "Voicemeeter",
  banana: "Voicemeeter Banana",
  potato: "Voicemeeter Potato",
};

// --- OBS ----------------------------------------------------------------------------------

export interface ObsInfo {
  connected: boolean;
  scenes: string[];
  inputs: string[];
}

export function obsInfo(status: ObsStatus | null): ObsInfo {
  return { connected: !!status?.connected, scenes: status?.scenes ?? [], inputs: status?.inputs ?? [] };
}

/** How many slots are offered for scenes and sources targeted "by position". */
export const OBS_SLOTS = 8;

/** Labels for an OBS scene or source targeted by position or by name. */
function obsTarget(ref: ObsRef, list: string[], noun: string) {
  if (typeof ref === "number") {
    const name = list[ref - 1];
    return { short: name ?? `${noun} ${ref}`, long: name ? `${noun} #${ref} (currently "${name}")` : `${noun} #${ref}` };
  }
  return { short: ref, long: `"${ref}"` };
}

// --- Windows ----------------------------------------------------------------------------

export interface WinInfo {
  available: boolean;
  apps: { id: string; name: string }[];
}

export function winInfo(status: WinAudioStatus | null): WinInfo {
  return { available: !!status?.available, apps: status?.apps ?? [] };
}

/** An application's display name (`discord` becomes "Discord", even when it is silent). */
export function appName(info: WinInfo, id: string) {
  return info.apps.find((a) => a.id === id)?.name ?? (id ? id[0].toUpperCase() + id.slice(1) : "?");
}

export const RECORDER_COMMANDS: { id: VmRecorderCommand; label: string; short: string }[] = [
  { id: "play", label: "Play", short: "Play" },
  { id: "stop", label: "Stop", short: "Stop" },
  { id: "record", label: "Record", short: "Record" },
  { id: "pause", label: "Pause", short: "Pause" },
  { id: "rewind", label: "Rewind", short: "Rew" },
  { id: "fastForward", label: "Fast forward", short: "FF" },
];

/** Special keys offered for keyboard shortcuts. */
export const MEDIA_KEYS: { keys: string; label: string }[] = [
  { keys: "playpause", label: "Play / pause" },
  { keys: "next", label: "Next track" },
  { keys: "prev", label: "Previous track" },
  { keys: "volumeup", label: "Volume up" },
  { keys: "volumedown", label: "Volume down" },
  { keys: "mute", label: "Mute (Windows)" },
];

// --- Label context -------------------------------------------------------------

export interface LabelCtx {
  vm: VmInfo;
  obs: ObsInfo;
  win: WinInfo;
  profileNames: Record<string, string>;
}

// --- Compatibility -------------------------------------------------------------

const CONTINUOUS: ActionType[] = [
  "vmStripGain",
  "vmStripPan",
  "vmBusGain",
  "obsSourceVolume",
  "winAppVolume",
  "winMasterVolume",
];

export const isContinuous = (action: Action) => CONTINUOUS.includes(action.type);

/** Starting or stopping an OBS stream or recording (macros included) has to be
 * confirmed with a press-and-hold. */
export function isCritical(action: Action): boolean {
  if (action.type === "macro") return action.steps.some(isCritical);
  return action.type === "obsToggleStream" || action.type === "obsToggleRecord";
}

export const isContinuousControl = (kind: ControlKind) => kind === "fader" || kind === "vpot" || kind === "jog";

/** A fader or V-Pot drives a value, while a button triggers a toggle. */
export function accepts(kind: ControlKind, action: Action) {
  if (action.type === "none") return true;
  return isContinuous(action) === isContinuousControl(kind);
}

// --- Labels --------------------------------------------------------------------

export interface ActionLabel {
  /** Short text shown on the surface (a button, a chip). */
  short: string;
  /** Full description (inspector, tooltip). */
  long: string;
}

/**
 * `column` is the control's channel: an action on that same strip does not need to
 * repeat its name (just "Mute" on MUTE 1 for strip 1).
 */
export function describeAction(action: Action, ctx: LabelCtx, column?: number): ActionLabel {
  const strip = (i: number) => stripName(ctx.vm, i);
  const tag = (i: number) => (column === i ? "" : ` ${strip(i)}`);
  switch (action.type) {
    case "none":
      return { short: "", long: "No action" };
    case "vmStripGain":
      return { short: strip(action.strip), long: `Gain of strip ${strip(action.strip)}` };
    case "vmStripPan":
      return { short: `Pan${tag(action.strip)}`, long: `Pan of strip ${strip(action.strip)}` };
    case "vmStripMute":
      return { short: `Mute${tag(action.strip)}`, long: `Mute of strip ${strip(action.strip)}` };
    case "vmStripSolo":
      return { short: `Solo${tag(action.strip)}`, long: `Solo of strip ${strip(action.strip)}` };
    case "vmStripBus":
      return {
        short: `→${action.bus}${tag(action.strip)}`,
        long: `Route ${strip(action.strip)} to bus ${busName(ctx.vm, action.bus)}`,
      };
    case "vmBusGain":
      return { short: `Bus ${action.bus}`, long: `Gain of bus ${busName(ctx.vm, action.bus)}` };
    case "vmBusMute":
      return { short: `Mute ${action.bus}`, long: `Mute of bus ${busName(ctx.vm, action.bus)}` };
    case "vmStripGainReset":
      return { short: `0 dB${tag(action.strip)}`, long: `Set the gain of strip ${strip(action.strip)} to 0 dB` };
    case "vmBusGainReset":
      return { short: `0 dB ${action.bus}`, long: `Set the gain of bus ${busName(ctx.vm, action.bus)} to 0 dB` };
    case "obsSwitchScene": {
      const t = obsTarget(action.scene, ctx.obs.scenes, "Scene");
      return { short: t.short, long: `OBS scene ${t.long}` };
    }
    case "obsToggleSourceMute": {
      const t = obsTarget(action.source, ctx.obs.inputs, "Source");
      return { short: `Mute ${t.short}`, long: `Mute of OBS source ${t.long}` };
    }
    case "obsSourceVolume": {
      const t = obsTarget(action.source, ctx.obs.inputs, "Source");
      return { short: t.short, long: `Volume of OBS source ${t.long}` };
    }
    case "obsToggleStream":
      return { short: "Stream", long: "Start or stop the OBS stream" };
    case "obsToggleRecord":
      return { short: "Rec", long: "Start or stop the OBS recording" };
    case "vmRecorder": {
      const c = RECORDER_COMMANDS.find((r) => r.id === action.command);
      return { short: c?.short ?? action.command, long: `Voicemeeter player: ${c?.label.toLowerCase() ?? action.command}` };
    }
    case "winAppVolume": {
      const name = appName(ctx.win, action.app);
      return { short: name, long: `Volume of ${name} (Windows mixer)` };
    }
    case "winAppMute": {
      const name = appName(ctx.win, action.app);
      return { short: `Mute ${name}`, long: `Mute of ${name} (Windows mixer)` };
    }
    case "winMasterVolume":
      return { short: "Windows", long: "Volume of the Windows output" };
    case "winMasterMute":
      return { short: "Mute Win", long: "Mute of the Windows output" };
    case "launchApp": {
      const file = action.target.split(/[\\/]/).pop() || action.target;
      return action.target
        ? { short: file.replace(/\.(exe|lnk)$/i, ""), long: `Open "${action.target}"${action.args ? ` ${action.args}` : ""}` }
        : { short: "Open...", long: "Open an application (none chosen yet)" };
    }
    case "keyPress":
      return action.keys
        ? { short: action.keys, long: `Keyboard shortcut ${action.keys}` }
        : { short: "Keys...", long: "Keyboard shortcut (not set yet)" };
    case "delay":
      return { short: `${action.ms} ms`, long: `Wait ${action.ms} ms` };
    case "macro": {
      const steps = action.steps.map((step) => describeAction(step, ctx).long);
      const title = action.name.trim() || "Macro";
      return { short: title, long: steps.length ? `${title}: ${steps.join(" -> ")}` : `${title} (empty)` };
    }
    case "layerNext":
      return { short: "Layer +", long: "Next layer" };
    case "layerPrev":
      return { short: "Layer -", long: "Previous layer" };
    case "switchProfile": {
      const name = ctx.profileNames[action.profileId] ?? action.profileId;
      return { short: name, long: `Activate the "${name}" profile` };
    }
  }
}

// --- Inspector form ------------------------------------------------------------

export interface ActionTypeDef {
  type: ActionType;
  label: string;
  group: string;
  needsStrip?: boolean;
  needsBus?: boolean;
  needsProfile?: boolean;
  needsScene?: boolean;
  needsSource?: boolean;
  needsCommand?: boolean;
  needsApp?: boolean;
  /** Only available as a macro step. */
  stepOnly?: boolean;
}

export const ACTION_GROUPS = ["Voicemeeter", "OBS", "Windows", "System", "Profiles"];

export const ACTION_TYPES: ActionTypeDef[] = [
  { type: "vmStripGain", label: "Gain of a strip", group: "Voicemeeter", needsStrip: true },
  { type: "vmStripPan", label: "Pan of a strip", group: "Voicemeeter", needsStrip: true },
  { type: "vmStripMute", label: "Mute of a strip", group: "Voicemeeter", needsStrip: true },
  { type: "vmStripSolo", label: "Solo of a strip", group: "Voicemeeter", needsStrip: true },
  { type: "vmStripBus", label: "Route a strip to a bus", group: "Voicemeeter", needsStrip: true, needsBus: true },
  { type: "vmStripGainReset", label: "Set a strip's gain to 0 dB", group: "Voicemeeter", needsStrip: true },
  { type: "vmBusGain", label: "Gain of a bus", group: "Voicemeeter", needsBus: true },
  { type: "vmBusMute", label: "Mute of a bus", group: "Voicemeeter", needsBus: true },
  { type: "vmBusGainReset", label: "Set a bus's gain to 0 dB", group: "Voicemeeter", needsBus: true },
  { type: "obsSourceVolume", label: "Volume of a source", group: "OBS", needsSource: true },
  { type: "obsToggleSourceMute", label: "Mute of a source", group: "OBS", needsSource: true },
  { type: "obsSwitchScene", label: "Switch scene", group: "OBS", needsScene: true },
  { type: "obsToggleStream", label: "Stream (start / stop)", group: "OBS" },
  { type: "obsToggleRecord", label: "Recording (start / stop)", group: "OBS" },
  { type: "vmRecorder", label: "Player / recorder", group: "Voicemeeter", needsCommand: true },
  { type: "winAppVolume", label: "Volume of an application", group: "Windows", needsApp: true },
  { type: "winAppMute", label: "Mute of an application", group: "Windows", needsApp: true },
  { type: "winMasterVolume", label: "Volume of the output", group: "Windows" },
  { type: "winMasterMute", label: "Mute of the output", group: "Windows" },
  { type: "macro", label: "Macro (several actions)", group: "System" },
  { type: "launchApp", label: "Open an application or file", group: "System" },
  { type: "keyPress", label: "Keyboard shortcut", group: "System" },
  { type: "delay", label: "Wait", group: "System", stepOnly: true },
  { type: "switchProfile", label: "Activate a profile", group: "Profiles", needsProfile: true },
  { type: "layerPrev", label: "Previous layer", group: "Profiles" },
  { type: "layerNext", label: "Next layer", group: "Profiles" },
];

export interface ActionParams {
  strip: number;
  bus: VmBus;
  profileId: string;
  scene: ObsRef;
  source: ObsRef;
  command: VmRecorderCommand;
  app: string;
  target: string;
  args: string;
  keys: string;
  ms: number;
  name: string;
  steps: Action[];
}

export const DEFAULT_PARAMS: ActionParams = {
  strip: 0,
  bus: "A1",
  profileId: "",
  scene: 1,
  source: 1,
  command: "play",
  app: "",
  target: "",
  args: "",
  keys: "",
  ms: 500,
  name: "",
  steps: [],
};

/** Parameters of an existing action (anything missing comes from `defaults`, then
 * from the built-in defaults). */
export function paramsOf(action: Action | null, defaults: Partial<ActionParams> = {}): ActionParams {
  const p: ActionParams = { ...DEFAULT_PARAMS, ...defaults };
  if (!action) return p;
  if ("strip" in action) p.strip = action.strip;
  if ("bus" in action) p.bus = action.bus;
  if ("scene" in action) p.scene = action.scene;
  if ("source" in action) p.source = action.source;
  if ("profileId" in action) p.profileId = action.profileId;
  if ("command" in action) p.command = action.command;
  if ("app" in action) p.app = action.app;
  if ("target" in action) p.target = action.target;
  if ("args" in action) p.args = action.args;
  if ("keys" in action) p.keys = action.keys;
  if ("ms" in action) p.ms = action.ms;
  if ("steps" in action) {
    p.name = action.name;
    p.steps = action.steps;
  }
  return p;
}

/** Builds an action from the form (its type plus parameters). */
export function makeAction(type: ActionType, p: ActionParams): Action {
  switch (type) {
    case "vmStripGain":
    case "vmStripPan":
    case "vmStripMute":
    case "vmStripSolo":
    case "vmStripGainReset":
      return { type, strip: p.strip };
    case "vmStripBus":
      return { type, strip: p.strip, bus: p.bus };
    case "vmBusGain":
    case "vmBusMute":
    case "vmBusGainReset":
      return { type, bus: p.bus };
    case "obsSwitchScene":
      return { type, scene: p.scene };
    case "obsToggleSourceMute":
    case "obsSourceVolume":
      return { type, source: p.source };
    case "vmRecorder":
      return { type, command: p.command };
    case "winAppVolume":
    case "winAppMute":
      return { type, app: p.app };
    case "launchApp":
      return { type, target: p.target, args: p.args };
    case "keyPress":
      return { type, keys: p.keys };
    case "delay":
      return { type, ms: p.ms };
    case "macro":
      return { type, name: p.name, steps: p.steps };
    case "obsToggleStream":
    case "obsToggleRecord":
    case "winMasterVolume":
    case "winMasterMute":
    case "layerNext":
    case "layerPrev":
      return { type };
    case "switchProfile":
      return { type, profileId: p.profileId };
    default:
      return { type: "none" };
  }
}

/** Stable key of an action (used as a drag-and-drop id). */
export const actionKey = (action: Action) => JSON.stringify(action);

/**
 * The same action shifted by `delta` channels (copying a channel, filling a row):
 * a Voicemeeter strip, or an OBS scene / source targeted by position. `null` when
 * the target does not exist (a strip beyond Voicemeeter's, or a position below 1).
 */
export function shiftAction(action: Action, delta: number, ctx: LabelCtx): Action | null {
  if (delta === 0) return action;
  if ("strip" in action) {
    const strip = action.strip + delta;
    return strip >= 0 && strip < ctx.vm.strips.length ? { ...action, strip } : null;
  }
  const shiftRef = (ref: ObsRef) => (typeof ref === "number" ? (ref + delta >= 1 ? ref + delta : null) : ref);
  if ("scene" in action) {
    const scene = shiftRef(action.scene);
    return scene === null ? null : { ...action, scene };
  }
  if ("source" in action) {
    const source = shiftRef(action.source);
    return source === null ? null : { ...action, source };
  }
  return action;
}

// --- Categories (color and icon in the UI) -------------------------------------

export type ActionCategory = "vm" | "obs" | "win" | "sys" | "nav";

export function categoryOf(action: Action): ActionCategory {
  const type = action.type;
  if (type.startsWith("vm")) return "vm";
  if (type.startsWith("obs")) return "obs";
  if (type.startsWith("win")) return "win";
  if (type === "layerNext" || type === "layerPrev" || type === "switchProfile") return "nav";
  return "sys";
}

/** How many bindings a layer holds, across every slot. */
export function countBindings(layer: { bindings: Record<string, Action>; slots?: Record<string, Record<string, Action>> }) {
  return (
    Object.keys(layer.bindings).length +
    Object.values(layer.slots ?? {}).reduce((sum, slot) => sum + Object.keys(slot).length, 0)
  );
}
