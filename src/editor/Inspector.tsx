// Inspector: what the selected control does, and how to change it.
import { useEffect, useState } from "react";
import {
  ClipboardPaste,
  ClipboardPlus,
  Columns4,
  Copy,
  CopyPlus,
  Disc3,
  Globe,
  MousePointerClick,
  ShieldCheck,
  SlidersVertical,
  SquareMousePointer,
  Trash,
  X,
  type LucideIcon,
} from "lucide-react";
import type { Action, Gesture, LcdColor, Modifier, Profile, SurfaceSnapshot } from "../lib/api";
import { describeAction, isCritical, type LabelCtx } from "../lib/actions";
import { LCD_COLORS, lcdColorById, lcdStyle } from "../lib/mackie";
import type { ControlDef } from "../xtouch/layout";
import { iconOf, styleOf } from "../components/actionStyle";
import { Badge, Button, cx, Field, IconButton, Kbd, Note, SectionTitle, TextInput } from "../components/ui";
import { ActionEditor } from "./ActionEditor";
import type { Scope } from "./model";

const KIND: Record<ControlDef["kind"], { label: string; icon: LucideIcon }> = {
  fader: { label: "Motorized fader, continuous value", icon: SlidersVertical },
  vpot: { label: "Encoder, rotation", icon: Disc3 },
  vpotPush: { label: "Encoder, push", icon: MousePointerClick },
  button: { label: "Button", icon: SquareMousePointer },
  jog: { label: "Jog wheel, rotation", icon: Disc3 },
};

/** Copy, paste and fill, offered for the selected control. */
export interface InspectorTools {
  onCopy: () => void;
  /** Paste the copied action (absent when the clipboard holds nothing compatible). */
  onPaste?: () => void;
  onFillRow?: () => void;
  onCopyStrip?: () => void;
  onPasteStrip?: () => void;
  /** What the clipboard holds (shown in a tooltip). */
  clipboard: string | null;
}

/** What the control does in each slot of the layer. */
export interface SlotUse {
  modifier: Modifier | null;
  gesture: Gesture;
  label: string;
  action: Action;
  current: boolean;
}

export function Inspector({
  def,
  action,
  inherited,
  slotLabel,
  labels,
  profile,
  profiles,
  layer,
  scope,
  locked,
  surface,
  protectCritical,
  tools,
  uses,
  summary,
  onJump,
  onAssign,
  onClose,
  onShowGlobal,
  onLcdLabel,
  onLcdColor,
}: {
  def: ControlDef | null;
  action: Action | null;
  /** An action coming from the base slot (not overridden in the slot being edited). */
  inherited: boolean;
  /** The slot being edited ("SHIFT + long press"), `null` for the base slot. */
  slotLabel: string | null;
  labels: LabelCtx;
  profile: Profile;
  profiles: Profile[];
  layer: number;
  scope: Scope;
  /** The control is taken by a global shortcut while a layer is being edited. */
  locked: boolean;
  surface: SurfaceSnapshot | null;
  protectCritical: boolean;
  tools: InspectorTools;
  uses: SlotUse[];
  /** Summary of what is being edited (shown in the empty state). */
  summary: { where: string; count: number; detail?: string };
  onJump: (modifier: Modifier | null, gesture: Gesture) => void;
  onAssign: (action: Action | null) => void;
  onClose: () => void;
  onShowGlobal: () => void;
  onLcdLabel: (channel: number, text: string) => void;
  onLcdColor: (channels: number[], color: LcdColor) => void;
}) {
  if (!def) return <EmptyInspector summary={summary} />;

  // Ableton profile: outside the global shortcuts, the surface belongs to Live.
  const relayed = scope === "layer" && profile.app === "ableton" && !locked;
  const editable = !locked && !relayed;
  const kind = KIND[def.kind];
  const lcdChannel =
    scope === "layer" && !relayed && !slotLabel && def.column !== undefined && (def.kind === "fader" || def.kind === "vpot")
      ? def.column
      : null;

  return (
    <aside className="flex min-h-0 flex-col border-l border-line" aria-label="Inspector">
      <header className="flex items-start gap-3 border-b border-line py-4 pr-2 pl-4">
        <span className="grid size-10 shrink-0 place-items-center rounded-lg border border-line text-ink-muted">
          <kind.icon size={18} />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-base font-semibold">{def.name}</h2>
          <p className="text-xs text-ink-muted">
            {kind.label}
            {def.note !== undefined && `, note ${def.note.toString(16).toUpperCase().padStart(2, "0")}`}
          </p>
          <div className="mt-2 flex flex-wrap gap-1">
            {scope === "global" ? (
              <Badge>
                <Globe size={12} /> Global shortcut
              </Badge>
            ) : (
              <>
                <Badge>{profile.layers[layer]?.name || `Layer ${layer + 1}`}</Badge>
                {slotLabel && <Badge tone="accent">{slotLabel}</Badge>}
              </>
            )}
          </div>
        </div>
        <IconButton icon={X} label="Close (Esc)" onClick={onClose} />
      </header>

      <div className="min-h-0 flex-1 space-y-6 overflow-y-auto p-4">
        <ActionCard
          action={action}
          labels={labels}
          column={def.column}
          relayed={relayed}
          inherited={inherited}
          locked={locked}
          critical={!!action && protectCritical && isCritical(action) && editable}
        />

        {relayed ? (
          <p className="text-sm text-ink-muted">
            Ableton profile: this control is driven by Live's MackieControl surface. Only the global shortcuts, such as the F
            keys, are intercepted.
          </p>
        ) : locked ? (
          <div className="space-y-4">
            <p className="text-sm text-ink-muted">
              A global shortcut: active in every profile and taking priority over the layers. It can be overridden in a
              SHIFT, OPTION, CONTROL or ALT slot.
            </p>
            <Button icon={Globe} className="w-full" onClick={onShowGlobal}>
              Edit the global shortcuts
            </Button>
          </div>
        ) : (
          <div>
            <SectionTitle>{action && !inherited ? "Change" : "Assign"}</SectionTitle>
            <ActionEditor
              key={`${scope}:${slotLabel}:${def.id}`}
              value={inherited ? null : action}
              onChange={onAssign}
              kind={def.kind}
              column={def.column}
              labels={labels}
              profiles={profiles}
              currentProfile={profile.id}
              placeholder={inherited && action ? `Inherited: ${describeAction(action, labels).short}` : "No action"}
            />
          </div>
        )}

        {editable && <Tools def={def} action={action} tools={tools} />}

        {uses.length > 0 && scope === "layer" && !relayed && (
          <div>
            <SectionTitle>On this control</SectionTitle>
            <ul className="space-y-1">
              {uses.map((u) => {
                const Icon = iconOf(u.action);
                return (
                  <li key={u.label}>
                    <button
                      type="button"
                      onClick={() => onJump(u.modifier, u.gesture)}
                      aria-current={u.current ? "true" : undefined}
                      className={cx(
                        "flex h-11 w-full items-center gap-2 rounded-lg border px-3 text-left text-sm transition-colors",
                        u.current ? "border-accent" : "border-line hover:border-line-strong hover:bg-white/5 active:bg-white/10",
                      )}
                    >
                      <span className="w-24 shrink-0 truncate text-xs font-semibold text-ink-muted">{u.label}</span>
                      <Icon size={16} className="shrink-0 text-ink-muted" />
                      <span className="min-w-0 flex-1 truncate">{describeAction(u.action, labels, def.column).short || "Action"}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>
        )}

        {lcdChannel !== null && (
          <LcdSection
            key={`${profile.id}:${layer}:${lcdChannel}`}
            channel={lcdChannel}
            label={profile.layers[layer]?.lcdLabels[String(lcdChannel + 1)] ?? ""}
            color={profile.layers[layer]?.lcdColors?.[String(lcdChannel + 1)] ?? "white"}
            live={surface ? [surface.lcd[0], surface.lcd[1]].map((l) => l.slice(lcdChannel * 7, lcdChannel * 7 + 7)) : null}
            onLabel={(text) => onLcdLabel(lcdChannel + 1, text)}
            onColor={(color, everywhere) => onLcdColor(everywhere ? [1, 2, 3, 4, 5, 6, 7, 8] : [lcdChannel + 1], color)}
          />
        )}
      </div>

      {action && !inherited && editable && (
        <footer className="border-t border-line p-4">
          <Button variant="danger" icon={Trash} className="w-full" onClick={() => onAssign(null)}>
            Clear the binding
          </Button>
        </footer>
      )}
    </aside>
  );
}

function ActionCard({
  action,
  labels,
  column,
  relayed,
  inherited,
  locked,
  critical,
}: {
  action: Action | null;
  labels: LabelCtx;
  column?: number;
  relayed: boolean;
  inherited: boolean;
  locked: boolean;
  critical: boolean;
}) {
  if (relayed) {
    return <div className="rounded-xl border border-line px-4 py-3 text-sm">Relayed to Ableton Live</div>;
  }
  if (!action) {
    return (
      <div className="rounded-xl border border-dashed border-line-strong px-4 py-4 text-sm text-ink-muted">
        Unassigned. Drag an action from the library, or pick one below.
      </div>
    );
  }
  const Icon = iconOf(action);
  const label = describeAction(action, labels, column);
  const steps = action.type === "macro" ? action.steps.length : null;
  return (
    <div className={cx("rounded-xl border px-4 py-3", inherited ? "border-dashed border-line-strong" : "border-accent/60")}>
      <div className="flex items-center gap-2">
        <Icon size={16} className={cx("shrink-0", inherited ? "text-ink-muted" : "text-accent")} />
        <span className="min-w-0 flex-1 truncate text-sm font-semibold">
          {label.short || label.long}
          {steps !== null && (
            <span className="font-normal text-ink-muted">
              , {steps} step{steps > 1 ? "s" : ""}
            </span>
          )}
        </span>
        <span className="text-xs text-ink-muted">{styleOf(action).label}</span>
      </div>
      {steps === null && label.long !== label.short && <p className="mt-1 text-sm text-ink-muted">{label.long}</p>}
      {(inherited || locked) && (
        <p className="mt-2 text-xs text-ink-muted">{inherited ? "Inherited from the base slot" : "Global shortcut, every profile"}</p>
      )}
      {critical && (
        <Note tone="warn" icon={ShieldCheck} className="mt-3">
          <b>Critical action.</b> Hold the button for 1 s on the surface to trigger it; its LED blinks while you wait.
        </Note>
      )}
    </div>
  );
}

function Tools({ def, action, tools }: { def: ControlDef; action: Action | null; tools: InspectorTools }) {
  const clip = tools.clipboard ? `Clipboard: ${tools.clipboard}` : "The clipboard is empty";
  return (
    <div>
      <SectionTitle>Tools</SectionTitle>
      <div className="grid grid-cols-2 gap-2">
        <Button size="sm" icon={Copy} onClick={tools.onCopy} disabled={!action} title="Copy the binding (Ctrl+C)">
          Copy
        </Button>
        <Button size="sm" icon={ClipboardPaste} onClick={tools.onPaste} disabled={!tools.onPaste} title={`Paste here (Ctrl+V). ${clip}`}>
          Paste
        </Button>
        {def.column !== undefined && (
          <>
            <Button
              size="sm"
              icon={Columns4}
              onClick={tools.onFillRow}
              disabled={!action || !tools.onFillRow}
              className="col-span-2"
              title="The same action across the row's 8 channels, one strip or source per channel (same as Shift + drag)"
            >
              Fill all 8 channels
            </Button>
            <Button size="sm" icon={CopyPlus} onClick={tools.onCopyStrip} title="Copy the whole channel (V-Pot, buttons, fader)">
              Copy the channel
            </Button>
            <Button
              size="sm"
              icon={ClipboardPlus}
              onClick={tools.onPasteStrip}
              disabled={!tools.onPasteStrip}
              title={`Paste the copied channel here, with the targets shifted accordingly. ${clip}`}
            >
              Paste the channel
            </Button>
          </>
        )}
      </div>
    </div>
  );
}

function EmptyInspector({ summary }: { summary: { where: string; count: number; detail?: string } }) {
  return (
    <aside className="flex min-h-0 flex-col overflow-y-auto border-l border-line p-4" aria-label="Inspector">
      <div className="rounded-xl border border-line p-4">
        <p className="text-xs text-ink-muted">Editing</p>
        <p className="mt-1 text-sm font-semibold">{summary.where}</p>
        <p className="text-sm text-ink-muted">{summary.detail ?? `${summary.count} binding${summary.count > 1 ? "s" : ""}`}</p>
      </div>

      <div className="mt-8 grid place-items-center text-center">
        <span className="grid size-12 place-items-center rounded-xl border border-line text-ink-muted">
          <MousePointerClick size={20} />
        </span>
        <h2 className="mt-4 text-base font-semibold">No control selected</h2>
        <p className="mt-1 text-sm text-ink-muted">Click a button, a fader or an encoder on the surface to see and change its action.</p>
      </div>

      <ul className="mt-8 space-y-3 text-sm text-ink-muted">
        <Tip>Drag an action from the library onto a control.</Tip>
        <Tip>
          <Kbd>Shift</Kbd> while dropping fills the row's 8 channels.
        </Tip>
        <Tip>
          <Kbd>Ctrl</Kbd> <Kbd>C</Kbd> and <Kbd>Ctrl</Kbd> <Kbd>V</Kbd> copy and paste.
        </Tip>
        <Tip>
          <Kbd>Del</Kbd> clears the binding, <Kbd>Esc</Kbd> deselects.
        </Tip>
        <Tip>Learn: touch a control on the X-Touch to select it.</Tip>
        <Tip>Click SHIFT, OPTION, CONTROL or ALT on the surface to edit their slot.</Tip>
      </ul>
    </aside>
  );
}

function Tip({ children }: { children: React.ReactNode }) {
  return (
    <li className="flex gap-2">
      <span className="mt-2 size-1 shrink-0 rounded-full bg-ink-muted" />
      <span>{children}</span>
    </li>
  );
}

/** The channel's LCD: forced text, color and preview. */
function LcdSection({
  channel,
  label,
  color,
  live,
  onLabel,
  onColor,
}: {
  channel: number;
  label: string;
  color: LcdColor;
  live: string[] | null;
  onLabel: (text: string) => void;
  onColor: (color: LcdColor, everywhere: boolean) => void;
}) {
  const [text, setText] = useState(label);
  useEffect(() => setText(label), [label]);
  const commit = () => text !== label && onLabel(text);
  const current = lcdColorById(color);

  return (
    <div>
      <SectionTitle>Display of channel {channel + 1}</SectionTitle>
      <div className="space-y-4 rounded-xl border border-line p-4">
        {live && (
          <div className="mx-auto w-max rounded-md px-3 py-2 font-mono text-sm font-bold whitespace-pre" style={lcdStyle(current)}>
            {live[0]}
            {"\n"}
            {live[1]}
          </div>
        )}
        <Field label="Text of the top line">
          <TextInput
            value={text}
            maxLength={7}
            placeholder="Automatic"
            onChange={(e) => setText(e.target.value)}
            onBlur={commit}
            onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
            className="w-full"
          />
        </Field>
        <div>
          <p className="mb-2 text-xs font-semibold text-ink-muted">Color: {current.name}</p>
          <div className="grid grid-cols-4 gap-2" role="radiogroup" aria-label="Display color">
            {LCD_COLORS.map((c) => (
              <button
                key={c.id}
                type="button"
                role="radio"
                aria-checked={c.id === color}
                title={c.name}
                aria-label={c.name}
                onClick={() => onColor(c.id, false)}
                className={cx(
                  "h-11 rounded-lg border-2 transition-colors",
                  c.id === color ? "border-accent" : "border-transparent hover:border-line-strong",
                )}
              >
                <span className="mx-auto block h-7 w-12 rounded" style={{ background: c.top }} />
              </button>
            ))}
          </div>
          <Button size="sm" variant="quiet" className="mt-2 w-full" onClick={() => onColor(color, true)}>
            Apply {current.name.toLowerCase()} to all 8 displays
          </Button>
        </div>
      </div>
    </div>
  );
}
