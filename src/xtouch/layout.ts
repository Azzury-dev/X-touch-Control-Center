// Geometry of the X-Touch (logical units, scaled when drawn).
// The ids are the same as `config::ControlId` on the Rust side.
import type { ControlKind } from "../lib/actions";

export const SURFACE_W = 1180;
export const SURFACE_H = 740;

export type LedTone = "red" | "yellow" | "green" | "amber";

/** A silkscreened pictogram (drawn as an SVG icon). */
export type Glyph = "rewind" | "forward" | "stop" | "play" | "record" | "left" | "right" | "up" | "down";

export interface ControlDef {
  id: string;
  kind: ControlKind;
  /** Human-readable name ("MUTE 3", "Master fader", ...). */
  name: string;
  /** The silkscreen text on the hardware. */
  label: string;
  x: number;
  y: number;
  w: number;
  h: number;
  /** Mackie note (buttons): also used to read the LED's state. */
  note?: number;
  /** LED color; absent means the button has no LED. */
  tone?: LedTone;
  /** Channel (0-7) for the controls of a strip. */
  column?: number;
  /** A pictogram instead of the silkscreen text. */
  glyph?: Glyph;
}

const STRIP_X0 = 26;
const STRIP_W = 78;
export const stripX = (i: number) => STRIP_X0 + i * STRIP_W;
export const MASTER_X = stripX(8) + 6;
export const RIGHT_X = 760;

/** Vertical measurements of a channel strip. */
export const STRIP = {
  vpotY: 18,
  vpotSize: 64,
  knobSize: 30,
  chipY: 87,
  lcdY: 108,
  lcdH: 46,
  buttonY: [166, 202, 238, 274],
  buttonW: 46,
  buttonH: 28,
  meterY: 166,
  meterH: 136,
  faderY: 318,
  faderH: 380,
  faderChipY: 704,
};

const ROWS: { row: string; label: string; base: number; tone: LedTone }[] = [
  { row: "rec", label: "REC", base: 0x00, tone: "red" },
  { row: "solo", label: "SOLO", base: 0x08, tone: "yellow" },
  { row: "mute", label: "MUTE", base: 0x10, tone: "red" },
  { row: "select", label: "SELECT", base: 0x18, tone: "green" },
];

const button = (
  id: string,
  name: string,
  note: number,
  x: number,
  y: number,
  w: number,
  h: number,
  tone: LedTone | undefined = "amber",
  label = name,
): ControlDef => ({ id, kind: "button", name, label, note, x, y, w, h, tone });

function buildControls(): ControlDef[] {
  const controls: ControlDef[] = [];

  // Strips 1-8
  for (let i = 0; i < 8; i++) {
    const x = stripX(i);
    const n = i + 1;
    controls.push({
      id: `vpot.${n}`,
      kind: "vpot",
      name: `V-Pot ${n} · rotation`,
      label: "",
      x: x + (STRIP_W - STRIP.vpotSize) / 2,
      y: STRIP.vpotY,
      w: STRIP.vpotSize,
      h: STRIP.vpotSize,
      column: i,
    });
    controls.push({
      id: `vpot_push.${n}`,
      kind: "vpotPush",
      name: `V-Pot ${n} · push`,
      label: "",
      note: 0x20 + i,
      x: x + (STRIP_W - STRIP.knobSize) / 2,
      y: STRIP.vpotY + (STRIP.vpotSize - STRIP.knobSize) / 2,
      w: STRIP.knobSize,
      h: STRIP.knobSize,
      column: i,
    });
    ROWS.forEach(({ row, label, base, tone }, r) =>
      controls.push({
        ...button(`btn.${row}.${n}`, `${label} ${n}`, base + i, x + 6, STRIP.buttonY[r], STRIP.buttonW, STRIP.buttonH, tone, label),
        column: i,
      }),
    );
    controls.push({
      id: `fader.${n}`,
      kind: "fader",
      name: `Fader ${n}`,
      label: "",
      x: x + 14,
      y: STRIP.faderY,
      w: 50,
      h: STRIP.faderH,
      column: i,
    });
  }
  controls.push({ id: "fader.9", kind: "fader", name: "Master fader", label: "", x: MASTER_X + 14, y: STRIP.faderY, w: 50, h: STRIP.faderH });

  // Main display: the LED-less buttons on either side
  controls.push(button("btn.name_value", "NAME/VALUE", 0x34, RIGHT_X, 32, 44, 26, undefined, "NAME VALUE"));
  controls.push(button("btn.smpte_beats", "SMPTE/BEATS", 0x35, RIGHT_X + 354, 32, 44, 26, undefined, "SMPTE BEATS"));

  // Encoder assign
  (
    [
      ["btn.track", "TRACK", 0x28],
      ["btn.pan", "PAN/SURR", 0x2a],
      ["btn.eq", "EQ", 0x2c],
      ["btn.send", "SEND", 0x29],
      ["btn.plugin", "PLUG-IN", 0x2b],
      ["btn.inst", "INST", 0x2d],
    ] as const
  ).forEach(([id, name, note], k) => controls.push(button(id, name, note, RIGHT_X + k * 68, 92, 58, 24)));

  // Function F1-F8 and the row below it
  for (let k = 0; k < 8; k++) {
    controls.push(button(`fkey.${k + 1}`, `F${k + 1}`, 0x36 + k, RIGHT_X + k * 50, 136, 44, 26));
  }
  (
    [
      ["btn.midi_tracks", "MIDI TRACKS", 0x3e],
      ["btn.inputs", "INPUTS", 0x3f],
      ["btn.audio_tracks", "AUDIO TRACKS", 0x40],
      ["btn.audio_inst", "AUDIO INST", 0x41],
      ["btn.aux", "AUX", 0x42],
      ["btn.buses", "BUSES", 0x43],
      ["btn.outputs", "OUTPUTS", 0x44],
      ["btn.user", "USER", 0x45],
    ] as const
  ).forEach(([id, name, note], k) => controls.push(button(id, name, note, RIGHT_X + k * 50, 170, 44, 26)));

  // Modify / Automation / Utility (two-row grids)
  const grid = (x0: number, cols: number, items: (readonly [string, string, number])[]) =>
    items.forEach(([id, name, note], k) =>
      controls.push(button(id, name, note, x0 + (k % cols) * 50, 218 + Math.floor(k / cols) * 30, 44, 24)),
    );
  grid(RIGHT_X, 2, [
    ["btn.shift", "SHIFT", 0x46],
    ["btn.option", "OPTION", 0x47],
    ["btn.control", "CONTROL", 0x48],
    ["btn.alt", "ALT", 0x49],
  ]);
  grid(RIGHT_X + 120, 3, [
    ["btn.read", "READ/OFF", 0x4a],
    ["btn.write", "WRITE", 0x4b],
    ["btn.trim", "TRIM", 0x4c],
    ["btn.touch", "TOUCH", 0x4d],
    ["btn.latch", "LATCH", 0x4e],
    ["btn.group", "GROUP", 0x4f],
  ]);
  grid(RIGHT_X + 290, 2, [
    ["btn.save", "SAVE", 0x50],
    ["btn.undo", "UNDO", 0x51],
    ["btn.cancel", "CANCEL", 0x52],
    ["btn.enter", "ENTER", 0x53],
  ]);

  // Transport
  (
    [
      ["btn.marker", "MARKER", 0x54],
      ["btn.nudge", "NUDGE", 0x55],
      ["btn.cycle", "CYCLE", 0x56],
      ["btn.drop", "DROP", 0x57],
      ["btn.replace", "REPLACE", 0x58],
      ["btn.click", "CLICK", 0x59],
      ["btn.global_solo", "SOLO", 0x5a],
    ] as const
  ).forEach(([id, name, note], k) => controls.push(button(id, name, note, RIGHT_X + k * 57, 294, 51, 24)));
  (
    [
      ["transport.rew", "REW", "rewind", 0x5b, "amber"],
      ["transport.ff", "FF", "forward", 0x5c, "amber"],
      ["transport.stop", "STOP", "stop", 0x5d, "amber"],
      ["transport.play", "PLAY", "play", 0x5e, "green"],
      ["transport.rec", "REC", "record", 0x5f, "red"],
    ] as const
  ).forEach(([id, name, glyph, note, tone], k) =>
    controls.push({ ...button(id, name, note, RIGHT_X + k * 80, 330, 70, 36, tone, ""), glyph }),
  );

  // Navigation
  controls.push({ ...button("btn.bank_left", "BANK left", 0x2e, RIGHT_X, 392, 46, 26, "amber", ""), glyph: "left" });
  controls.push({ ...button("btn.bank_right", "BANK right", 0x2f, RIGHT_X + 52, 392, 46, 26, "amber", ""), glyph: "right" });
  controls.push({ ...button("btn.channel_left", "CHANNEL left", 0x30, RIGHT_X, 440, 46, 26, "amber", ""), glyph: "left" });
  controls.push({ ...button("btn.channel_right", "CHANNEL right", 0x31, RIGHT_X + 52, 440, 46, 26, "amber", ""), glyph: "right" });
  controls.push(button("btn.flip", "FLIP", 0x32, RIGHT_X, 488, 46, 26));
  controls.push(button("btn.global_view", "GLOBAL VIEW", 0x33, RIGHT_X + 52, 488, 46, 26, "amber", "GLOBAL"));

  const cx = RIGHT_X + 250;
  const cy = 436;
  controls.push({ ...button("btn.up", "Cursor up", 0x60, cx - 22, cy - 44, 44, 28, "amber", ""), glyph: "up" });
  controls.push({ ...button("btn.left", "Cursor left", 0x62, cx - 74, cy - 14, 44, 28, "amber", ""), glyph: "left" });
  controls.push(button("btn.zoom", "ZOOM", 0x64, cx - 22, cy - 14, 44, 28));
  controls.push({ ...button("btn.right", "Cursor right", 0x63, cx + 30, cy - 14, 44, 28, "amber", ""), glyph: "right" });
  controls.push({ ...button("btn.down", "Cursor down", 0x61, cx - 22, cy + 16, 44, 28, "amber", ""), glyph: "down" });
  controls.push(button("btn.scrub", "SCRUB", 0x65, RIGHT_X + 344, cy - 14, 52, 28));

  controls.push({ id: "jog", kind: "jog", name: "Jog wheel", label: "", x: cx - 92, y: 518, w: 184, h: 184 });

  return controls;
}

export const CONTROLS = buildControls();
export const CONTROL_BY_ID = new Map(CONTROLS.map((c) => [c.id, c]));

/** Silkscreened section titles. */
export const SECTION_TITLES: { text: string; x: number; y: number }[] = [
  { text: "Encoder assign", x: RIGHT_X, y: 82 },
  { text: "Function", x: RIGHT_X, y: 126 },
  { text: "Modify", x: RIGHT_X, y: 208 },
  { text: "Automation", x: RIGHT_X + 120, y: 208 },
  { text: "Utility", x: RIGHT_X + 290, y: 208 },
  { text: "Transport", x: RIGHT_X, y: 284 },
  { text: "Fader bank", x: RIGHT_X, y: 382 },
  { text: "Channel", x: RIGHT_X, y: 430 },
  { text: "Main", x: MASTER_X + 26, y: STRIP.faderY - 12 },
];

/** Fader position (0-1) for a gain in dB: the same curve as `profiles::scale`. */
export const dbToFader = (db: number) =>
  db >= 0 ? 0.75 + (Math.min(db, 12) / 12) * 0.25 : 0.75 * (1 - Math.sqrt(Math.min(1, db / -60)));

/** Tick marks printed next to the faders. */
export const FADER_MARKS = [10, 5, 0, -5, -10, -20, -30, -40, -60];
