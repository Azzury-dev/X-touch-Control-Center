// Navigation rail (on the left): the application's pages.
import { Activity, Cable, LayoutGrid, Settings, SlidersHorizontal, type LucideIcon } from "lucide-react";
import { cx } from "../components/ui";

export type Page = "editor" | "profiles" | "connections" | "diagnostic" | "settings";

const PAGES: { id: Page; label: string; icon: LucideIcon }[] = [
  { id: "editor", label: "Editor", icon: SlidersHorizontal },
  { id: "profiles", label: "Profiles", icon: LayoutGrid },
  { id: "connections", label: "Connections", icon: Cable },
  { id: "diagnostic", label: "Diagnostics", icon: Activity },
];

/** Logo: three faders, with accent-colored caps. */
export function Logo({ className = "size-10" }: { className?: string }) {
  return (
    <svg viewBox="0 0 40 40" className={className} aria-hidden>
      <rect x="0.5" y="0.5" width="39" height="39" rx="10" fill="none" stroke="var(--color-line-strong)" />
      {[12, 20, 28].map((x, i) => (
        <g key={x}>
          <rect x={x - 1} y="8" width="2" height="24" rx="1" fill="var(--color-line-strong)" />
          <rect x={x - 4} y={[24, 12, 18][i]} width="8" height="4" rx="1" fill="var(--color-accent)" />
        </g>
      ))}
    </svg>
  );
}

export function NavRail({
  page,
  onPage,
  alert,
}: {
  page: Page;
  onPage: (page: Page) => void;
  /** Alert dot on "Connections" (the X-Touch is missing, ...). */
  alert: boolean;
}) {
  const item = (id: Page, label: string, Icon: LucideIcon) => {
    const active = page === id;
    return (
      <button
        key={id}
        type="button"
        onClick={() => onPage(id)}
        aria-current={active ? "page" : undefined}
        className={cx(
          "relative flex h-16 w-full flex-col items-center justify-center gap-1 rounded-lg text-xs transition-colors",
          active ? "bg-white/8 font-semibold text-ink" : "text-ink-muted hover:bg-white/5 hover:text-ink active:bg-white/10",
        )}
      >
        {active && <span className="absolute top-4 bottom-4 -left-2 w-1 rounded-r bg-accent" />}
        <span className="relative">
          <Icon size={20} strokeWidth={1.8} className={active ? "text-accent" : ""} />
          {id === "connections" && alert && <span className="absolute -top-1 -right-1 size-2 rounded-full bg-danger" />}
        </span>
        {label}
      </button>
    );
  };

  return (
    <nav className="flex w-20 shrink-0 flex-col items-center gap-1 border-r border-line px-2 py-4" aria-label="Pages">
      <div className="mb-4" title="X-Touch Control Center">
        <Logo />
      </div>
      {PAGES.map((p) => item(p.id, p.label, p.icon))}
      <div className="mt-auto w-full">{item("settings", "Settings", Settings)}</div>
    </nav>
  );
}
