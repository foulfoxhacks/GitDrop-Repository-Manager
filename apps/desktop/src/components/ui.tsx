// SPDX-License-Identifier: Apache-2.0
// Reusable, accessible UI primitives.
import { useEffect, useRef, useState, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes, type TextareaHTMLAttributes } from "react";
import { createPortal } from "react-dom";
import { Loader2, X, type LucideIcon } from "lucide-react";
import { cls } from "../lib/format";

type Variant = "primary" | "secondary" | "ghost" | "danger";

export function Button({ variant = "secondary", icon: Icon, loading, children, className, size = "md", ...p }: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; icon?: LucideIcon; loading?: boolean; size?: "sm" | "md" }) {
  const v: Record<Variant, string> = {
    primary: "bg-accent text-on-accent hover:bg-accent-hover border-transparent",
    secondary: "bg-surface2 text-fg hover:border-accent/60 border-line",
    ghost: "bg-transparent text-fg hover:bg-surface2 border-transparent",
    danger: "bg-err/15 text-err hover:bg-err/25 border-err/40",
  };
  return (
    <button
      {...p}
      disabled={p.disabled || loading}
      className={cls(
        "inline-flex items-center justify-center gap-1.5 rounded-md border font-medium transition-colors disabled:opacity-45 disabled:cursor-not-allowed whitespace-nowrap",
        size === "sm" ? "h-7 px-2 text-xs" : "h-8 px-3 text-[13px]",
        v[variant],
        className,
      )}
    >
      {loading ? <Loader2 size={14} className="animate-spin" /> : Icon ? <Icon size={14} /> : null}
      {children}
    </button>
  );
}

export function IconButton({ icon: Icon, label, active, className, size = 16, ...p }: ButtonHTMLAttributes<HTMLButtonElement> & { icon: LucideIcon; label: string; active?: boolean; size?: number }) {
  return (
    <button
      {...p}
      aria-label={label}
      title={p.title ?? label}
      className={cls(
        "inline-flex h-7 w-7 items-center justify-center rounded-md text-muted transition-colors hover:bg-surface2 hover:text-fg disabled:opacity-40 disabled:cursor-not-allowed",
        active && "bg-surface2 text-fg",
        className,
      )}
    >
      <Icon size={size} />
    </button>
  );
}

export function Input({ className, ...p }: InputHTMLAttributes<HTMLInputElement>) {
  return <input {...p} className={cls("h-8 w-full rounded-md border border-line bg-bg px-2.5 text-[13px] text-fg placeholder:text-muted/70 focus:border-accent focus:outline-none", className)} />;
}

export function TextArea({ className, ...p }: TextareaHTMLAttributes<HTMLTextAreaElement>) {
  return <textarea {...p} className={cls("w-full rounded-md border border-line bg-bg px-2.5 py-2 text-[13px] text-fg placeholder:text-muted/70 focus:border-accent focus:outline-none", className)} />;
}

export function Select({ className, children, ...p }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select {...p} className={cls("h-8 rounded-md border border-line bg-bg px-2 text-[13px] text-fg focus:border-accent focus:outline-none", className)}>
      {children}
    </select>
  );
}

export function Checkbox({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: ReactNode; disabled?: boolean }) {
  return (
    <label className={cls("inline-flex cursor-pointer items-center gap-2 text-[13px]", disabled && "opacity-50 cursor-not-allowed")}>
      <input type="checkbox" className="h-3.5 w-3.5 accent-[var(--gd-accent)]" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
      <span>{label}</span>
    </label>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="block space-y-1">
      <span className="text-xs font-medium text-muted">{label}</span>
      {children}
      {hint && <span className="block text-[11px] text-muted/80">{hint}</span>}
    </label>
  );
}

export function Badge({ children, tone = "muted", className }: { children: ReactNode; tone?: "muted" | "accent" | "ok" | "warn" | "err"; className?: string }) {
  const t = {
    muted: "bg-surface2 text-muted border-line",
    accent: "bg-accent/15 text-accent border-accent/30",
    ok: "bg-ok/15 text-ok border-ok/30",
    warn: "bg-warn/15 text-warn border-warn/30",
    err: "bg-err/15 text-err border-err/30",
  }[tone];
  return <span className={cls("inline-flex items-center gap-1 rounded border px-1.5 py-px text-[11px] font-medium", t, className)}>{children}</span>;
}

export function Spinner({ size = 16 }: { size?: number }) {
  return <Loader2 size={size} className="animate-spin text-muted" aria-label="Loading" />;
}

export function Skeleton({ rows = 6 }: { rows?: number }) {
  return (
    <div className="space-y-2 p-3" aria-busy="true">
      {Array.from({ length: rows }).map((_, i) => (
        <div key={i} className="skeleton h-5" style={{ width: `${60 + ((i * 37) % 40)}%` }} />
      ))}
    </div>
  );
}

export function Empty({ icon: Icon, title, children, action }: { icon: LucideIcon; title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex h-full min-h-48 flex-col items-center justify-center gap-2 p-6 text-center">
      <div className="mb-1 rounded-xl bg-surface2 p-3 text-muted">
        <Icon size={26} />
      </div>
      <div className="text-sm font-semibold">{title}</div>
      {children && <div className="max-w-md text-xs text-muted">{children}</div>}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

export function ErrorBox({ error, onRetry }: { error: string; onRetry?: () => void }) {
  return (
    <div className="m-3 rounded-md border border-err/40 bg-err/10 p-3 text-xs text-err">
      <div className="selectable whitespace-pre-wrap break-words">{error}</div>
      {onRetry && (
        <Button size="sm" className="mt-2" onClick={onRetry}>
          Try again
        </Button>
      )}
    </div>
  );
}

export function Panel({ title, actions, children, className }: { title?: ReactNode; actions?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section className={cls("rounded-lg border border-line bg-surface", className)}>
      {(title || actions) && (
        <header className="flex items-center justify-between gap-2 border-b border-line px-3 py-2">
          <h3 className="text-[13px] font-semibold">{title}</h3>
          <div className="flex items-center gap-1">{actions}</div>
        </header>
      )}
      {children}
    </section>
  );
}

export function Header({ title, subtitle, actions }: { title: ReactNode; subtitle?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="flex min-h-12 flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-2">
      <div className="min-w-0">
        <h2 className="truncate text-[15px] font-semibold">{title}</h2>
        {subtitle && <div className="truncate text-xs text-muted">{subtitle}</div>}
      </div>
      <div className="flex flex-wrap items-center gap-1.5">{actions}</div>
    </div>
  );
}

export function Tabs<T extends string>({ tabs, value, onChange }: { tabs: { id: T; label: string; count?: number }[]; value: T; onChange: (t: T) => void }) {
  return (
    <div role="tablist" className="flex gap-1 border-b border-line px-3">
      {tabs.map((t) => (
        <button
          key={t.id}
          role="tab"
          aria-selected={value === t.id}
          onClick={() => onChange(t.id)}
          className={cls("relative -mb-px border-b-2 px-2.5 py-2 text-[13px] transition-colors", value === t.id ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg")}
        >
          {t.label}
          {t.count !== undefined && <span className="ml-1.5 rounded bg-surface2 px-1 text-[11px] text-muted">{t.count}</span>}
        </button>
      ))}
    </div>
  );
}

export function Modal({ open, onClose, title, children, footer, width = 520 }: { open: boolean; onClose: () => void; title: ReactNode; children: ReactNode; footer?: ReactNode; width?: number }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const prev = document.activeElement as HTMLElement | null;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    setTimeout(() => ref.current?.querySelector<HTMLElement>("input,textarea,select,button[data-autofocus]")?.focus(), 10);
    return () => {
      window.removeEventListener("keydown", onKey);
      prev?.focus?.();
    };
  }, [open]);
  if (!open) return null;
  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={ref} role="dialog" aria-modal="true" className="flex max-h-[88vh] w-full flex-col rounded-xl border border-line bg-surface shadow-2xl" style={{ maxWidth: width }}>
        <div className="flex items-center justify-between border-b border-line px-4 py-3">
          <div className="text-[14px] font-semibold">{title}</div>
          <IconButton icon={X} label="Close" onClick={onClose} />
        </div>
        <div className="min-h-0 flex-1 overflow-auto px-4 py-3">{children}</div>
        {footer && <div className="flex justify-end gap-2 border-t border-line px-4 py-3">{footer}</div>}
      </div>
    </div>,
    document.body,
  );
}

interface ConfirmOpts { title: string; body: ReactNode; confirm?: string; danger?: boolean; requireText?: string }
let confirmImpl: ((o: ConfirmOpts) => Promise<boolean>) | null = null;
/** Promise-based confirmation dialog for destructive actions. */
export const confirmDialog = (o: ConfirmOpts) => (confirmImpl ? confirmImpl(o) : Promise.resolve(window.confirm(o.title)));

interface PromptOpts { title: string; label: string; initial?: string; placeholder?: string; confirm?: string; validate?: (v: string) => string | null }
let promptImpl: ((o: PromptOpts) => Promise<string | null>) | null = null;
export const promptDialog = (o: PromptOpts) => (promptImpl ? promptImpl(o) : Promise.resolve(window.prompt(o.title, o.initial)));

export function DialogHost() {
  const [c, setC] = useState<(ConfirmOpts & { resolve: (b: boolean) => void }) | null>(null);
  const [p, setP] = useState<(PromptOpts & { resolve: (v: string | null) => void }) | null>(null);
  const [typed, setTyped] = useState("");
  const [value, setValue] = useState("");
  useEffect(() => {
    confirmImpl = (o) => new Promise((resolve) => { setTyped(""); setC({ ...o, resolve }); });
    promptImpl = (o) => new Promise((resolve) => { setValue(o.initial ?? ""); setP({ ...o, resolve }); });
    return () => { confirmImpl = null; promptImpl = null; };
  }, []);
  const closeC = (v: boolean) => { c?.resolve(v); setC(null); };
  const closeP = (v: string | null) => { p?.resolve(v); setP(null); };
  const err = p?.validate ? p.validate(value) : null;
  return (
    <>
      <Modal
        open={!!c}
        onClose={() => closeC(false)}
        title={c?.title}
        footer={
          <>
            <Button onClick={() => closeC(false)}>Cancel</Button>
            <Button data-autofocus variant={c?.danger ? "danger" : "primary"} disabled={!!c?.requireText && typed !== c.requireText} onClick={() => closeC(true)}>
              {c?.confirm ?? "Confirm"}
            </Button>
          </>
        }
      >
        <div className="space-y-3 text-[13px]">
          <div>{c?.body}</div>
          {c?.requireText && (
            <Field label={`Type "${c.requireText}" to confirm`}>
              <Input value={typed} onChange={(e) => setTyped(e.target.value)} />
            </Field>
          )}
        </div>
      </Modal>
      <Modal
        open={!!p}
        onClose={() => closeP(null)}
        title={p?.title}
        width={440}
        footer={
          <>
            <Button onClick={() => closeP(null)}>Cancel</Button>
            <Button variant="primary" disabled={!value.trim() || !!err} onClick={() => closeP(value.trim())}>
              {p?.confirm ?? "OK"}
            </Button>
          </>
        }
      >
        <form onSubmit={(e) => { e.preventDefault(); if (value.trim() && !err) closeP(value.trim()); }}>
          <Field label={p?.label ?? ""} hint={err ? <span className="text-err">{err}</span> : undefined}>
            <Input value={value} placeholder={p?.placeholder} onChange={(e) => setValue(e.target.value)} />
          </Field>
        </form>
      </Modal>
    </>
  );
}

export interface MenuItem { label: string; icon?: LucideIcon; onClick?: () => void; danger?: boolean; disabled?: boolean | string; separator?: boolean; shortcut?: string }

export function ContextMenu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x, y });
  useEffect(() => {
    const el = ref.current;
    if (el) {
      const r = el.getBoundingClientRect();
      setPos({ x: Math.min(x, window.innerWidth - r.width - 8), y: Math.min(y, window.innerHeight - r.height - 8) });
    }
    const close = () => onClose();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("mousedown", close);
    window.addEventListener("blur", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("blur", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [x, y]);
  return createPortal(
    <div ref={ref} role="menu" className="fixed z-50 min-w-48 rounded-lg border border-line bg-surface py-1 shadow-2xl" style={{ left: pos.x, top: pos.y }} onMouseDown={(e) => e.stopPropagation()}>
      {items.map((it, i) =>
        it.separator ? (
          <div key={i} className="my-1 border-t border-line" />
        ) : (
          <button
            key={i}
            role="menuitem"
            disabled={!!it.disabled}
            title={typeof it.disabled === "string" ? it.disabled : undefined}
            onClick={() => { onClose(); it.onClick?.(); }}
            className={cls("flex w-full items-center gap-2 px-3 py-1.5 text-left text-[13px] hover:bg-surface2 disabled:opacity-40 disabled:hover:bg-transparent", it.danger && "text-err")}
          >
            {it.icon ? <it.icon size={14} /> : <span className="w-3.5" />}
            <span className="flex-1">{it.label}</span>
            {it.shortcut && <span className="text-[11px] text-muted">{it.shortcut}</span>}
          </button>
        ),
      )}
    </div>,
    document.body,
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return <kbd className="rounded border border-line bg-surface2 px-1 font-mono text-[10px] text-muted">{children}</kbd>;
}

export function StatusDot({ tone }: { tone: "ok" | "warn" | "err" | "muted" | "accent" }) {
  const c = { ok: "bg-ok", warn: "bg-warn", err: "bg-err", muted: "bg-muted", accent: "bg-accent" }[tone];
  return <span className={cls("inline-block h-2 w-2 shrink-0 rounded-full", c)} />;
}

/** Placeholder shown when a workspace is required. */
export function NeedsRepo({ children }: { children?: ReactNode }) {
  return <div className="p-6 text-sm text-muted">{children ?? "Open a Git repository to use this view."}</div>;
}
