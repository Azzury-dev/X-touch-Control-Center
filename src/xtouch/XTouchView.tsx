// Rendering of the X-Touch: live state (motors, LEDs, LCDs, ...) plus the bindings,
// with every control acting as a drop target.
import { createContext, useContext, useEffect, useRef, useState, type CSSProperties } from "react";
import { useDroppable } from "@dnd-kit/core";
import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Circle,
  FastForward,
  Play,
  Rewind,
  Square,
  type LucideIcon,
} from "lucide-react";
import type { Action, SurfaceSnapshot } from "../lib/api";
import { accepts, describeAction, type LabelCtx } from "../lib/actions";
import { LCD_COLORS, lcdStyle } from "../lib/mackie";
import {
  CONTROLS,
  dbToFader,
  FADER_MARKS,
  MASTER_X,
  RIGHT_X,
  SECTION_TITLES,
  STRIP,
  stripX,
  SURFACE_H,
  SURFACE_W,
  type ControlDef,
  type Glyph,
} from "./layout";

/** The surface's silkscreened pictograms, as SVG icons. */
const GLYPHS: Record<Glyph, LucideIcon> = {
  rewind: Rewind,
  forward: FastForward,
  stop: Square,
  play: Play,
  record: Circle,
  left: ChevronLeft,
  right: ChevronRight,
  up: ChevronUp,
  down: ChevronDown,
};

/** Makes a non-button control reachable from the keyboard (Tab, Enter, Space). */
const keyboardSelect = (select: () => void) => ({
  role: "button",
  tabIndex: 0,
  onKeyDown: (e: React.KeyboardEvent) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      select();
    }
  },
});
import "./xtouch.css";

interface SurfaceCtx {
  snapshot: SurfaceSnapshot | null;
  bindings: Record<string, Action>;
  /** Voicemeeter / OBS / profile names used in the labels. */
  labels: LabelCtx;
  /** Controls taken by a global shortcut (not editable here). */
  lockedIds: Set<string>;
  /** Bindings inherited from the base slot (shown dimmed). */
  inheritedIds: Set<string>;
  /** The modifier keys (SHIFT, ...) and the one whose slot is being edited. */
  modifierIds: Set<string>;
  activeModifier: string | null;
  /** Whether a control can be bound in the slot being edited (a fader has no long press, for instance). */
  canAssign: (def: ControlDef) => boolean;
  selected: string | null;
  onSelect: (id: string | null) => void;
  /** The control under the pointer (the editor's status bar). */
  onHover: (id: string | null) => void;
  flashing: Set<string>;
  dragAction: Action | null;
}

const Ctx = createContext<SurfaceCtx | null>(null);
const useSurfaceCtx = () => useContext(Ctx)!;

const box = (d: { x: number; y: number; w: number; h: number }): CSSProperties => ({
  left: d.x,
  top: d.y,
  width: d.w,
  height: d.h,
});

/** Shared classes and handlers: selection, drop target, physical activity. */
function useControl(def: ControlDef) {
  const s = useSurfaceCtx();
  const { setNodeRef, isOver } = useDroppable({ id: def.id, data: { def } });
  const action = s.bindings[def.id];
  const label = action ? describeAction(action, s.labels, def.column) : null;
  // Inside a layer, a control taken by a global shortcut cannot be edited.
  const global = s.lockedIds.has(def.id);
  const modifier = s.modifierIds.has(def.id);
  const inherited = s.inheritedIds.has(def.id);
  const canDrop = s.dragAction ? !global && s.canAssign(def) && accepts(def.kind, s.dragAction) : false;
  const className = [
    "xt-control",
    global && "is-global",
    inherited && "is-inherited",
    modifier && "is-modifier",
    s.activeModifier === def.id && "is-modifier-on",
    s.selected === def.id && "is-selected",
    s.dragAction && (canDrop ? "can-drop" : "no-drop"),
    isOver && canDrop && "is-over",
    s.flashing.has(def.id) && "is-flash",
  ]
    .filter(Boolean)
    .join(" ");
  const onClick = (e: React.MouseEvent) => {
    e.stopPropagation();
    s.onSelect(def.id);
  };
  const keys = keyboardSelect(() => s.onSelect(def.id));
  const hover = { onMouseEnter: () => s.onHover(def.id), onMouseLeave: () => s.onHover(null) };
  return { setNodeRef, className, onClick, hover, keys, action, label, inherited, s };
}

// --- Controls ------------------------------------------------------------------

function SurfaceButton({ def }: { def: ControlDef }) {
  const { setNodeRef, className, onClick, hover, label, s } = useControl(def);
  const led = def.tone && def.note !== undefined ? (s.snapshot?.leds[def.note] ?? 0) : 0;
  const big = def.h >= 36;
  return (
    <button
      ref={setNodeRef}
      type="button"
      {...hover}
      aria-label={`${def.name}${label?.long ? `: ${label.long}` : ""}`}
      onClick={onClick}
      style={box(def)}
      className={[
        className,
        "xt-btn",
        def.tone && `tone-${def.tone}`,
        led > 0 && "is-lit",
        led === 2 && "is-blink",
        big && "is-big",
      ]
        .filter(Boolean)
        .join(" ")}
    >
      {def.glyph ? (
        (() => {
          const Icon = GLYPHS[def.glyph];
          return <Icon className="xt-glyph" size={big ? 16 : 12} strokeWidth={2.4} fill={def.glyph === "play" || def.glyph === "record" || def.glyph === "stop" ? "currentColor" : "none"} />;
        })()
      ) : (
        <span className="xt-silk">{def.label}</span>
      )}
      {label?.short && <span className="xt-assigned">{label.short}</span>}
    </button>
  );
}

function SurfaceFader({ def, index }: { def: ControlDef; index: number }) {
  const { setNodeRef, className, onClick, hover, keys, label, inherited, s } = useControl(def);
  const value = s.snapshot?.faders[index] ?? 0;
  const touched = s.snapshot?.touched[index] ?? false;
  const capH = 30;
  const pad = 8;
  const travel = def.h - capH - pad * 2;
  const capTop = pad + (1 - value / 16383) * travel;
  const markTop = (db: number) => pad + capH / 2 + (1 - dbToFader(db)) * travel;

  return (
    <>
      <div
        ref={setNodeRef}
        {...hover}
        {...keys}
        aria-label={`${def.name}${label?.long ? `: ${label.long}` : ""}`}
        onClick={onClick}
        style={box(def)}
        className={`${className} xt-fader`}
      >
        {FADER_MARKS.map((db) => (
          <div key={db}>
            <div className="xt-fader-mark" style={{ top: markTop(db), left: 12, width: 8 }} />
            <div className="xt-fader-mark" style={{ top: markTop(db), right: 12, width: 8 }} />
            {index === 0 || index === 8 ? (
              <div className="xt-fader-mark-label" style={{ top: markTop(db) - 3 }}>
                {db > 0 ? `+${db}` : db}
              </div>
            ) : null}
          </div>
        ))}
        <div className="xt-fader-slot" />
        <div className={`xt-fader-cap ${touched ? "is-touched" : ""}`} style={{ top: capTop }} />
      </div>
      <div
        className={`xt-chip ${label?.short ? "" : "is-empty"} ${inherited ? "is-inherited" : ""}`}
        style={{ left: def.x - 10, top: STRIP.faderChipY, width: def.w + 20 }}
      >
        {label?.short ?? ""}
      </div>
    </>
  );
}

const RING_DOTS = Array.from({ length: 11 }, (_, i) => {
  const angle = ((-135 + i * 27) * Math.PI) / 180;
  return { x: 32 + 27 * Math.sin(angle), y: 32 - 27 * Math.cos(angle) };
});

/** Which LEDs of a ring are lit, from its Mackie value (mode and position). */
function ringLeds(value: number): boolean[] {
  const position = value & 0x0f;
  const mode = (value >> 4) & 0x03;
  if (position === 0) return RING_DOTS.map(() => false);
  const p = Math.min(position, 11) - 1;
  const center = 5;
  return RING_DOTS.map((_, i) => {
    switch (mode) {
      case 0:
        return i === p;
      case 1:
        return i >= Math.min(p, center) && i <= Math.max(p, center);
      case 2:
        return i <= p;
      default:
        return Math.abs(i - center) <= p;
    }
  });
}

function SurfaceVPot({ rotation, push, index }: { rotation: ControlDef; push: ControlDef; index: number }) {
  const rot = useControl(rotation);
  const psh = useControl(push);
  const ring = rot.s.snapshot?.rings[index] ?? 0;
  const lit = ringLeds(ring);
  const chip = [rot.label?.short, psh.label?.short].filter(Boolean).join(" · ");
  const chipInherited = (!rot.label?.short || rot.inherited) && (!psh.label?.short || psh.inherited);
  return (
    <>
      <div
        ref={rot.setNodeRef}
        {...rot.hover}
        {...rot.keys}
        aria-label={`${rotation.name}${rot.label?.long ? `: ${rot.label.long}` : ""}`}
        onClick={rot.onClick}
        style={box(rotation)}
        className={`${rot.className} xt-vpot`}
      >
        {RING_DOTS.map((d, i) => (
          <span key={i} className={`xt-ring-dot ${lit[i] ? "is-on" : ""}`} style={{ left: d.x, top: d.y }} />
        ))}
        <span
          className={`xt-ring-dot ${ring & 0x40 ? "is-on" : ""}`}
          style={{ left: 32, top: 62, width: 4, height: 4 }}
        />
      </div>
      <div
        ref={psh.setNodeRef}
        {...psh.hover}
        {...psh.keys}
        aria-label={`${push.name}${psh.label?.long ? `: ${psh.label.long}` : ""}`}
        onClick={psh.onClick}
        style={box(push)}
        className={`${psh.className} xt-knob ${psh.action ? "is-assigned" : ""}`}
      />
      <div
        className={`xt-chip ${chip ? "" : "is-empty"} ${chip && chipInherited ? "is-inherited" : ""}`}
        style={{ left: stripX(index) + 3, top: STRIP.chipY, width: 72 }}
      >
        {chip}
      </div>
    </>
  );
}

function SurfaceJog({ def }: { def: ControlDef }) {
  const { setNodeRef, className, onClick, hover, keys, label, inherited } = useControl(def);
  return (
    <>
      <div
        ref={setNodeRef}
        {...hover}
        {...keys}
        aria-label={`${def.name}${label?.long ? `: ${label.long}` : ""}`}
        onClick={onClick}
        style={box(def)}
        className={`${className} xt-jog`}
      />
      {label?.short && (
        <div className={`xt-chip ${inherited ? "is-inherited" : ""}`} style={{ left: def.x + 42, top: def.y + def.h + 4, width: def.w - 84 }}>
          {label.short}
        </div>
      )}
    </>
  );
}

// --- Displays ------------------------------------------------------------------

function Lcd({ index }: { index: number }) {
  const s = useSurfaceCtx();
  const top = s.snapshot?.lcd[0].slice(index * 7, index * 7 + 7) ?? "";
  const bottom = s.snapshot?.lcd[1].slice(index * 7, index * 7 + 7) ?? "";
  const color = LCD_COLORS[s.snapshot?.lcdColors[index] ?? 7] ?? LCD_COLORS[7];
  return (
    <div
      className="xt-lcd"
      style={{ left: stripX(index) + 5, top: STRIP.lcdY, width: 68, height: STRIP.lcdH, ...lcdStyle(color) }}
      onClick={(e) => {
        e.stopPropagation();
        s.onSelect(`fader.${index + 1}`);
      }}
      onMouseEnter={() => s.onHover(`lcd.${index + 1}`)}
      onMouseLeave={() => s.onHover(null)}
      {...keyboardSelect(() => s.onSelect(`fader.${index + 1}`))}
      aria-label={`Display ${index + 1}`}
    >
      {top}
      {"\n"}
      {bottom}
    </div>
  );
}

function Meter({ index }: { index: number }) {
  const s = useSurfaceCtx();
  const level = s.snapshot?.meters[index] ?? 0;
  const lit = Math.round((level * 8) / 12);
  return (
    <div className="absolute" style={{ left: stripX(index) + 58, top: STRIP.meterY, width: 12, height: STRIP.meterH }}>
      {Array.from({ length: 8 }, (_, seg) => {
        const color = seg === 7 ? "red" : seg >= 5 ? "yellow" : "green";
        return (
          <div
            key={seg}
            className={`xt-meter-seg ${color} ${seg < lit ? "is-on" : ""}`}
            style={{ top: (7 - seg) * 17 + 2 }}
          />
        );
      })}
    </div>
  );
}

/** Splits "12.3" into digits, each knowing whether its dot is lit. */
function parseDigits(text: string, width: number) {
  const digits: { c: string; dot: boolean }[] = [];
  for (const c of text) {
    const last = digits[digits.length - 1];
    if (c === "." && last && !last.dot) last.dot = true;
    else digits.push({ c: c === "." ? " " : c, dot: c === "." });
  }
  return Array.from({ length: width }, (_, i) => digits[i] ?? { c: " ", dot: false });
}

function SevenSegment() {
  const s = useSurfaceCtx();
  const assignment = parseDigits(s.snapshot?.assignment ?? "", 2);
  const timecode = parseDigits(s.snapshot?.timecode ?? "", 10);
  const groups = [assignment, timecode.slice(0, 3), timecode.slice(3, 5), timecode.slice(5, 7), timecode.slice(7)];
  const leds = s.snapshot?.leds ?? [];
  return (
    <>
      <div className="xt-7seg" style={{ left: RIGHT_X + 52, top: 18, width: 294, height: 52 }}>
        {groups.map((group, g) => (
          <div key={g} className="xt-7seg-group" style={g === 1 ? { marginLeft: 6 } : undefined}>
            {group.map((d, i) => (
              <div key={i} className="xt-digit">
                <span className="xt-digit-ghost">8</span>
                <span className="xt-digit-value">{d.c === " " ? "" : d.c}</span>
                <span className={`xt-digit-dot ${d.dot ? "is-on" : ""}`} />
              </div>
            ))}
          </div>
        ))}
      </div>
      <div className="xt-indicator" style={{ left: RIGHT_X + 354, top: 12 }}>
        <i className={leds[0x71] ? "is-on" : ""} />
        SMPTE
      </div>
      <div className="xt-indicator" style={{ left: RIGHT_X + 354, top: 22 }}>
        <i className={leds[0x72] ? "is-on" : ""} />
        BEATS
      </div>
      <div className="xt-indicator" style={{ left: RIGHT_X, top: 14 }}>
        <i className={leds[0x73] ? "is-on" : ""} />
        RUDE SOLO
      </div>
    </>
  );
}

// --- Whole view ----------------------------------------------------------------

export interface XTouchViewProps {
  snapshot: SurfaceSnapshot | null;
  bindings: Record<string, Action>;
  labels: LabelCtx;
  lockedIds: Set<string>;
  inheritedIds: Set<string>;
  modifierIds: Set<string>;
  activeModifier: string | null;
  canAssign: (def: ControlDef) => boolean;
  selected: string | null;
  onSelect: (id: string | null) => void;
  onHover: (id: string | null) => void;
  flashing: Set<string>;
  dragAction: Action | null;
  tilt: boolean;
}

const VPOTS = Array.from({ length: 8 }, (_, i) => ({
  index: i,
  rotation: CONTROLS.find((c) => c.id === `vpot.${i + 1}`)!,
  push: CONTROLS.find((c) => c.id === `vpot_push.${i + 1}`)!,
}));
const FADERS = CONTROLS.filter((c) => c.kind === "fader");
const BUTTONS = CONTROLS.filter((c) => c.kind === "button");
const JOG = CONTROLS.find((c) => c.kind === "jog")!;

export function XTouchView(props: XTouchViewProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [scale, setScale] = useState(0.8);

  // Scale to fit the space available.
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      setScale(Math.max(0.3, Math.min(width / (SURFACE_W + 40), height / (SURFACE_H + 60))));
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const { tilt, onSelect } = props;
  return (
    <Ctx.Provider value={props}>
      <div ref={containerRef} className="xt-stage flex h-full w-full items-center justify-center overflow-hidden" onClick={() => onSelect(null)}>
        <div style={{ width: SURFACE_W * scale, height: SURFACE_H * scale }}>
          <div style={{ width: SURFACE_W, height: SURFACE_H, transform: `scale(${scale})`, transformOrigin: "0 0", perspective: 2400 }}>
            <div
              className="xt-plane relative"
              style={{ width: SURFACE_W, height: SURFACE_H, transform: tilt ? "rotateX(18deg)" : "none" }}
            >
              <div className="xt-chassis" />
              <div className="xt-panel" style={{ left: 14, top: 10, width: MASTER_X + 78 - 14, height: SURFACE_H - 20 }} />
              <div className="xt-panel" style={{ left: RIGHT_X - 12, top: 6, width: SURFACE_W - RIGHT_X, height: SURFACE_H - 12 }} />
              {Array.from({ length: 8 }, (_, i) => (
                <div key={i} className="xt-divider" style={{ left: stripX(i + 1) - 1, top: 18, height: SURFACE_H - 40 }} />
              ))}
              {SECTION_TITLES.map((t) => (
                <div key={t.text} className="xt-title" style={{ left: t.x, top: t.y }}>
                  {t.text}
                </div>
              ))}
              <div className="xt-brand" style={{ left: RIGHT_X + 4, top: 640 }}>
                X-TOUCH
              </div>

              {Array.from({ length: 8 }, (_, i) => (
                <Lcd key={i} index={i} />
              ))}
              {Array.from({ length: 8 }, (_, i) => (
                <Meter key={i} index={i} />
              ))}
              <SevenSegment />

              {VPOTS.map((v) => (
                <SurfaceVPot key={v.index} {...v} />
              ))}
              {BUTTONS.map((def) => (
                <SurfaceButton key={def.id} def={def} />
              ))}
              {FADERS.map((def, i) => (
                <SurfaceFader key={def.id} def={def} index={i} />
              ))}
              <SurfaceJog def={JOG} />
            </div>
          </div>
        </div>
      </div>
    </Ctx.Provider>
  );
}
