// Form for an action: its type and parameters, macros, and the special fields
// (application, keys).
import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { ChevronDown, ChevronUp, FolderOpen, Plus, Timer, Trash } from "lucide-react";
import type { Action, ActionType, ObsRef, Profile, VmBus, VmRecorderCommand } from "../lib/api";
import {
  accepts,
  ACTION_GROUPS,
  ACTION_TYPES,
  ALL_BUSES,
  DEFAULT_PARAMS,
  isContinuous,
  makeAction,
  MEDIA_KEYS,
  OBS_SLOTS,
  paramsOf,
  RECORDER_COMMANDS,
  stripName,
  type ActionParams,
  type ControlKind,
  type LabelCtx,
} from "../lib/actions";
import { Button, cx, Field, IconButton, Kbd, Select, TextInput } from "../components/ui";

/** `<select>` value for an OBS scene or source: `#3` (position) or `=Mic` (name). */
const encodeRef = (ref: ObsRef) => (typeof ref === "number" ? `#${ref}` : `=${ref}`);
const decodeRef = (value: string): ObsRef => (value.startsWith("#") ? Number(value.slice(1)) : value.slice(1));

/** The values offered when an action type is picked for this control. */
function defaultsFor(column: number | undefined, profiles: Profile[], currentProfile: string): Partial<ActionParams> {
  return {
    strip: column ?? 0,
    scene: (column ?? 0) + 1,
    source: (column ?? 0) + 1,
    profileId: (profiles.find((x) => x.id !== currentProfile) ?? profiles[0]).id,
  };
}

/**
 * Action type plus parameters, controlled by `value`. With `step`, it edits a macro
 * step: one-shot actions and delays, but no nested macro.
 */
export function ActionEditor({
  value,
  onChange,
  kind,
  column,
  labels,
  profiles,
  currentProfile,
  step = false,
  placeholder = "No action",
}: {
  value: Action | null;
  onChange: (action: Action | null) => void;
  kind: ControlKind;
  column?: number;
  labels: LabelCtx;
  profiles: Profile[];
  currentProfile: string;
  step?: boolean;
  placeholder?: string;
}) {
  const type: ActionType | "none" = value?.type ?? "none";
  const params = paramsOf(value, defaultsFor(column, profiles, currentProfile));
  const types = ACTION_TYPES.filter((t) => {
    const sample = makeAction(t.type, DEFAULT_PARAMS);
    return step ? !isContinuous(sample) && t.type !== "macro" : accepts(kind, sample) && !t.stepOnly;
  });
  const typeDef = ACTION_TYPES.find((t) => t.type === type);
  const info = labels.vm;
  const buses = info.buses.length ? info.buses.map((b) => b.bus) : ALL_BUSES;

  const apply = (nextType: ActionType | "none", patch: Partial<ActionParams> = {}) => {
    if (nextType === "none") return onChange(null);
    const next = { ...params, ...patch };
    // Switching to a macro keeps the current action as its first step.
    if (nextType === "macro" && value && value.type !== "macro" && !patch.steps) next.steps = [value];
    onChange(makeAction(nextType, next));
  };

  const typeSelect = (
    <Select value={type} onChange={(e) => apply(e.target.value as ActionType | "none")} className="w-full">
      <option value="none">{step ? "Pick an action..." : placeholder}</option>
      {ACTION_GROUPS.map((group) => {
        const inGroup = types.filter((t) => t.group === group);
        return inGroup.length ? (
          <optgroup key={group} label={group}>
            {inGroup.map((t) => (
              <option key={t.type} value={t.type}>
                {t.label}
              </option>
            ))}
          </optgroup>
        ) : null;
      })}
    </Select>
  );

  return (
    <div className={step ? "space-y-2" : "space-y-4"}>
      {step ? typeSelect : <Field label="Action type">{typeSelect}</Field>}
      {typeDef?.needsProfile && (
        <Field label="Profile">
          <Select value={params.profileId} onChange={(e) => apply(type, { profileId: e.target.value })} className="w-full">
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </Select>
        </Field>
      )}
      {typeDef?.needsScene && (
        <ObsRefField label="Scene" noun="Scene" value={params.scene} names={labels.obs.scenes} onChange={(scene) => apply(type, { scene })} />
      )}
      {typeDef?.needsSource && (
        <ObsRefField
          label="Audio source"
          noun="Source"
          value={params.source}
          names={labels.obs.inputs}
          onChange={(source) => apply(type, { source })}
        />
      )}
      {(typeDef?.needsStrip || typeDef?.needsBus) && (
        <div className="flex gap-2">
          {typeDef.needsStrip && (
            <Field label="Strip" className="flex-1">
              <Select value={params.strip} onChange={(e) => apply(type, { strip: Number(e.target.value) })} className="w-full">
                {info.strips.map((_, i) => (
                  <option key={i} value={i}>
                    {i + 1} · {stripName(info, i)}
                  </option>
                ))}
              </Select>
            </Field>
          )}
          {typeDef.needsBus && (
            <Field label="Bus" className="flex-1">
              <Select value={params.bus} onChange={(e) => apply(type, { bus: e.target.value as VmBus })} className="w-full">
                {buses.map((b) => {
                  const busLabel = info.buses.find((x) => x.bus === b)?.label;
                  return (
                    <option key={b} value={b}>
                      {b}
                      {busLabel ? ` · ${busLabel}` : ""}
                    </option>
                  );
                })}
              </Select>
            </Field>
          )}
        </div>
      )}
      {typeDef?.needsCommand && (
        <Field label="Command">
          <Select
            value={params.command}
            onChange={(e) => apply(type, { command: e.target.value as VmRecorderCommand })}
            className="w-full"
          >
            {RECORDER_COMMANDS.map((c) => (
              <option key={c.id} value={c.id}>
                {c.label}
              </option>
            ))}
          </Select>
        </Field>
      )}
      {typeDef?.needsApp && <AppField value={params.app} labels={labels} onChange={(app) => apply(type, { app })} />}
      {type === "launchApp" && (
        <TargetField target={params.target} args={params.args} onChange={(target, args) => apply(type, { target, args })} />
      )}
      {type === "keyPress" && <KeysField value={params.keys} onChange={(keys) => apply(type, { keys })} />}
      {type === "delay" && (
        <Field label="Duration (ms)">
          <CommitInput
            value={String(params.ms)}
            inputMode="numeric"
            onCommit={(text) => {
              const ms = Math.round(Number(text));
              if (Number.isFinite(ms) && ms >= 0) apply(type, { ms: Math.min(ms, 600_000) });
            }}
          />
        </Field>
      )}
      {value?.type === "macro" && (
        <MacroEditor action={value} labels={labels} profiles={profiles} currentProfile={currentProfile} onChange={onChange} />
      )}
    </div>
  );
}

/** A text field committed on blur or Enter, so it does not save on every keystroke. */
function CommitInput({
  value,
  onCommit,
  className = "w-full",
  ...props
}: { value: string; onCommit: (text: string) => void } & Omit<React.ComponentProps<"input">, "value" | "onChange">) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  return (
    <TextInput
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => text !== value && onCommit(text)}
      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
      className={className}
      {...props}
    />
  );
}

/** A Windows application: the executable without ".exe", with the ones currently
 * playing sound offered as suggestions. */
function AppField({ value, labels, onChange }: { value: string; labels: LabelCtx; onChange: (app: string) => void }) {
  const known = labels.win.apps;
  return (
    <Field
      label="Application"
      hint={`The executable name without .exe · ${known.length ? `${known.length} playing sound right now` : "none is playing sound"}`}
    >
      <CommitInput
        value={value}
        list="xtcc-win-apps"
        placeholder="discord, spotify, chrome, ..."
        onCommit={(text) => onChange(text.trim().toLowerCase().replace(/\.exe$/, ""))}
      />
      <datalist id="xtcc-win-apps">
        {known.map((a) => (
          <option key={a.id} value={a.id}>
            {a.name}
          </option>
        ))}
      </datalist>
      {known.length > 0 && (
        <div className="grid grid-cols-2 gap-2">
          {known.map((a) => (
            <ChoiceButton key={a.id} selected={a.id === value} onClick={() => onChange(a.id)}>
              {a.name}
            </ChoiceButton>
          ))}
        </div>
      )}
    </Field>
  );
}

const LAUNCH_FILTERS = [
  { name: "Programs and shortcuts", extensions: ["exe", "lnk", "bat", "cmd", "url"] },
  { name: "All files", extensions: ["*"] },
];

function TargetField({
  target,
  args,
  onChange,
}: {
  target: string;
  args: string;
  onChange: (target: string, args: string) => void;
}) {
  const browse = async () => {
    const path = await open({ multiple: false, directory: false, filters: LAUNCH_FILTERS });
    if (typeof path === "string") onChange(path, args);
  };
  return (
    <>
      <Field label="What to open" hint="A program, a shortcut, a file, a folder or a web address.">
        <div className="flex gap-2">
          <CommitInput value={target} placeholder="C:\...\app.exe" onCommit={(text) => onChange(text.trim(), args)} className="min-w-0 flex-1" />
          <IconButton icon={FolderOpen} label="Browse" onClick={browse} className="border border-line-strong" />
        </div>
      </Field>
      <Field label="Arguments (optional)">
        <CommitInput value={args} placeholder="--minimized" onCommit={(text) => onChange(target, text)} />
      </Field>
    </>
  );
}

/** The key name (as `integrations::system` expects it on the Rust side) of a
 * keyboard event. */
function keyName(e: React.KeyboardEvent): string | null {
  const code = e.code;
  if (/^Key[A-Z]$/.test(code)) return /^[a-z]$/i.test(e.key) ? e.key.toLowerCase() : code.slice(3).toLowerCase();
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^Numpad\d$/.test(code)) return `numpad${code.slice(6)}`;
  if (/^F\d{1,2}$/.test(code)) return code.toLowerCase();
  const named: Record<string, string> = {
    Space: "space",
    Enter: "enter",
    NumpadEnter: "enter",
    Tab: "tab",
    Escape: "esc",
    Backspace: "backspace",
    Delete: "delete",
    Insert: "insert",
    Home: "home",
    End: "end",
    PageUp: "pageup",
    PageDown: "pagedown",
    ArrowUp: "up",
    ArrowDown: "down",
    ArrowLeft: "left",
    ArrowRight: "right",
    PrintScreen: "printscreen",
    Pause: "pause",
    MediaPlayPause: "playpause",
    MediaTrackNext: "next",
    MediaTrackPrevious: "prev",
    MediaStop: "stop",
    AudioVolumeMute: "mute",
    AudioVolumeUp: "volumeup",
    AudioVolumeDown: "volumedown",
  };
  return named[code] ?? null;
}

const MODIFIER_CODES = /^(Control|Shift|Alt|Meta|OS)(Left|Right)?$/;

/** A keyboard shortcut: captured by pressing it, or picked from the media keys. */
function KeysField({ value, onChange }: { value: string; onChange: (keys: string) => void }) {
  const [capturing, setCapturing] = useState(false);
  const onKeyDown = (e: React.KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey) return (e.target as HTMLElement).blur();
    if (MODIFIER_CODES.test(e.code)) return;
    const key = keyName(e);
    if (!key) return;
    const mods = [e.ctrlKey && "ctrl", e.shiftKey && "shift", e.altKey && "alt", e.metaKey && "win"].filter(Boolean);
    onChange([...mods, key].join("+"));
    (e.target as HTMLElement).blur();
  };
  return (
    <Field label="Keyboard shortcut" hint="Sent to the active window or to global shortcuts (Discord, OBS). Esc cancels.">
      <button
        type="button"
        onFocus={() => setCapturing(true)}
        onBlur={() => setCapturing(false)}
        onKeyDown={onKeyDown}
        className={cx(
          "flex h-11 w-full items-center justify-center gap-1 rounded-lg border px-3 text-sm transition-colors",
          capturing ? "border-accent text-accent" : "border-line-strong text-ink hover:border-ink-muted",
        )}
      >
        {capturing ? (
          <span className="animate-pulse">Press the combination</span>
        ) : value ? (
          value.split("+").map((k, i) => (
            <span key={i} className="flex items-center gap-1">
              {i > 0 && <span className="text-ink-muted">+</span>}
              <Kbd>{k}</Kbd>
            </span>
          ))
        ) : (
          <span className="text-ink-muted">Click here, then press the keys</span>
        )}
      </button>
      <div className="grid grid-cols-2 gap-2">
        {MEDIA_KEYS.map((k) => (
          <ChoiceButton key={k.keys} selected={k.keys === value} onClick={() => onChange(k.keys)}>
            {k.label}
          </ChoiceButton>
        ))}
      </div>
    </Field>
  );
}

/** The steps of a macro, run in order (delays space them out). */
function MacroEditor({
  action,
  labels,
  profiles,
  currentProfile,
  onChange,
}: {
  action: Extract<Action, { type: "macro" }>;
  labels: LabelCtx;
  profiles: Profile[];
  currentProfile: string;
  onChange: (macro: Action) => void;
}) {
  const setSteps = (steps: Action[]) => onChange({ ...action, steps });
  const update = (i: number, step: Action | null) =>
    setSteps(step ? action.steps.map((s, k) => (k === i ? step : s)) : action.steps.filter((_, k) => k !== i));
  const move = (i: number, by: number) => {
    const steps = [...action.steps];
    const [step] = steps.splice(i, 1);
    steps.splice(i + by, 0, step);
    setSteps(steps);
  };

  return (
    <div className="space-y-4 rounded-xl border border-line p-4">
      <Field label="Macro name">
        <CommitInput value={action.name} placeholder="Live ON, Game mode" onCommit={(name) => onChange({ ...action, name: name.trim() })} />
      </Field>
      <div>
        <p className="mb-2 text-xs text-ink-muted">
          <b className="text-ink">
            {action.steps.length} step{action.steps.length > 1 ? "s" : ""}
          </b>
          , run in order
        </p>
        {action.steps.length === 0 && (
          <p className="rounded-lg border border-dashed border-line-strong px-4 py-4 text-sm text-ink-muted">
            Add actions: a single press runs them one after another.
          </p>
        )}
        <ol className="space-y-2">
          {action.steps.map((step, i) => {
            const delay = step.type === "delay";
            return (
              <li key={i} className="rounded-lg border border-line p-2">
                <div className="flex gap-2">
                  <span
                    className="grid h-11 w-6 shrink-0 place-items-center text-xs font-semibold text-ink-muted"
                    aria-label={delay ? "Delay" : `Step ${i + 1}`}
                  >
                    {delay ? <Timer size={16} /> : i + 1}
                  </span>
                  <div className="min-w-0 flex-1">
                    <ActionEditor
                      value={step.type === "none" ? null : step}
                      onChange={(next) => update(i, next)}
                      kind="button"
                      labels={labels}
                      profiles={profiles}
                      currentProfile={currentProfile}
                      step
                    />
                  </div>
                </div>
                <div className="mt-1 flex justify-end">
                  <IconButton icon={ChevronUp} label="Move the step up" size={16} disabled={i === 0} onClick={() => move(i, -1)} />
                  <IconButton
                    icon={ChevronDown}
                    label="Move the step down"
                    size={16}
                    disabled={i === action.steps.length - 1}
                    onClick={() => move(i, 1)}
                  />
                  <IconButton icon={Trash} label="Delete the step" size={16} tone="danger" onClick={() => update(i, null)} />
                </div>
              </li>
            );
          })}
        </ol>
      </div>
      <div className="flex gap-2">
        <Button size="sm" icon={Plus} className="flex-1" onClick={() => setSteps([...action.steps, { type: "none" }])}>
          Action
        </Button>
        <Button size="sm" icon={Timer} className="flex-1" onClick={() => setSteps([...action.steps, { type: "delay", ms: 500 }])}>
          Delay
        </Button>
      </div>
    </div>
  );
}

/** An OBS scene or source: by position (following changes in OBS) or by name. */
function ObsRefField({
  label,
  noun,
  value,
  names,
  onChange,
}: {
  label: string;
  noun: string;
  value: ObsRef;
  names: string[];
  onChange: (ref: ObsRef) => void;
}) {
  const slots = Array.from({ length: Math.max(OBS_SLOTS, names.length) }, (_, i) => i + 1);
  const unknownName = typeof value === "string" && !names.includes(value);
  return (
    <Field label={label}>
      <Select value={encodeRef(value)} onChange={(e) => onChange(decodeRef(e.target.value))} className="w-full">
        <optgroup label="By position (follows the order in OBS)">
          {slots.map((n) => (
            <option key={n} value={`#${n}`}>
              {noun} {n}
              {names[n - 1] ? `: ${names[n - 1]}` : ""}
            </option>
          ))}
        </optgroup>
        {(names.length > 0 || unknownName) && (
          <optgroup label="By name">
            {names.map((name) => (
              <option key={name} value={`=${name}`}>
                {name}
              </option>
            ))}
            {unknownName && <option value={encodeRef(value)}>{value} (missing)</option>}
          </optgroup>
        )}
      </Select>
    </Field>
  );
}

/** A pick among suggestions (an application, a media key). */
function ChoiceButton({ selected, onClick, children }: { selected: boolean; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onClick}
      className={cx(
        "h-11 truncate rounded-lg border px-3 text-left text-sm transition-colors",
        selected ? "border-accent font-semibold text-ink" : "border-line text-ink-muted hover:border-line-strong hover:text-ink active:bg-white/10",
      )}
    >
      {children}
    </button>
  );
}
