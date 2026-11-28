// Editor concepts shared by its panels: slots, gestures, channel strips.
import { slotKey, type Action, type Gesture, type Layer, type Modifier } from "../lib/api";

export type Scope = "layer" | "global";

/** Modifier keys: holding one on the surface activates its slot. */
export const MODIFIERS: { id: Modifier; label: string; control: string }[] = [
  { id: "shift", label: "SHIFT", control: "btn.shift" },
  { id: "option", label: "OPTION", control: "btn.option" },
  { id: "control", label: "CONTROL", control: "btn.control" },
  { id: "alt", label: "ALT", control: "btn.alt" },
];
export const MODIFIER_IDS = new Set(MODIFIERS.map((m) => m.control));

export const GESTURES: { id: Gesture; label: string; short: string; hint: string }[] = [
  { id: "press", label: "Press", short: "Press", hint: "A single press" },
  { id: "long", label: "Long press", short: "Long", hint: "Long press: the button held for 0.6 s" },
  { id: "double", label: "Double press", short: "Double", hint: "Double press: two quick presses (the single press then waits 0.3 s)" },
];

/** The controls of one channel strip, copied and pasted together (`<prefix><channel 1-8>`). */
export const STRIP_PREFIXES = ["vpot.", "vpot_push.", "btn.rec.", "btn.solo.", "btn.mute.", "btn.select.", "fader."];

export type Clipboard =
  | { kind: "action"; action: Action }
  | { kind: "strip"; column: number; actions: Record<string, Action | null> };

/** Name of a slot ("SHIFT + long press"), `null` for the base slot. */
export function slotTitle(modifier: Modifier | null, gesture: Gesture): string | null {
  const parts = [
    modifier && MODIFIERS.find((m) => m.id === modifier)?.label,
    gesture !== "press" && GESTURES.find((g) => g.id === gesture)?.label.toLowerCase(),
  ].filter(Boolean);
  return parts.length ? parts.join(" + ") : null;
}

export const slotOf = (layer: Layer, key: string): Record<string, Action> =>
  key === "" ? layer.bindings : (layer.slots?.[key] ?? {});

/** Every possible slot, from the base one to ALT + double press. */
export const ALL_SLOTS: { modifier: Modifier | null; gesture: Gesture; key: string }[] = [null, ...MODIFIERS.map((m) => m.id)].flatMap(
  (modifier) => GESTURES.map((g) => ({ modifier, gesture: g.id, key: slotKey(modifier, g.id) })),
);
