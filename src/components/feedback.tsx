// Toasts, modals and confirmation dialogs, usable from outside components.
import { useEffect, useRef, useSyncExternalStore, type ReactNode } from "react";
import { CircleAlert, CircleCheck, X } from "lucide-react";
import { Button, cx, IconButton } from "./ui";

// --- Toasts ------------------------------------------------------------------------------

interface ToastItem {
  id: number;
  message: string;
  tone: "error" | "info";
}

let toasts: ToastItem[] = [];
let nextToastId = 0;
const toastListeners = new Set<() => void>();
const emitToasts = () => toastListeners.forEach((l) => l());

export function toast(message: string, tone: ToastItem["tone"] = "error") {
  const id = ++nextToastId;
  toasts = [...toasts, { id, message, tone }].slice(-4);
  emitToasts();
  window.setTimeout(() => dismiss(id), tone === "error" ? 6000 : 3600);
}

function dismiss(id: number) {
  toasts = toasts.filter((t) => t.id !== id);
  emitToasts();
}

/** Runs a backend command and shows the error, if any. */
export function run<T>(promise: Promise<T>): Promise<T | undefined> {
  return promise.catch((e) => {
    toast(String(e));
    return undefined;
  });
}

export function Toaster() {
  const list = useSyncExternalStore(
    (cb) => {
      toastListeners.add(cb);
      return () => toastListeners.delete(cb);
    },
    () => toasts,
  );
  return (
    <div className="pointer-events-none fixed right-4 bottom-16 z-50 flex w-96 flex-col gap-2" role="status" aria-live="polite">
      {list.map((t) => {
        const Icon = t.tone === "error" ? CircleAlert : CircleCheck;
        return (
          <div
            key={t.id}
            className={cx(
              "animate-fade-in pointer-events-auto flex items-center gap-3 rounded-xl border bg-bg py-1 pr-1 pl-4 text-sm text-ink shadow-2xl shadow-black/70",
              t.tone === "error" ? "border-danger/60" : "border-line-strong",
            )}
          >
            <Icon size={16} className={cx("shrink-0", t.tone === "error" ? "text-danger" : "text-accent")} />
            <span className="min-w-0 flex-1 py-2">{t.message}</span>
            <IconButton icon={X} label="Dismiss" size={16} onClick={() => dismiss(t.id)} />
          </div>
        );
      })}
    </div>
  );
}

// --- Modal ---------------------------------------------------------------------

export function Modal({
  title,
  subtitle,
  onClose,
  children,
  footer,
  width = "w-[440px]",
}: {
  title: string;
  subtitle?: ReactNode;
  onClose: () => void;
  children?: ReactNode;
  footer?: ReactNode;
  width?: string;
}) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/70" onClick={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={cx("animate-fade-in rounded-2xl border border-line-strong bg-bg shadow-2xl shadow-black", width)}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-start justify-between gap-4 py-4 pr-4 pl-6">
          <div className="pt-2">
            <h2 className="text-base font-semibold">{title}</h2>
            {subtitle && <p className="mt-2 max-w-[65ch] text-sm text-ink-muted">{subtitle}</p>}
          </div>
          <IconButton icon={X} label="Close" onClick={onClose} />
        </div>
        {children !== undefined && <div className="px-6 pb-6">{children}</div>}
        {footer && <div className="flex justify-end gap-2 border-t border-line px-6 py-4">{footer}</div>}
      </div>
    </div>
  );
}

// --- Confirmation ----------------------------------------------------------------------------

interface ConfirmRequest {
  title: string;
  message: string;
  confirmLabel?: string;
  danger?: boolean;
  resolve: (ok: boolean) => void;
}

let pending: ConfirmRequest | null = null;
const dialogListeners = new Set<() => void>();
const emitDialog = () => dialogListeners.forEach((l) => l());

export function confirmDialog(options: Omit<ConfirmRequest, "resolve">): Promise<boolean> {
  pending?.resolve(false);
  return new Promise((resolve) => {
    pending = { ...options, resolve };
    emitDialog();
  });
}

function close(ok: boolean) {
  pending?.resolve(ok);
  pending = null;
  emitDialog();
}

export function DialogHost() {
  const request = useSyncExternalStore(
    (cb) => {
      dialogListeners.add(cb);
      return () => dialogListeners.delete(cb);
    },
    () => pending,
  );
  const confirmRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (request) confirmRef.current?.focus();
  }, [request]);

  if (!request) return null;
  return (
    <Modal
      title={request.title}
      subtitle={request.message}
      onClose={() => close(false)}
      width="w-[440px]"
      footer={
        <>
          <Button variant="quiet" onClick={() => close(false)}>
            Cancel
          </Button>
          <Button ref={confirmRef} variant={request.danger ? "danger" : "primary"} onClick={() => close(true)}>
            {request.confirmLabel ?? "Confirm"}
          </Button>
        </>
      }
    />
  );
}
