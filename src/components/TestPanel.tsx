// Test messages sent to the X-Touch (LEDs, motors, LCDs, rings, meters, raw MIDI).
import { useEffect, useRef, useState } from "react";
import { sendTest, type LcdLine, type LedState, type RingMode } from "../lib/api";
import {
  FADER_MAX,
  FADERS,
  LCD_COLORS,
  LCD_LINE_LEN,
  LCD_STRIP_WIDTH,
  LED_SECTIONS,
  METER_MAX,
  parseHex,
  RING_MODES,
  RING_POSITIONS,
  STRIPS,
  TIMECODE_DIGITS,
} from "../lib/mackie";
import { Button, Card, Field, Range, Segmented, Select, TextInput } from "./ui";

const LINES: { id: LcdLine; label: string }[] = [
  { id: "top", label: "Top" },
  { id: "bottom", label: "Bottom" },
];

export function TestPanel({ connected }: { connected: boolean }) {
  return (
    <fieldset disabled={!connected} className="grid min-w-0 gap-4 transition-opacity disabled:opacity-40 xl:grid-cols-2">
      <LedCard />
      <NoteScannerCard />
      <FaderCard />
      <DisplayCard />
      <LcdCard />
      <VPotCard />
      <MeterCard />
      <LcdColorsCard />
      <RawCard />
    </fieldset>
  );
}

function FaderCard() {
  const [index, setIndex] = useState(0);
  const [value, setValue] = useState(0);

  const move = (v: number) => {
    setValue(v);
    sendTest({ type: "fader", index, value: v });
  };

  return (
    <Card title="Fader motor" hint="14-bit Pitch Bend. Ignored while the fader is touched.">
      <div className="flex items-end gap-4">
        <Field label="Fader">
          <Select value={index} onChange={(e) => setIndex(Number(e.target.value))}>
            {FADERS.map((f) => (
              <option key={f.index} value={f.index}>
                {f.label}
              </option>
            ))}
          </Select>
        </Field>
        <Field label={`Position ${value}, i.e. ${Math.round((value / FADER_MAX) * 100)} %`} className="flex-1">
          <Range min={0} max={FADER_MAX} value={value} onChange={move} />
        </Field>
      </div>
      <div className="mt-4 flex flex-wrap gap-2">
        <Button onClick={() => move(0)}>Bottom</Button>
        <Button onClick={() => move(Math.round(FADER_MAX * 0.75))}>75 %</Button>
        <Button onClick={() => move(FADER_MAX)}>Top</Button>
        <Button onClick={() => FADERS.forEach((f) => sendTest({ type: "fader", index: f.index, value }))}>
          All 9 to this position
        </Button>
      </div>
    </Card>
  );
}

const NEXT_STATE: Record<LedState, LedState> = { off: "on", on: "blink", blink: "off" };
const ALL_LED_NOTES = LED_SECTIONS.flatMap((s) => s.buttons.map((b) => b.note));

function LedCard() {
  // State shown in the UI: what we sent, not something read back from the surface.
  const [states, setStates] = useState<Record<number, LedState>>({});
  const [chasing, setChasing] = useState(false);
  const timers = useRef<number[]>([]);

  useEffect(() => () => timers.current.forEach((t) => window.clearTimeout(t)), []);

  const setLed = (note: number, state: LedState) => {
    setStates((s) => ({ ...s, [note]: state }));
    sendTest({ type: "led", note, state });
  };

  const setAll = (state: LedState) => {
    sendTest({ type: "allLeds", state });
    setStates(state === "off" ? {} : Object.fromEntries(ALL_LED_NOTES.map((n) => [n, state])));
  };

  const chase = () => {
    setAll("off");
    setChasing(true);
    const step = 30;
    ALL_LED_NOTES.forEach((note, i) => {
      timers.current.push(window.setTimeout(() => setLed(note, "on"), i * step));
      timers.current.push(window.setTimeout(() => setLed(note, "off"), i * step + 180));
    });
    timers.current.push(window.setTimeout(() => setChasing(false), ALL_LED_NOTES.length * step + 200));
  };

  return (
    <Card
      title="Button LEDs"
      hint="Click to cycle lit, blinking, off. A Note On on the button's note: 7F lit, 01 blinking, 00 off."
      className="xl:col-span-2"
    >
      <div className="mb-4 flex flex-wrap gap-2">
        <Button onClick={() => setAll("on")}>All on</Button>
        <Button onClick={() => setAll("blink")}>All blinking</Button>
        <Button onClick={() => setAll("off")}>All off</Button>
        <Button onClick={chase} disabled={chasing}>
          {chasing ? "Chasing..." : "Chase"}
        </Button>
      </div>
      <div className="space-y-4">
        {LED_SECTIONS.map((section) => (
          <div key={section.title} className="flex items-start gap-4">
            <span className="flex h-11 w-32 shrink-0 items-center text-sm text-ink-muted">{section.title}</span>
            <div className="flex flex-wrap gap-2">
              {section.buttons.map((b) => {
                const state = states[b.note] ?? "off";
                return (
                  <button
                    key={b.note}
                    type="button"
                    title={`Note 0x${b.note.toString(16).toUpperCase().padStart(2, "0")}`}
                    onClick={() => setLed(b.note, NEXT_STATE[state])}
                    aria-label={`${section.title} ${b.label}: ${state === "off" ? "off" : state === "on" ? "lit" : "blinking"}`}
                    className={`h-11 min-w-11 rounded-lg border px-3 text-xs font-semibold transition-colors ${
                      state === "off"
                        ? "border-line-strong text-ink hover:bg-white/6"
                        : "border-accent bg-accent text-bg"
                    } ${state === "blink" ? "animate-pulse" : ""}`}
                  >
                    {b.label}
                  </button>
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </Card>
  );
}

const hex2 = (n: number) => n.toString(16).toUpperCase().padStart(2, "0");
const LED_NAMES = new Map(
  LED_SECTIONS.flatMap((s) => s.buttons.map((b) => [b.note, `${s.title} · ${b.label}`] as const)),
);

/** Lights one note at a time (00-7F) and shows its number on the assignment display. */
function NoteScannerCard() {
  const [note, setNote] = useState<number | null>(null);
  const [auto, setAuto] = useState(false);
  const current = useRef<number | null>(null);

  const show = (n: number) => {
    if (current.current !== null && current.current !== n) {
      sendTest({ type: "led", note: current.current, state: "off" });
    }
    sendTest({ type: "led", note: n, state: "on" });
    sendTest({ type: "assignment", text: hex2(n) });
    current.current = n;
    setNote(n);
  };
  const step = (delta: number) => show(((current.current ?? 0x33) + delta + 128) % 128);

  // `step` only reads the `current` ref, so the interval never sees a stale value.
  useEffect(() => {
    if (!auto) return;
    const id = window.setInterval(() => step(1), 400);
    return () => window.clearInterval(id);
  }, [auto]);

  const stop = () => {
    setAuto(false);
    if (current.current !== null) sendTest({ type: "led", note: current.current, state: "off" });
    sendTest({ type: "assignment", text: "" });
    current.current = null;
    setNote(null);
  };

  return (
    <Card
      title="Note scanner"
      hint="Lights one note at a time and shows its number (hex) on the assignment display, to find out which note drives which LED."
    >
      <div className="flex items-center gap-2">
        <Button onClick={() => step(-1)}>◀</Button>
        <div className="w-48 text-center">
          <div className="font-mono text-2xl leading-8">{note === null ? "--" : `0x${hex2(note)}`}</div>
          <div className="truncate text-xs text-ink-muted">
            {note === null ? "stopped" : (LED_NAMES.get(note) ?? "no known button")}
          </div>
        </div>
        <Button onClick={() => step(1)}>▶</Button>
      </div>
      <div className="mt-4 flex gap-2">
        <Button variant={auto ? "primary" : "ghost"} onClick={() => setAuto((a) => !a)}>
          {auto ? "Pause" : "Auto scan"}
        </Button>
        <Button onClick={stop}>Stop</Button>
      </div>
    </Card>
  );
}

/** How many digits the text takes (a "." attaches to the previous digit), as on the Rust side. */
function toDigits(text: string, width: number) {
  const digits: { c: string; dot: boolean }[] = [];
  for (const c of text) {
    const last = digits[digits.length - 1];
    if (c === "." && last && !last.dot) last.dot = true;
    else digits.push({ c: c === "." ? " " : c.toUpperCase(), dot: c === "." });
  }
  return { count: digits.length, digits: Array.from({ length: width }, (_, i) => digits[i] ?? { c: " ", dot: false }) };
}

function SevenSegmentPreview({ text, width, groups }: { text: string; width: number; groups: number[] }) {
  const { digits } = toDigits(text, width);
  let start = 0;
  return (
    <div className="flex gap-2">
      {groups.map((size) => {
        const group = digits.slice(start, (start += size));
        return (
          <div key={start} className="flex rounded border border-line px-1">
            {group.map((d, i) => (
              <span key={i} className="w-4 text-center font-mono text-lg leading-8">
                {d.c === " " ? " " : d.c}
                <span className={d.dot ? "text-ink" : "text-transparent"}>.</span>
              </span>
            ))}
          </div>
        );
      })}
    </div>
  );
}

function DisplayCard() {
  const [assignment, setAssignment] = useState("XT");
  const [timecode, setTimecode] = useState("HELLO");
  const [clock, setClock] = useState(false);

  // A live clock (HH.MM.SS.mmm): only the digits that change are sent to the surface.
  useEffect(() => {
    if (!clock) return;
    const pad = (n: number, w = 2) => String(n).padStart(w, "0");
    const tick = () => {
      const d = new Date();
      const text = ` ${pad(d.getHours())}.${pad(d.getMinutes())}.${pad(d.getSeconds())}.${pad(d.getMilliseconds(), 3)}`;
      setTimecode(text);
      sendTest({ type: "timecode", text });
    };
    tick();
    const id = window.setInterval(tick, 100);
    return () => window.clearInterval(id);
  }, [clock]);

  const write = () => {
    sendTest({ type: "assignment", text: assignment });
    sendTest({ type: "timecode", text: timecode });
  };

  const clear = () => {
    setClock(false);
    sendTest({ type: "assignment", text: "" });
    sendTest({ type: "timecode", text: "" });
  };

  return (
    <Card title="Main display" hint="Seven-segment, CC 40 to 4B. A dot lights the previous digit's point.">
      <div className="mb-4 flex flex-wrap items-center gap-4 rounded-lg border border-line px-4 py-2">
        <SevenSegmentPreview text={assignment} width={2} groups={[2]} />
        <SevenSegmentPreview text={timecode} width={TIMECODE_DIGITS} groups={[3, 2, 2, 3]} />
      </div>
      <div className="flex flex-wrap items-end gap-4">
        <Field label="Assignment">
          <TextInput
            value={assignment}
            maxLength={4}
            onChange={(e) => setAssignment(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && write()}
            className="w-20 font-mono"
          />
        </Field>
        <Field label={`Timecode (${toDigits(timecode, TIMECODE_DIGITS).count}/${TIMECODE_DIGITS})`} className="min-w-40 flex-1">
          <TextInput
            value={timecode}
            maxLength={20}
            disabled={clock}
            onChange={(e) => setTimecode(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && write()}
            className="font-mono"
          />
        </Field>
      </div>
      <div className="mt-4 flex flex-wrap gap-2">
        <Button variant="primary" onClick={write} disabled={clock}>
          Write
        </Button>
        <Button onClick={() => setClock((c) => !c)}>{clock ? "Stop the clock" : "Clock"}</Button>
        <Button onClick={clear}>Clear</Button>
      </div>
    </Card>
  );
}

function LcdCard() {
  const [target, setTarget] = useState<number | "all">(0);
  const [line, setLine] = useState<LcdLine>("top");
  const [text, setText] = useState("Hello");
  const maxLength = target === "all" ? LCD_LINE_LEN : LCD_STRIP_WIDTH;

  const write = () => {
    if (target === "all") sendTest({ type: "lcdFullLine", line, text });
    else sendTest({ type: "lcd", channel: target, line, text });
  };

  const numbering = () =>
    STRIPS.forEach((ch) => {
      sendTest({ type: "lcd", channel: ch, line: "top", text: `Ch ${ch + 1}` });
      sendTest({ type: "lcd", channel: ch, line: "bottom", text: "1234567" });
    });

  const clear = () => {
    sendTest({ type: "lcdFullLine", line: "top", text: "" });
    sendTest({ type: "lcdFullLine", line: "bottom", text: "" });
  };

  return (
    <Card title="LCD displays" hint="SysEx F0 00 00 66 14 12, 7 characters per channel, ASCII (accents stripped).">
      <div className="flex flex-wrap items-end gap-4">
        <Field label="Channel">
          <Select
            value={target}
            onChange={(e) => setTarget(e.target.value === "all" ? "all" : Number(e.target.value))}
          >
            {STRIPS.map((i) => (
              <option key={i} value={i}>
                {i + 1}
              </option>
            ))}
            <option value="all">Whole line</option>
          </Select>
        </Field>
        <Field label="Line">
          <Segmented value={line} options={LINES} onChange={setLine} />
        </Field>
        <Field label={`Text (${text.length}/${maxLength})`} className="min-w-40 flex-1">
          <TextInput
            value={text}
            maxLength={maxLength}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && write()}
          />
        </Field>
      </div>
      <div className="mt-4 flex flex-wrap gap-2">
        <Button variant="primary" onClick={write}>
          Write
        </Button>
        <Button onClick={numbering}>Number the 8 displays</Button>
        <Button onClick={clear}>Clear</Button>
      </div>
    </Card>
  );
}

function VPotCard() {
  const [index, setIndex] = useState<number | "all">(0);
  const [mode, setMode] = useState<RingMode>("dot");
  const [position, setPosition] = useState(6);
  const [center, setCenter] = useState(false);

  const send = (patch: Partial<{ mode: RingMode; position: number; center: boolean }>) => {
    const next = { mode, position, center, ...patch };
    const targets = index === "all" ? STRIPS : [index];
    targets.forEach((i) => sendTest({ type: "vPotRing", index: i, ...next }));
  };

  return (
    <Card title="V-Pot rings" hint="CC 30 to 37: (mode << 4) | position. Position 0 turns the ring off.">
      <div className="flex flex-wrap items-end gap-4">
        <Field label="V-Pot">
          <Select value={index} onChange={(e) => setIndex(e.target.value === "all" ? "all" : Number(e.target.value))}>
            {STRIPS.map((i) => (
              <option key={i} value={i}>
                {i + 1}
              </option>
            ))}
            <option value="all">All</option>
          </Select>
        </Field>
        <Field label="Mode">
          <Select
            value={mode}
            onChange={(e) => {
              const m = e.target.value as RingMode;
              setMode(m);
              send({ mode: m });
            }}
          >
            {RING_MODES.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label}
              </option>
            ))}
          </Select>
        </Field>
        <Field label={`Position ${position}`} className="min-w-40 flex-1">
          <Range
            min={0}
            max={RING_POSITIONS}
            value={position}
            onChange={(p) => {
              setPosition(p);
              send({ position: p });
            }}
          />
        </Field>
      </div>
      <label className="mt-4 flex h-11 w-max items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={center}
          onChange={(e) => {
            setCenter(e.target.checked);
            send({ center: e.target.checked });
          }}
        />
        Center LED
      </label>
    </Card>
  );
}

function MeterCard() {
  const [channel, setChannel] = useState<number | "all">("all");
  const [level, setLevel] = useState(8);
  const [animating, setAnimating] = useState(false);
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => () => window.clearInterval(timer.current), []);

  const send = (lvl: number) => {
    const targets = channel === "all" ? STRIPS : [channel];
    targets.forEach((ch) => sendTest({ type: "meter", channel: ch, level: lvl }));
  };

  // Meters decay on their own, so they are refreshed at 10 Hz for 3 s.
  const animate = () => {
    window.clearInterval(timer.current);
    setAnimating(true);
    const start = performance.now();
    timer.current = window.setInterval(() => {
      const t = (performance.now() - start) / 1000;
      if (t > 3) {
        window.clearInterval(timer.current);
        setAnimating(false);
        return;
      }
      STRIPS.forEach((ch) => {
        const wave = (Math.sin(t * 5 + ch * 0.8) + 1) / 2;
        sendTest({ type: "meter", channel: ch, level: Math.round(wave * METER_MAX) });
      });
    }, 100);
  };

  return (
    <Card title="Meters" hint="Channel Pressure D0: (channel << 4) | level, 0 to 12. It decays on its own.">
      <div className="flex flex-wrap items-end gap-4">
        <Field label="Channel">
          <Select
            value={channel}
            onChange={(e) => setChannel(e.target.value === "all" ? "all" : Number(e.target.value))}
          >
            {STRIPS.map((i) => (
              <option key={i} value={i}>
                {i + 1}
              </option>
            ))}
            <option value="all">All</option>
          </Select>
        </Field>
        <Field label={`Level ${level}`} className="min-w-40 flex-1">
          <Range
            min={0}
            max={METER_MAX}
            value={level}
            onChange={(l) => {
              setLevel(l);
              send(l);
            }}
          />
        </Field>
      </div>
      <div className="mt-4 flex gap-2">
        <Button onClick={() => send(level)}>Send</Button>
        <Button onClick={animate} disabled={animating}>
          {animating ? "Animating..." : "Animate for 3 s"}
        </Button>
      </div>
    </Card>
  );
}

function LcdColorsCard() {
  const [colors, setColors] = useState<number[]>([1, 3, 2, 6, 4, 5, 7, 7]);

  const cycle = (i: number) =>
    setColors((prev) => prev.map((c, j) => (j === i ? (c + 1) % LCD_COLORS.length : c)));

  return (
    <Card
      title="LCD colors"
      hint="Behringer SysEx F0 00 00 66 14 72 (firmware 1.22 and up). Click for the next color. The active profile restores its own colors on its next refresh."
    >
      <div className="grid grid-cols-8 gap-2">
        {colors.map((c, i) => (
          <button
            key={i}
            type="button"
            onClick={() => cycle(i)}
            title={LCD_COLORS[c].name}
            aria-label={`Display ${i + 1}: ${LCD_COLORS[c].name}`}
            className="flex h-11 items-end justify-center rounded-lg border border-line-strong pb-1 text-xs font-semibold text-black/70"
            style={{ background: LCD_COLORS[c].css }}
          >
            {i + 1}
          </button>
        ))}
      </div>
      <div className="mt-4 flex gap-2">
        <Button onClick={() => sendTest({ type: "lcdColors", colors })}>Send</Button>
        <Button onClick={() => sendTest({ type: "lcdColors", colors: STRIPS.map(() => 7) })}>All white</Button>
      </div>
    </Card>
  );
}

function RawCard() {
  const [text, setText] = useState("90 5E 7F");
  const [error, setError] = useState<string | null>(null);

  const send = () => {
    const parsed = parseHex(text);
    if ("error" in parsed) {
      setError(parsed.error);
      return;
    }
    setError(null);
    sendTest({ type: "raw", bytes: parsed.bytes });
  };

  return (
    <Card title="Raw MIDI" hint="Bytes in hex. For example 90 5E 7F lights the PLAY LED.">
      <div className="flex gap-2">
        <TextInput
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && send()}
          className="flex-1 font-mono"
        />
        <Button variant="primary" onClick={send}>
          Send
        </Button>
      </div>
      {error && <p className="mt-2 text-sm text-danger">{error}</p>}
    </Card>
  );
}
