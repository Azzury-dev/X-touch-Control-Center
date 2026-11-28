// Bridge to the Rust backend: shared types, Tauri commands and events.
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

// --- X-Touch -----------------------------------------------------------------------

export interface XTouchStatus {
  connected: boolean;
  inputPort: string | null;
  outputPort: string | null;
  /** Last connection error (e.g. the port is already open in another application). */
  error: string | null;
}

/** Mirror of what the surface shows (`surface::SurfaceSnapshot`). */
export interface SurfaceSnapshot {
  connected: boolean;
  /** 9 positions, 14-bit (0-16383), with the master last. */
  faders: number[];
  touched: boolean[];
  /** 128 notes: 0 off, 1 on, 2 blinking. */
  leds: number[];
  /** Raw value of the 8 rings: bit 6 the center LED, bits 4-5 the mode, bits 0-3 the position. */
  rings: number[];
  /** The 2 lines of 56 characters (7 per channel). */
  lcd: [string, string];
  /** Color of the 8 LCDs: 0 black ... 7 white (the order of `LCD_COLORS`). */
  lcdColors: number[];
  meters: number[];
  /** One character per digit, followed by "." when the dot is lit. */
  assignment: string;
  timecode: string;
  profileId: string;
  layer: number;
}

// --- Voicemeeter --------------------------------------------------------------------

export type VmKind = "standard" | "banana" | "potato";
export type VmBus = "A1" | "A2" | "A3" | "A4" | "A5" | "B1" | "B2" | "B3";

export interface VmStatus {
  dllPath: string | null;
  connected: boolean;
  kind: VmKind | null;
  version: string | null;
  error: string | null;
  strips: { name: string; label: string }[];
  buses: { bus: VmBus; label: string }[];
}

// --- OBS / Ableton -----------------------------------------------------------------

export interface ObsStatus {
  enabled: boolean;
  connected: boolean;
  version: string | null;
  error: string | null;
  /** Scenes in the order OBS's UI shows them. */
  scenes: string[];
  /** Audio sources in OBS's order. */
  inputs: string[];
  currentScene: string | null;
}

export interface ObsSettings {
  enabled: boolean;
  host: string;
  port: number;
  password: string;
}

export interface AbletonStatus {
  configured: boolean;
  connected: boolean;
  toLive: string;
  fromLive: string;
  error: string | null;
}

export interface AbletonSettings {
  /** The loopMIDI port the app writes to (the MackieControl surface's input in Live). */
  toLive: string;
  /** The loopMIDI port Live writes to (the surface's output in Live). */
  fromLive: string;
}

/** An OBS scene or source: its position in OBS's list (1 is the first) or its name. */
export type ObsRef = number | string;

// --- Windows audio -------------------------------------------------------------

export interface WinAudioStatus {
  available: boolean;
  error: string | null;
  /** Applications that currently have an audio session (`id` is the executable without .exe). */
  apps: { id: string; name: string }[];
}

// --- Configuration ------------------------------------------------------------------

/** Text id of a control (`fader.1`, `btn.mute.3`, `vpot_push.2`, ...). */
export type ControlId = string;

/** Mirror of `config::Action` (strip indices are 0-based). */
export type Action =
  | { type: "none" }
  | { type: "vmStripGain"; strip: number }
  | { type: "vmStripMute"; strip: number }
  | { type: "vmStripSolo"; strip: number }
  | { type: "vmStripBus"; strip: number; bus: VmBus }
  | { type: "vmStripPan"; strip: number }
  | { type: "vmBusGain"; bus: VmBus }
  | { type: "vmBusMute"; bus: VmBus }
  | { type: "vmStripGainReset"; strip: number }
  | { type: "vmBusGainReset"; bus: VmBus }
  | { type: "obsSwitchScene"; scene: ObsRef }
  | { type: "obsToggleSourceMute"; source: ObsRef }
  | { type: "obsSourceVolume"; source: ObsRef }
  | { type: "obsToggleStream" }
  | { type: "obsToggleRecord" }
  | { type: "vmRecorder"; command: VmRecorderCommand }
  | { type: "winAppVolume"; app: string }
  | { type: "winAppMute"; app: string }
  | { type: "winMasterVolume" }
  | { type: "winMasterMute" }
  | { type: "launchApp"; target: string; args: string }
  | { type: "keyPress"; keys: string }
  | { type: "delay"; ms: number }
  | { type: "macro"; name: string; steps: Action[] }
  | { type: "layerNext" }
  | { type: "layerPrev" }
  | { type: "switchProfile"; profileId: string };

export type ActionType = Action["type"];

export type VmRecorderCommand = "play" | "stop" | "record" | "pause" | "rewind" | "fastForward";

/** The X-Touch's modifier keys (while held they overlay another slot of bindings). */
export type Modifier = "shift" | "option" | "control" | "alt";
/** Gesture on a button. */
export type Gesture = "press" | "long" | "double";

/** A slot's key: `""` (the base one), `"shift"`, `"long"`, `"alt+double"`, ... */
export function slotKey(modifier: Modifier | null, gesture: Gesture): string {
  return [modifier, gesture === "press" ? null : gesture].filter(Boolean).join("+");
}

export interface Layer {
  name: string;
  /** The base slot: single press, no modifier. */
  bindings: Record<ControlId, Action>;
  /** The other slots (modifiers, long press, double press), by slot key. */
  slots?: Record<string, Record<ControlId, Action>>;
  /** Text forced on the LCDs' top line (the key is the channel, 1-8). */
  lcdLabels: Record<string, string>;
  /** LCD color (the key is the channel, 1-8); missing means white. */
  lcdColors: Record<string, LcdColor>;
}

export type LcdColor = "black" | "red" | "green" | "yellow" | "blue" | "magenta" | "cyan" | "white";

export type AppKind = "voicemeeter" | "obs" | "ableton" | "generic";

export interface Profile {
  id: string;
  name: string;
  app: AppKind;
  layers: Layer[];
}

export interface AppConfig {
  version: number;
  profiles: Profile[];
  activeProfile: string;
  globalBindings: Record<ControlId, Action>;
  obs: ObsSettings;
  ableton: AbletonSettings;
  ui: UiSettings;
}

export interface UiSettings {
  /** Closing the window minimizes it to the notification area. */
  minimizeToTray: boolean;
  /** OBS stream and recording: the button has to be held for ~1 s. */
  protectCritical: boolean;
}

/** One binding of a batch (`set_bindings`). */
export interface BindingEdit {
  control: ControlId;
  slot: string;
  action: Action | null;
}

export type Preset = "vmBanana" | "vmPotato" | "obs" | "ableton";

// --- Diagnostics ---------------------------------------------------------------

export type LogDir = "in" | "out" | "info";

export interface MidiLogEntry {
  id: number;
  /** Milliseconds since the engine started. */
  t: number;
  dir: LogDir;
  raw: string;
  desc: string;
}

export interface MidiPorts {
  inputs: string[];
  outputs: string[];
}

export type LedState = "off" | "on" | "blink";
export type LcdLine = "top" | "bottom";
export type RingMode = "dot" | "boostCut" | "wrap" | "spread";

/** Mirror of `engine::TestCommand` (0-based indices). */
export type TestCommand =
  | { type: "led"; note: number; state: LedState }
  | { type: "allLeds"; state: LedState }
  | { type: "fader"; index: number; value: number }
  | { type: "lcd"; channel: number; line: LcdLine; text: string }
  | { type: "lcdFullLine"; line: LcdLine; text: string }
  | { type: "meter"; channel: number; level: number }
  | { type: "vPotRing"; index: number; mode: RingMode; position: number; center: boolean }
  | { type: "lcdColors"; colors: number[] }
  | { type: "timecode"; text: string }
  | { type: "assignment"; text: string }
  | { type: "raw"; bytes: number[] };

// --- Commands ------------------------------------------------------------------

export const api = {
  getXTouchStatus: () => invoke<XTouchStatus>("get_xtouch_status"),
  getVmStatus: () => invoke<VmStatus>("get_vm_status"),
  getObsStatus: () => invoke<ObsStatus>("get_obs_status"),
  getAbletonStatus: () => invoke<AbletonStatus>("get_ableton_status"),
  getWinAudioStatus: () => invoke<WinAudioStatus>("get_win_audio_status"),
  setObsSettings: (settings: ObsSettings) => invoke<AppConfig>("set_obs_settings", { settings }),
  setAbletonSettings: (settings: AbletonSettings) => invoke<AppConfig>("set_ableton_settings", { settings }),
  getSurface: () => invoke<SurfaceSnapshot>("get_surface"),
  getConfig: () => invoke<AppConfig>("get_config"),
  listPorts: () => invoke<MidiPorts>("list_midi_ports"),
  /** Version of this build, read from `tauri.conf.json` (the release workflow sets it from the tag). */
  getVersion,

  setActiveProfile: (id: string) => invoke<AppConfig>("set_active_profile", { id }),
  setLayer: (layer: number) => invoke<void>("set_layer", { layer }),
  createProfile: (name: string, preset: Preset | null, kind: AppKind | null = null) =>
    invoke<AppConfig>("create_profile", { name, preset, kind }),
  duplicateProfile: (id: string) => invoke<AppConfig>("duplicate_profile", { id }),
  deleteProfile: (id: string) => invoke<AppConfig>("delete_profile", { id }),
  renameProfile: (id: string, name: string) => invoke<AppConfig>("rename_profile", { id, name }),
  loadPreset: (id: string, preset: Preset) => invoke<AppConfig>("load_preset", { id, preset }),
  addLayer: (id: string) => invoke<AppConfig>("add_layer", { id }),
  removeLayer: (id: string, layer: number) => invoke<AppConfig>("remove_layer", { id, layer }),
  renameLayer: (id: string, layer: number, name: string) => invoke<AppConfig>("rename_layer", { id, layer, name }),
  setBinding: (id: string, layer: number, slot: string, control: ControlId, action: Action | null) =>
    invoke<AppConfig>("set_binding", { id, layer, slot, control, action }),
  /** A null `id` means the global shortcuts. */
  setBindings: (id: string | null, layer: number, edits: BindingEdit[]) =>
    invoke<AppConfig>("set_bindings", { id, layer, edits }),
  setGlobalBinding: (control: ControlId, action: Action | null) =>
    invoke<AppConfig>("set_global_binding", { control, action }),
  setLcdLabel: (id: string, layer: number, channel: number, text: string) =>
    invoke<AppConfig>("set_lcd_label", { id, layer, channel, text }),
  setLcdColor: (id: string, layer: number, channels: number[], color: LcdColor) =>
    invoke<AppConfig>("set_lcd_color", { id, layer, channels, color }),
  exportProfile: (id: string, path: string) => invoke<void>("export_profile", { id, path }),
  importProfile: (path: string) => invoke<AppConfig>("import_profile", { path }),
  setUiSettings: (settings: UiSettings) => invoke<AppConfig>("set_ui_settings", { settings }),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),

  sendTest: (cmd: TestCommand) => invoke<void>("send_test", { cmd }),
  resetSurface: () => invoke<void>("reset_surface"),
  runDemo: () => invoke<void>("run_demo"),
};

/** Fire-and-forget send of a test command. */
export function sendTest(cmd: TestCommand) {
  api.sendTest(cmd).catch((e) => console.error("send_test", cmd, e));
}

// --- Events ---------------------------------------------------------------------------

const on =
  <T>(name: string) =>
  (cb: (payload: T) => void) =>
    listen<T>(name, (e) => cb(e.payload));

export const events = {
  onXTouchStatus: on<XTouchStatus>("xtouch-status"),
  onVmStatus: on<VmStatus>("vm-status"),
  onObsStatus: on<ObsStatus>("obs-status"),
  onAbletonStatus: on<AbletonStatus>("ableton-status"),
  onWinAudioStatus: on<WinAudioStatus>("win-audio-status"),
  onSurface: on<SurfaceSnapshot>("surface-state"),
  onConfig: on<AppConfig>("config-changed"),
  onMidiLog: on<MidiLogEntry[]>("midi-log"),
  onControlActivity: on<{ control: ControlId }>("control-activity"),
};

/** Adapts a `listen()` to a useEffect (handles unmounting before the promise resolves). */
export function subscribe(pending: Promise<UnlistenFn>): () => void {
  let disposed = false;
  let unlisten: UnlistenFn | undefined;
  pending.then((fn) => {
    if (disposed) fn();
    else unlisten = fn;
  });
  return () => {
    disposed = true;
    unlisten?.();
  };
}
