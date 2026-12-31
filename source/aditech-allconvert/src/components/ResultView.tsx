import { CheckCircle2, FolderOpen, X, XCircle } from "lucide-react";
import { useEffect, type ReactNode } from "react";
import { useI18n, type Key } from "../i18n";
import { api, formatBytes, formatDuration } from "../services/api";
import type { Analysis, CompareResult, DupReport, FolderReport, JobInfo } from "../types";
import { AnalysisView } from "./AnalysisView";
import { baseName, explain, useApp } from "./tool";
import { cx } from "./ui";

/** Every kind of job puts its own shape in `result`: these say which one it really is. */
const obj = (r: unknown): Record<string, unknown> => (r && typeof r === "object" ? (r as Record<string, unknown>) : {});
export const isAnalysis = (r: unknown): r is Analysis => typeof obj(r).sha256 === "string" && !!obj(r).detected;
export const isFolder = (r: unknown): r is FolderReport => Array.isArray(obj(r).children) && Array.isArray(obj(r).largest);
export const isDup = (r: unknown): r is DupReport => Array.isArray(obj(r).groups);
export const isCompare = (r: unknown): r is CompareResult => typeof obj(r).identical === "boolean" && typeof obj(r).sha256_a === "string";

/** The files a job made (some tools list them, the others only name the first one). */
export function outputsOf(j: JobInfo): string[] {
  const list = obj(j.result).files;
  const files = Array.isArray(list) ? list.filter((x): x is string => typeof x === "string" && x !== "") : [];
  return files.length ? files : j.output ? [j.output] : [];
}

/** Opens the right view for any finished job. */
export function ResultView({ j, onClose }: { j: JobInfo; onClose: () => void }) {
  if (isAnalysis(j.result)) return <AnalysisView a={j.result} onClose={onClose} />;
  return <JobDrawer j={j} onClose={onClose} />;
}

function Line({ k, v }: { k: string; v: ReactNode }) {
  return (
    <div className="grid grid-cols-[140px_1fr] items-start gap-3 border-b border-ink-800 py-2.5 last:border-0">
      <div className="text-xs text-ink-400">{k}</div>
      <div className="selectable break-all text-sm">{v}</div>
    </div>
  );
}

function FileRow({ path, note }: { path: string; note?: string }) {
  const { t } = useI18n();
  const { toast } = useApp();
  return (
    <li className="flex items-center gap-3 rounded-lg bg-ink-850 px-3 py-2 text-sm">
      <span className="selectable min-w-0 flex-1 truncate" title={path}>{baseName(path) || path}</span>
      {note && <span className="shrink-0 text-xs text-ink-400">{note}</span>}
      <button className="shrink-0 rounded p-1 text-ink-400 hover:bg-ink-700 hover:text-gold-300" title={t("common.show_in_folder")} aria-label={t("common.show_in_folder")} onClick={() => api.reveal(path).catch((e) => toast(false, explain(t, String(e)).text))}>
        <FolderOpen size={15} />
      </button>
    </li>
  );
}

const SHOWN = 200;

function JobDrawer({ j, onClose }: { j: JobInfo; onClose: () => void }) {
  const { t, locale } = useI18n();
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  const r = j.result;
  const files = isFolder(r) || isDup(r) || isCompare(r) ? [] : outputsOf(j);
  const ratio = j.bytes_in > 0 && j.bytes_out > 0 ? (j.bytes_out / j.bytes_in - 1) * 100 : 0;
  return (
    <div className="fixed inset-0 z-40 flex justify-end bg-black/50" onClick={onClose}>
      <aside className="h-full w-full max-w-xl overflow-y-auto border-l border-ink-700 bg-ink-900 p-6 shadow-2xl animate-fade-in" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true" aria-label={t("tool.results")}>
        <div className="mb-5 flex items-start gap-3">
          <div className="min-w-0 flex-1">
            <div className="text-xs uppercase tracking-widest text-gold-500">{t("tool.results")} · {t(`tool.${j.tool}` as Key)}</div>
            <h2 className="selectable mt-1 break-all text-lg font-semibold">{j.title}</h2>
          </div>
          <button className="rounded-lg p-2 text-ink-400 hover:bg-ink-800 hover:text-ink-100" onClick={onClose} aria-label={t("common.close")}>
            <X size={18} />
          </button>
        </div>

        {isCompare(r) && <CompareView r={r} />}
        {isDup(r) && (
          <>
            <p className="mb-3 text-sm">{r.groups.length ? t("fm.dup_found", { n: r.groups.length, size: formatBytes(r.wasted) }) : t("fm.no_dups", { n: r.scanned })}</p>
            <div className="space-y-3">
              {r.groups.slice(0, SHOWN).map((g) => (
                <ul key={g.hash} className="space-y-1 rounded-xl border border-ink-800 p-2">
                  {g.files.map((p) => <FileRow key={p} path={p} note={formatBytes(g.size)} />)}
                </ul>
              ))}
            </div>
          </>
        )}
        {isFolder(r) && (
          <>
            <p className="mb-3 text-sm">{t("fm.size_total", { size: formatBytes(r.total), n: r.files.toLocaleString(locale) })}</p>
            <ul className="space-y-1.5">{r.children.slice(0, SHOWN).map((c) => <FileRow key={c.path + c.name} path={c.path || c.name} note={formatBytes(c.size)} />)}</ul>
          </>
        )}
        {files.length > 0 && <ul className="space-y-1.5">{files.slice(0, SHOWN).map((f) => <FileRow key={f} path={f} />)}</ul>}
        {files.length > SHOWN && <p className="mt-2 text-xs text-ink-400">{t("fm.n_files", { n: files.length.toLocaleString(locale) })}</p>}

        <div className="mt-5 rounded-xl border border-ink-800 bg-ink-850 px-4">
          {j.bytes_out > 0 && (
            <Line k={t("analysis.size")} v={<>{j.bytes_in > 0 && `${formatBytes(j.bytes_in)} → `}{formatBytes(j.bytes_out)}{Math.abs(ratio) >= 0.5 && ` (${ratio > 0 ? "+" : ""}${ratio.toFixed(0)}%)`}</>} />
          )}
          <Line k={t("history.time")} v={formatDuration(j.finished - j.started)} />
          <Line k={t("history.when")} v={new Date(j.finished).toLocaleString(locale)} />
          {j.input && <Line k={t("history.file")} v={j.input} />}
        </div>
      </aside>
    </div>
  );
}

export function CompareView({ r }: { r: CompareResult }) {
  const { t } = useI18n();
  return (
    <>
      <div className={cx("flex items-center gap-2 rounded-lg px-3 py-2.5 font-medium", r.identical ? "bg-emerald-500/15 text-emerald-200" : "bg-amber-500/15 text-amber-100")}>
        {r.identical ? <CheckCircle2 size={18} /> : <XCircle size={18} />}
        {r.identical ? t("fm.identical") : t("fm.different", { at: r.first_difference ?? 0 })}
      </div>
      <div className="mt-3 grid grid-cols-1 gap-2 text-xs sm:grid-cols-2">
        <div className="rounded-lg bg-ink-850 p-3"><div className="text-ink-400">A · {formatBytes(r.size_a)}</div><code className="selectable break-all">{r.sha256_a}</code></div>
        <div className="rounded-lg bg-ink-850 p-3"><div className="text-ink-400">B · {formatBytes(r.size_b)}</div><code className="selectable break-all">{r.sha256_b}</code></div>
      </div>
      {r.text_diff && (
        <>
          <div className="mt-3 text-sm"><span className="text-emerald-300">+{r.lines_added}</span> <span className="ml-2 text-red-300">−{r.lines_removed}</span></div>
          <pre className="selectable mt-2 max-h-96 overflow-auto rounded-lg bg-ink-850 p-3 text-xs leading-relaxed">
            {r.text_diff.split("\n").map((l, i) => <div key={i} className={l.startsWith("+") ? "text-emerald-300" : l.startsWith("-") ? "text-red-300" : l.startsWith("@@") ? "text-gold-400" : "text-ink-300"}>{l}</div>)}
          </pre>
        </>
      )}
    </>
  );
}
