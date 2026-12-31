import { AlertTriangle, CheckCircle2, Copy, FolderOpen, HelpCircle, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api, formatBytes } from "../services/api";
import { useI18n, type Key } from "../i18n";
import type { Analysis } from "../types";
import { explain, useApp } from "./tool";
import { Button, cx } from "./ui";

function Row({ k, v, mono, copy }: { k: string; v: string; mono?: boolean; copy?: boolean }) {
  const { t } = useI18n();
  const [ok, setOk] = useState(false);
  return (
    <div className="grid grid-cols-[140px_1fr_auto] items-start gap-3 border-b border-ink-800 py-2.5 last:border-0">
      <div className="text-xs text-ink-400">{k}</div>
      <div className={cx("selectable break-all text-sm", mono && "font-mono text-[12.5px]")}>{v}</div>
      {copy ? (
        <button
          className="rounded p-1 text-ink-400 hover:bg-ink-700 hover:text-gold-300"
          title={t("common.copy")}
          aria-label={t("common.copy")}
          onClick={() => navigator.clipboard.writeText(v).then(() => (setOk(true), setTimeout(() => setOk(false), 1200)))}
        >
          {ok ? <CheckCircle2 size={14} className="text-emerald-400" /> : <Copy size={14} />}
        </button>
      ) : (
        <span />
      )}
    </div>
  );
}

export function AnalysisView({ a, onClose }: { a: Analysis; onClose: () => void }) {
  const { t, locale } = useI18n();
  const { toast } = useApp();
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  const date = (ms: number) => (ms > 0 ? new Date(ms).toLocaleString(locale) : "–");
  const states = {
    ok: { icon: <CheckCircle2 size={16} />, cls: "text-emerald-300 bg-emerald-500/10 border-emerald-500/30", text: t("analysis.integrity_ok") },
    damaged: { icon: <AlertTriangle size={16} />, cls: "text-red-300 bg-red-500/10 border-red-500/30", text: t(`integrity.${a.integrity_note}` as Key) },
    unchecked: { icon: <HelpCircle size={16} />, cls: "text-ink-300 bg-ink-800 border-ink-700", text: t("analysis.integrity_unchecked") },
  };
  const integ = states[a.integrity] ?? states.unchecked;
  return (
    <div className="fixed inset-0 z-40 flex justify-end bg-black/50" onClick={onClose}>
      <aside className="h-full w-full max-w-xl overflow-y-auto border-l border-ink-700 bg-ink-900 p-6 shadow-2xl animate-fade-in" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true" aria-label={t("analysis.title")}>
        <div className="mb-5 flex items-start gap-3">
          <div className="min-w-0 flex-1">
            <div className="text-xs uppercase tracking-widest text-gold-500">{t("analysis.title")}</div>
            <h2 className="selectable mt-1 break-all text-lg font-semibold">{a.name}</h2>
          </div>
          <button className="rounded-lg p-2 text-ink-400 hover:bg-ink-800 hover:text-ink-100" onClick={onClose} aria-label={t("common.close")}>
            <X size={18} />
          </button>
        </div>
        <div className={cx("mb-3 flex items-center gap-2 rounded-xl border px-4 py-3 text-sm", integ.cls)}>
          {integ.icon}
          {integ.text}
        </div>
        {a.detected.mismatch && (
          <div className="mb-3 flex items-start gap-2 rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-3 text-sm text-amber-200">
            <AlertTriangle size={16} className="mt-0.5 shrink-0" />
            {t("analysis.mismatch", { name: a.detected.name_ext.toUpperCase() || "?", real: a.detected.real_ext.toUpperCase() })}
          </div>
        )}
        <div className="rounded-xl border border-ink-800 bg-ink-850 px-4">
          <Row k={t("analysis.real_type")} v={a.detected.real_ext ? `${a.detected.real_ext.toUpperCase()} · ${a.detected.mime}` : t("analysis.unknown")} />
          <Row k={t("analysis.category")} v={t(`cat.${a.detected.category}` as Key)} />
          <Row k={t("analysis.size")} v={`${formatBytes(a.size, 2)} (${a.size.toLocaleString(locale)} ${t("analysis.bytes")})`} />
          {a.width != null && a.height != null && <Row k={t("analysis.dimensions")} v={`${a.width} × ${a.height} px`} />}
          <Row k={t("analysis.modified")} v={date(a.modified)} />
          <Row k={t("analysis.created")} v={date(a.created)} />
          <Row k={t("analysis.attributes")} v={[a.readonly && t("analysis.readonly"), a.hidden && t("analysis.hidden")].filter(Boolean).join(", ") || "–"} />
          <Row k={t("analysis.location")} v={a.path} copy />
        </div>
        <h3 className="mb-2 mt-5 text-sm font-semibold text-ink-300">{t("analysis.hashes")}</h3>
        <div className="rounded-xl border border-ink-800 bg-ink-850 px-4">
          <Row k="MD5" v={a.md5} mono copy />
          <Row k="SHA-1" v={a.sha1} mono copy />
          <Row k="SHA-256" v={a.sha256} mono copy />
        </div>
        <div className="mt-5">
          <Button onClick={() => api.reveal(a.path).catch((e) => toast(false, explain(t, String(e)).text))}>
            <FolderOpen size={15} /> {t("common.show_in_folder")}
          </Button>
        </div>
      </aside>
    </div>
  );
}
