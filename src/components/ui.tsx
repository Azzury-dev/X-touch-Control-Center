// UI primitives. House rules: hit targets of at least 44 px, spacing in multiples
// of 4 px, a single accent color (green), and text lines of 65 characters at most.
import type { ComponentProps, ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

const cx = (...classes: (string | false | null | undefined)[]) => classes.filter(Boolean).join(" ");
export { cx };

// --- Buttons -------------------------------------------------------------------

type Variant = "primary" | "ghost" | "quiet" | "danger";
type Size = "sm" | "md";

const VARIANTS: Record<Variant, string> = {
  primary: "bg-accent text-bg hover:bg-accent-strong",
  ghost: "border border-line-strong text-ink hover:bg-white/6 active:bg-white/10",
  quiet: "text-ink-muted hover:bg-white/6 hover:text-ink active:bg-white/10",
  danger: "border border-danger/60 text-danger hover:bg-danger/10 active:bg-danger/20",
};

export function Button({
  variant = "ghost",
  size = "md",
  icon: Icon,
  className = "",
  children,
  ...props
}: ComponentProps<"button"> & { variant?: Variant; size?: Size; icon?: LucideIcon }) {
  return (
    <button
      type="button"
      className={cx(
        "inline-flex h-11 shrink-0 items-center justify-center gap-2 rounded-lg font-semibold whitespace-nowrap transition-colors disabled:pointer-events-none disabled:opacity-40",
        size === "sm" ? "px-3 text-xs" : "px-4 text-sm",
        VARIANTS[variant],
        className,
      )}
      {...props}
    >
      {Icon && <Icon size={16} strokeWidth={2} />}
      {children}
    </button>
  );
}

/** Icon-only button (44 x 44), with a tooltip. */
export function IconButton({
  icon: Icon,
  label,
  active,
  tone = "default",
  size = 18,
  className = "",
  ...props
}: Omit<ComponentProps<"button">, "children"> & {
  icon: LucideIcon;
  label: string;
  active?: boolean;
  tone?: "default" | "danger";
  size?: number;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={active}
      className={cx(
        "grid size-11 shrink-0 place-items-center rounded-lg transition-colors disabled:pointer-events-none disabled:opacity-30",
        active
          ? "bg-accent/15 text-accent"
          : tone === "danger"
            ? "text-ink-muted hover:bg-danger/10 hover:text-danger active:bg-danger/20"
            : "text-ink-muted hover:bg-white/6 hover:text-ink active:bg-white/10",
        className,
      )}
      {...props}
    >
      <Icon size={size} strokeWidth={1.9} />
    </button>
  );
}

// --- Fields --------------------------------------------------------------------

const FIELD =
  "h-11 rounded-lg border border-line-strong bg-bg text-sm text-ink outline-none transition-colors placeholder:text-ink-muted hover:border-ink-muted focus:border-accent disabled:opacity-40";

export function Select({ className = "", ...props }: ComponentProps<"select">) {
  return <select className={cx(FIELD, "px-3", className)} {...props} />;
}

export function TextInput({ className = "", ...props }: ComponentProps<"input">) {
  return <input type="text" spellCheck={false} className={cx(FIELD, "px-3", className)} {...props} />;
}

export function Range({
  value,
  min,
  max,
  onChange,
  className = "",
}: {
  value: number;
  min: number;
  max: number;
  onChange: (value: number) => void;
  className?: string;
}) {
  return (
    <input
      type="range"
      min={min}
      max={max}
      value={value}
      onChange={(e) => onChange(Number(e.target.value))}
      className={cx("h-11 w-full cursor-pointer disabled:cursor-not-allowed", className)}
    />
  );
}

export function Field({
  label,
  hint,
  children,
  className = "",
}: {
  label: ReactNode;
  hint?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <label className={cx("flex min-w-0 flex-col gap-2", className)}>
      <span className="text-xs font-semibold text-ink-muted">{label}</span>
      {children}
      {hint && <span className="max-w-[65ch] text-xs text-ink-muted">{hint}</span>}
    </label>
  );
}

/** On / off switch (a 44 px target around a 40 x 24 track). */
export function Switch({
  checked,
  onChange,
  disabled,
  label,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  label?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="group grid h-11 w-14 shrink-0 place-items-center rounded-lg disabled:opacity-40"
    >
      <span
        className={cx(
          "relative block h-6 w-10 rounded-full ring-1 transition-colors ring-inset",
          checked ? "bg-accent ring-accent" : "bg-bg ring-line-strong group-hover:ring-ink-muted",
        )}
      >
        <span
          className={cx(
            "absolute top-1 left-1 size-4 rounded-full transition-transform",
            checked ? "translate-x-4 bg-bg" : "bg-ink-muted",
          )}
        />
      </span>
    </button>
  );
}

export function Segmented<T extends string | number | null>({
  value,
  options,
  onChange,
  bare = false,
  className = "",
}: {
  value: T;
  options: { id: T; label: ReactNode; title?: string; badge?: number }[];
  onChange: (value: T) => void;
  size?: Size;
  /** No frame (it already sits inside a container). */
  bare?: boolean;
  className?: string;
}) {
  return (
    <div role="radiogroup" className={cx("inline-flex gap-1", !bare && "rounded-lg border border-line p-1", className)}>
      {options.map((o) => (
        <button
          key={String(o.id)}
          type="button"
          role="radio"
          aria-checked={value === o.id}
          title={o.title}
          onClick={() => onChange(o.id)}
          className={cx(
            "flex h-11 items-center gap-2 rounded-md px-3 text-sm whitespace-nowrap transition-colors",
            value === o.id ? "bg-white/10 font-semibold text-ink" : "text-ink-muted hover:bg-white/5 hover:text-ink active:bg-white/10",
          )}
        >
          {o.label}
          {!!o.badge && (
            <span className={cx("rounded px-1 text-xs font-semibold", value === o.id ? "bg-accent text-bg" : "bg-white/10 text-ink")}>
              {o.badge}
            </span>
          )}
        </button>
      ))}
    </div>
  );
}

// --- Containers ----------------------------------------------------------------

export function Card({
  title,
  hint,
  badge,
  icon: Icon,
  children,
  className = "",
}: {
  title: ReactNode;
  hint?: ReactNode;
  badge?: ReactNode;
  icon?: LucideIcon;
  children?: ReactNode;
  className?: string;
}) {
  return (
    <section className={cx("min-w-0 rounded-xl border border-line p-6", className)}>
      <header className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 items-start gap-3">
          {Icon && (
            <span className="grid size-10 shrink-0 place-items-center rounded-lg border border-line text-ink-muted">
              <Icon size={18} />
            </span>
          )}
          <div className="min-w-0">
            <h3 className="text-base font-semibold text-ink">{title}</h3>
            {hint && <p className="mt-1 max-w-[65ch] text-sm text-ink-muted">{hint}</p>}
          </div>
        </div>
        {badge}
      </header>
      {children !== undefined && <div className="mt-4">{children}</div>}
    </section>
  );
}

/** Section title inside a panel (inspector, library). */
export function SectionTitle({ children, aside }: { children: ReactNode; aside?: ReactNode }) {
  return (
    <div className="mb-2 flex min-h-6 items-center justify-between gap-2">
      <h3 className="text-sm font-semibold text-ink">{children}</h3>
      {aside}
    </div>
  );
}

export function PageHeader({ title, subtitle, actions }: { title: string; subtitle?: ReactNode; actions?: ReactNode }) {
  return (
    <header className="flex flex-wrap items-end justify-between gap-4 pb-8">
      <div>
        <h1 className="text-2xl leading-8 font-semibold text-ink">{title}</h1>
        {subtitle && <p className="mt-2 max-w-[65ch] text-sm text-ink-muted">{subtitle}</p>}
      </div>
      {actions && <div className="flex flex-wrap gap-2">{actions}</div>}
    </header>
  );
}

const BADGE_TONES = {
  neutral: "border-line text-ink-muted",
  accent: "border-accent/50 text-accent",
};

export function Badge({ children, tone = "neutral" }: { children: ReactNode; tone?: keyof typeof BADGE_TONES }) {
  return (
    <span className={cx("inline-flex h-6 items-center gap-1 rounded-md border px-2 text-xs font-semibold", BADGE_TONES[tone])}>
      {children}
    </span>
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-flex h-6 min-w-6 items-center justify-center rounded border border-line-strong px-1 font-sans text-xs font-semibold text-ink">
      {children}
    </kbd>
  );
}

/** A callout for information, a warning or an error. */
export function Note({
  tone = "info",
  icon: Icon,
  children,
  className = "",
}: {
  tone?: "info" | "warn" | "ok" | "error";
  icon?: LucideIcon;
  children: ReactNode;
  className?: string;
}) {
  const tones = {
    info: "border-line text-ink-muted",
    warn: "border-line-strong text-ink",
    ok: "border-accent/50 text-ink",
    error: "border-danger/60 text-ink",
  };
  return (
    <div className={cx("flex max-w-[65ch] gap-3 rounded-lg border px-4 py-3 text-sm", tones[tone], className)}>
      {Icon && (
        <span className="grid h-5 shrink-0 place-items-center">
          <Icon size={16} className={tone === "error" ? "text-danger" : tone === "ok" ? "text-accent" : "text-ink-muted"} />
        </span>
      )}
      <div className="min-w-0">{children}</div>
    </div>
  );
}

export type StatusTone = "ok" | "warn" | "idle" | "off";

const DOT: Record<StatusTone, string> = {
  ok: "bg-accent",
  warn: "bg-danger",
  idle: "bg-ink-muted animate-pulse",
  off: "bg-line-strong",
};

export function StatusDot({ tone, className = "" }: { tone: StatusTone; className?: string }) {
  return <span className={cx("inline-block size-2 shrink-0 rounded-full", DOT[tone], className)} />;
}
