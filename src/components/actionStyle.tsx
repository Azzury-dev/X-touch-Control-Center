// Look of the actions: which application each type belongs to, and its icon.
import {
  AppWindow,
  ArrowLeftRight,
  Circle,
  Clapperboard,
  FastForward,
  Keyboard,
  Layers,
  MonitorSpeaker,
  Pause,
  Play,
  Radio,
  Rewind,
  Route,
  SlidersVertical,
  Square,
  Timer,
  ToggleLeft,
  Undo2,
  Volume2,
  VolumeX,
  Workflow,
  type LucideIcon,
} from "lucide-react";
import type { Action } from "../lib/api";
import { categoryOf, type ActionCategory } from "../lib/actions";

/** The application an action belongs to: its label and icon (no color, since the
 * app uses a single accent). */
export interface CategoryStyle {
  label: string;
  icon: LucideIcon;
}

export const CATEGORY: Record<ActionCategory, CategoryStyle> = {
  vm: { label: "Voicemeeter", icon: SlidersVertical },
  obs: { label: "OBS", icon: Clapperboard },
  win: { label: "Windows", icon: MonitorSpeaker },
  sys: { label: "System", icon: Workflow },
  nav: { label: "Profiles and layers", icon: Layers },
};

export const styleOf = (action: Action) => CATEGORY[categoryOf(action)];

/** Icon of one specific action. */
export function iconOf(action: Action): LucideIcon {
  switch (action.type) {
    case "vmStripGain":
    case "vmBusGain":
    case "vmStripPan":
    case "obsSourceVolume":
    case "winAppVolume":
    case "winMasterVolume":
      return action.type === "vmStripPan" ? ArrowLeftRight : SlidersVertical;
    case "vmStripMute":
    case "vmBusMute":
    case "obsToggleSourceMute":
    case "winAppMute":
    case "winMasterMute":
      return VolumeX;
    case "vmStripSolo":
      return Volume2;
    case "vmStripBus":
      return Route;
    case "vmStripGainReset":
    case "vmBusGainReset":
      return Undo2;
    case "vmRecorder":
      return { play: Play, stop: Square, record: Circle, pause: Pause, rewind: Rewind, fastForward: FastForward }[action.command];
    case "obsSwitchScene":
      return Clapperboard;
    case "obsToggleStream":
      return Radio;
    case "obsToggleRecord":
      return Circle;
    case "launchApp":
      return AppWindow;
    case "keyPress":
      return Keyboard;
    case "delay":
      return Timer;
    case "macro":
      return Workflow;
    case "layerNext":
    case "layerPrev":
    case "switchProfile":
      return Layers;
    default:
      return ToggleLeft;
  }
}

