import { useMemo, useState } from "react";
import { ArrowDownLeft, ArrowUpRight, Info, Pause, Play, Trash, type LucideIcon } from "lucide-react";
import type { LogDir } from "../lib/api";
import { useMidiLog } from "../hooks/useBackend";
import { cx, IconButton } from "./ui";

const DIRS: { id: LogDir; label: string; icon: LucideIcon }[] = [
  { id: "in", label: "Received", icon: ArrowDownLeft },
  { id: "out", label: "Sent", icon: ArrowUpRight },
  { id: "info", label: "Info", icon: Info },
];
const ICON = Object.fromEntries(DIRS.map((d) => [d.id, d.icon])) as Record<LogDir, LucideIcon>;

function formatTime(ms: number) {
  const total = Math.floor(ms);
  const m = Math.floor(total / 60000);
  const s = Math.floor((total % 60000) / 1000);
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}.${String(total % 1000).padStart(3, "0")}`;
}

/** Log of the MIDI messages received and sent, newest first. */
export function MidiLog() {
  const { entries, paused, setPaused, clear } = useMidiLog();
  const [shown, setShown] = useState<Record<LogDir, boolean>>({ in: true, out: true, info: true });
  const [filter, setFilter] = useState("");

  const visible = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    return entries
      .filter((e) => shown[e.dir])
      .filter((e) => !needle || e.desc.toLowerCase().includes(needle) || e.raw.toLowerCase().includes(needle))
      .reverse();
  }, [entries, shown, filter]);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-line py-2 pr-2 pl-4">
        <div className="min-w-0 flex-1">
          <h2 className="text-base font-semibold">MIDI log</h2>
          <p className="text-xs text-ink-muted">
            {visible.length} of {entries.length} messages
          </p>
        </div>
        <IconButton
          icon={paused ? Play : Pause}
          label={paused ? "Resume" : "Pause"}
          active={paused}
          onClick={() => setPaused(!paused)}
        />
        <IconButton icon={Trash} label="Clear the log" onClick={clear} />
      </div>

      <div className="flex items-center gap-1 border-b border-line px-2 py-2">
        {DIRS.map((d) => (
          <button
            key={d.id}
            type="button"
            aria-pressed={shown[d.id]}
            onClick={() => setShown((s) => ({ ...s, [d.id]: !s[d.id] }))}
            className={cx(
              "flex h-11 items-center gap-1 rounded-lg px-2 text-xs transition-colors active:bg-white/10",
              shown[d.id] ? "bg-white/8 font-semibold text-ink" : "text-ink-muted hover:bg-white/5",
            )}
          >
            <d.icon size={16} />
            {d.label}
          </button>
        ))}
        <input
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          placeholder="Filter"
          aria-label="Filter the log"
          spellCheck={false}
          className="ml-auto h-11 w-32 rounded-lg border border-line-strong bg-bg px-3 text-sm outline-none placeholder:text-ink-muted focus:border-accent"
        />
      </div>

      <ol className="min-h-0 flex-1 overflow-y-auto py-2 select-text">
        {visible.length === 0 && (
          <li className="px-4 py-8 text-center text-sm text-ink-muted">Touch a control on the X-Touch to watch the messages come in.</li>
        )}
        {visible.map((e) => {
          const Icon = ICON[e.dir];
          return (
            <li key={e.id} className="grid grid-cols-[80px_16px_1fr] items-start gap-2 px-4 py-1 hover:bg-white/3">
              <span className="font-mono text-xs leading-5 text-ink-muted tabular-nums">{formatTime(e.t)}</span>
              <span className="grid h-5 place-items-center">
                <Icon size={16} className={e.dir === "in" ? "text-accent" : "text-ink-muted"} />
              </span>
              <span className="min-w-0 text-sm">
                <span className={e.dir === "info" ? "text-ink-muted" : "text-ink"}>{e.desc}</span>
                {e.raw && <span className="block truncate font-mono text-xs text-ink-muted">{e.raw}</span>}
              </span>
            </li>
          );
        })}
      </ol>
    </div>
  );
}
