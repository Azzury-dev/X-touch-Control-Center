// Mackie Control constants on the UI side (mirror of src-tauri/src/mackie/ids.rs).
import type { LcdColor, RingMode } from "./api";

export const FADER_MAX = 16383;
export const METER_MAX = 12;
export const RING_POSITIONS = 11;
export const LCD_STRIP_WIDTH = 7;
export const LCD_LINE_LEN = 56;

export const STRIPS = Array.from({ length: 8 }, (_, i) => i);

export const FADERS = Array.from({ length: 9 }, (_, i) => ({
  index: i,
  label: i === 8 ? "Master" : `Fader ${i + 1}`,
}));

export const TIMECODE_DIGITS = 10;

export interface LedButton {
  label: string;
  note: number;
}

export interface LedSection {
  title: string;
  /** Color of the lit LED in the UI. */
  tone: "red" | "yellow" | "green" | "amber";
  buttons: LedButton[];
}

const strip = (base: number) => STRIPS.map((i) => ({ label: String(i + 1), note: base + i }));
const named = (entries: [string, number][]) => entries.map(([label, note]) => ({ label, note }));

/** Every X-Touch button that has an LED, grouped as on the hardware (Mackie notes). */
export const LED_SECTIONS: LedSection[] = [
  { title: "REC", tone: "red", buttons: strip(0x00) },
  { title: "SOLO", tone: "yellow", buttons: strip(0x08) },
  { title: "MUTE", tone: "red", buttons: strip(0x10) },
  { title: "SELECT", tone: "green", buttons: strip(0x18) },
  {
    title: "Encoder assign",
    tone: "amber",
    buttons: named([["TRACK", 0x28], ["PAN/SURR", 0x2a], ["EQ", 0x2c], ["SEND", 0x29], ["PLUG-IN", 0x2b], ["INST", 0x2d]]),
  },
  // NAME/VALUE (0x34) and SMPTE/BEATS (0x35) have no LED: their state goes through
  // these indicators.
  {
    title: "Indicators",
    tone: "red",
    buttons: named([["SMPTE", 0x71], ["BEATS", 0x72], ["RUDE SOLO", 0x73]]),
  },
  { title: "Function", tone: "amber", buttons: STRIPS.map((i) => ({ label: `F${i + 1}`, note: 0x36 + i })) },
  {
    title: "Below Function",
    tone: "amber",
    buttons: named([
      ["MIDI TRACKS", 0x3e], ["INPUTS", 0x3f], ["AUDIO TRACKS", 0x40], ["AUDIO INST", 0x41],
      ["AUX", 0x42], ["BUSES", 0x43], ["OUTPUTS", 0x44], ["USER", 0x45],
    ]),
  },
  { title: "Modify", tone: "amber", buttons: named([["SHIFT", 0x46], ["OPTION", 0x47], ["CONTROL", 0x48], ["ALT", 0x49]]) },
  {
    title: "Automation",
    tone: "amber",
    buttons: named([["READ/OFF", 0x4a], ["WRITE", 0x4b], ["TRIM", 0x4c], ["TOUCH", 0x4d], ["LATCH", 0x4e], ["GROUP", 0x4f]]),
  },
  { title: "Utility", tone: "amber", buttons: named([["SAVE", 0x50], ["UNDO", 0x51], ["CANCEL", 0x52], ["ENTER", 0x53]]) },
  {
    title: "Transport",
    tone: "green",
    buttons: named([
      ["MARKER", 0x54], ["NUDGE", 0x55], ["CYCLE", 0x56], ["DROP", 0x57], ["REPLACE", 0x58], ["CLICK", 0x59],
      ["SOLO", 0x5a], ["REW", 0x5b], ["FF", 0x5c], ["STOP", 0x5d], ["PLAY", 0x5e], ["REC", 0x5f],
    ]),
  },
  {
    title: "Navigation",
    tone: "amber",
    buttons: named([
      ["BANK left", 0x2e], ["BANK right", 0x2f], ["CHANNEL left", 0x30], ["CHANNEL right", 0x31], ["FLIP", 0x32],
      ["GLOBAL VIEW", 0x33], ["Up", 0x60], ["Down", 0x61], ["Left", 0x62], ["Right", 0x63], ["ZOOM", 0x64], ["SCRUB", 0x65],
    ]),
  },
];

export const RING_MODES: { id: RingMode; label: string }[] = [
  { id: "dot", label: "Dot (pan)" },
  { id: "boostCut", label: "Boost / Cut" },
  { id: "wrap", label: "Bar (volume)" },
  { id: "spread", label: "Spread" },
];

export interface LcdColorDef {
  id: LcdColor;
  name: string;
  /** Swatch in the color picker. */
  css: string;
  /** Rendering of a backlit LCD: gradient, text, glow. */
  top: string;
  bottom: string;
  text: string;
  glow: string;
}

/** LCD colors, in the order of the Behringer codes 0-7 (`LcdColor` on the Rust side). */
export const LCD_COLORS: LcdColorDef[] = [
  { id: "black", name: "Off", css: "#27272a", top: "#17191d", bottom: "#0d0e11", text: "#52525b", glow: "transparent" },
  { id: "red", name: "Red", css: "#ef4444", top: "#ffd0cb", bottom: "#f26a62", text: "#2a0705", glow: "rgba(255,90,80,.35)" },
  { id: "green", name: "Green", css: "#22c55e", top: "#d0f8d8", bottom: "#5bd677", text: "#062a10", glow: "rgba(80,220,120,.3)" },
  { id: "yellow", name: "Yellow", css: "#eab308", top: "#fff7c7", bottom: "#f3d74a", text: "#2b2200", glow: "rgba(250,215,60,.3)" },
  { id: "blue", name: "Blue", css: "#3b82f6", top: "#cfe0ff", bottom: "#5f8ff2", text: "#06142e", glow: "rgba(90,140,255,.35)" },
  { id: "magenta", name: "Magenta", css: "#d946ef", top: "#f8d2ff", bottom: "#d86ae9", text: "#2a0630", glow: "rgba(220,100,240,.35)" },
  { id: "cyan", name: "Cyan", css: "#06b6d4", top: "#cff9ff", bottom: "#4fd3ea", text: "#032a31", glow: "rgba(70,210,235,.3)" },
  { id: "white", name: "White", css: "#f4f4f5", top: "#e3f1ff", bottom: "#b7d7f4", text: "#0b1d33", glow: "rgba(150,200,255,.22)" },
];

export const lcdColorById = (id: LcdColor | undefined) => LCD_COLORS.find((c) => c.id === id) ?? LCD_COLORS[7];

/** Style of a backlit LCD in that color. */
export const lcdStyle = (color: LcdColorDef) => ({
  background: `linear-gradient(180deg, ${color.top} 0%, ${color.bottom} 100%)`,
  color: color.text,
  boxShadow: `inset 0 0 10px rgba(0, 0, 0, 0.3), 0 0 0 2px #0a0b0d, 0 0 16px ${color.glow}`,
});

/** "90 5E 7F" or "0x90,0x5e,0x7f" to raw bytes. */
export function parseHex(text: string): { bytes: number[] } | { error: string } {
  const tokens = text.split(/[\s,;]+/).filter(Boolean);
  if (tokens.length === 0) return { error: "Empty message" };
  const bytes: number[] = [];
  for (const token of tokens) {
    const digits = token.replace(/^0x/i, "");
    if (!/^[0-9a-f]{1,2}$/i.test(digits)) return { error: `Invalid byte: "${token}"` };
    bytes.push(parseInt(digits, 16));
  }
  if (bytes[0] < 0x80) return { error: "The first byte must be a status byte (80 or more)" };
  return { bytes };
}
