import type { ButtonHTMLAttributes, ReactNode } from "react";
import { useEffect } from "react";
import { useI18n } from "../i18n";
import type { JobStatus } from "../types";

export function cx(...c: (string | false | null | undefined)[]) {
  return c.filter(Boolean).join(" ");
}

export function Card({ title, action, children, className }: { title?: ReactNode; action?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section className={cx("rounded-2xl border border-ink-700/70 bg-ink-900/80 p-5 animate-fade-in", className)}>
      {(title || action) && (
        <header className="mb-4 flex items-center justify-between gap-3">
          {title && <h2 className="text-[15px] font-semibold tracking-wide text-ink-100">{title}</h2>}
          {action}
        </header>
      )}
      {children}
    </section>
  );
}

type Variant = "gold" | "ghost" | "danger" | "outline";
export function Button({ variant = "outline", className, children, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant }) {
  const styles: Record<Variant, string> = {
    gold: "bg-gold-500 text-ink-950 hover:bg-gold-400 font-semibold shadow-[0_0_0_1px_rgba(0,0,0,.2)]",
    outline: "border border-ink-600 text-ink-100 hover:border-gold-500/70 hover:text-gold-300",
    ghost: "text-ink-300 hover:bg-ink-800 hover:text-ink-100",
    danger: "border border-red-500/40 text-red-300 hover:bg-red-500/10",
  };
  return (
    <button
      {...rest}
      className={cx("inline-flex items-center gap-2 rounded-lg px-3.5 py-2 text-sm transition-colors disabled:cursor-not-allowed disabled:opacity-40", styles[variant], className)}
    >
      {children}
    </button>
  );
}

export function Progress({ value, status }: { value: number; status: JobStatus }) {
  const color = status === "failed" ? "bg-red-500" : status === "cancelled" ? "bg-ink-400" : status === "completed" ? "bg-emerald-500" : "bg-gold-500";
  return (
    <div className="h-1.5 w-full overflow-hidden rounded-full bg-ink-700" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(value * 100)}>
      <div className={cx("h-full rounded-full transition-[width] duration-200", color)} style={{ width: `${Math.max(2, value * 100)}%` }} />
    </div>
  );
}

export function StatusBadge({ status }: { status: JobStatus }) {
  const { t } = useI18n();
  const map: Record<JobStatus, string> = {
    waiting: "bg-ink-700 text-ink-300",
    processing: "bg-gold-500/15 text-gold-300",
    completed: "bg-emerald-500/15 text-emerald-300",
    failed: "bg-red-500/15 text-red-300",
    cancelled: "bg-ink-700 text-ink-400",
  };
  return <span className={cx("rounded-md px-2 py-0.5 text-[11px] font-medium uppercase tracking-wider", map[status])}>{t(`status.${status}`)}</span>;
}

export function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={cx("relative h-6 w-11 shrink-0 rounded-full transition-colors", checked ? "bg-gold-500" : "bg-ink-600")}
    >
      <span className={cx("absolute left-0 top-0.5 h-5 w-5 rounded-full bg-white shadow transition-transform", checked ? "translate-x-[22px]" : "translate-x-[2px]")} />
    </button>
  );
}

export function Empty({ icon, text }: { icon: ReactNode; text: string }) {
  return (
    <div className="flex flex-col items-center justify-center gap-2 py-8 text-center text-sm text-ink-400">
      <div className="text-ink-600">{icon}</div>
      {text}
    </div>
  );
}

export function Confirm({ open, title, body, confirm, onConfirm, onCancel }: { open: boolean; title: string; body: string; confirm: string; onConfirm: () => void; onCancel: () => void }) {
  const { t } = useI18n();
  useEffect(() => {
    if (!open) return;
    const k = (e: KeyboardEvent) => e.key === "Escape" && onCancel();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [open, onCancel]);
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-6" onClick={onCancel}>
      <div className="w-full max-w-md rounded-2xl border border-ink-700 bg-ink-850 p-6 shadow-2xl animate-fade-in" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true">
        <h3 className="text-lg font-semibold">{title}</h3>
        <p className="mt-2 text-sm text-ink-300">{body}</p>
        <div className="mt-6 flex justify-end gap-2">
          <Button variant="ghost" onClick={onCancel}>{t("common.cancel")}</Button>
          <Button variant="danger" onClick={onConfirm}>{confirm}</Button>
        </div>
      </div>
    </div>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 border-b border-ink-800 py-3.5 last:border-0">
      <div className="min-w-0">
        <div className="text-sm text-ink-100">{label}</div>
        {hint && <div className="mt-0.5 text-xs text-ink-400">{hint}</div>}
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </div>
  );
}

export const inputCls = "rounded-lg border border-ink-600 bg-ink-850 px-3 py-2 text-sm text-ink-100 outline-none focus:border-gold-500";
/** select styled the same on WebView2 and WebKit (native popups ignore dark colours otherwise) */
export const selectCls = "select-arrow appearance-none rounded-lg border border-ink-600 bg-ink-850 py-2 pl-3 pr-9 text-sm text-ink-100 outline-none focus:border-gold-500";
