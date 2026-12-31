// Building blocks shared by every converter page: file list, options, job list, engine banner.
import { open } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, CheckCircle2, Download, File as FileIcon, FolderOpen, Loader2, Plus, Trash2, X } from "lucide-react";
import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useI18n, type Key } from "../i18n";
import { api, formatBytes, formatDuration } from "../services/api";
import type { EngineStatus, JobInfo } from "../types";
import { Button, Card, cx, Empty, inputCls, Progress, selectCls, StatusBadge, Toggle } from "./ui";

// ------------------------------------------------------------------ app context

export interface AppCtx {
  jobs: JobInfo[];
  toast: (ok: boolean, text: string) => void;
  go: (page: string) => void;
}
export const AppContext = createContext<AppCtx>({ jobs: [], toast: () => {}, go: () => {} });
export const useApp = () => useContext(AppContext);

// ------------------------------------------------------------------ drop routing

type DropFn = (paths: string[]) => void;
let dropHandler: DropFn | null = null;
/** The page that is open receives dropped files (otherwise they go to the analyzer). */
export function useDropTarget(fn: DropFn) {
  const ref = useRef(fn);
  ref.current = fn;
  useEffect(() => {
    const h: DropFn = (p) => ref.current(p);
    dropHandler = h;
    return () => {
      if (dropHandler === h) dropHandler = null;
    };
  }, []);
}
export function routeDrop(paths: string[]): boolean {
  if (!dropHandler) return false;
  dropHandler(paths);
  return true;
}

// ------------------------------------------------------------------ errors

const KNOWN: Record<string, Key> = {
  pdf_password: "err.pdf_password",
  archive_password: "err.archive_password",
  archive_bomb: "err.archive_bomb",
  model_empty: "err.model_empty",
  model_damaged: "err.model_damaged",
  model_too_big: "err.model_too_big",
  preview_too_big: "err.model_too_big",
  dae_unsupported_blender: "err.dae_blender",
  midi_unsupported: "err.midi",
  winget_missing: "err.winget",
  need_two_files: "err.need_two",
  cancelled: "status.cancelled",
  timeout: "err.timeout",
  file_too_big_25mb: "err.too_big_25",
  not_a_volume: "err.not_volume",
  split_too_small: "err.split_small",
  too_many_files: "err.too_many",
  not_a_folder: "err.not_folder",
  file_gone: "err.file_gone",
};

/** Turns an engine error code into a sentence; returns the engine id when one is missing. */
export function explain(t: (k: Key, v?: Record<string, string | number>) => string, e: string): { text: string; engine?: string } {
  const s = String(e ?? "");
  const m = s.match(/^need_engine:([a-z0-9]+):?(.*)$/);
  if (m) return { text: t("err.need_engine", { engine: ENGINE_NAMES[m[1]] ?? m[1], what: m[2] || "" }), engine: m[1] };
  const head = s.split(/[: ]/)[0];
  if (KNOWN[head]) return { text: t(KNOWN[head]) };
  if (head === "unsupported_model" || head === "metadata_unsupported") return { text: t("err.unsupported", { what: s.split(":")[1] ?? "" }) };
  return { text: s };
}

export const ENGINE_NAMES: Record<string, string> = { ffmpeg: "FFmpeg", ffprobe: "FFmpeg", imagemagick: "ImageMagick", tesseract: "Tesseract OCR", libreoffice: "LibreOffice", blender: "Blender" };

// ------------------------------------------------------------------ engines

/** Shows a banner (with an Install button) for engines a tool needs and that are missing. */
export function EngineGate({ ids, note }: { ids: string[]; note?: Key }) {
  const { t } = useI18n();
  const { jobs } = useApp();
  const [list, setList] = useState<EngineStatus[] | null>(null);
  const installing = jobs.filter((j) => j.tool === "install" && (j.status === "processing" || j.status === "waiting"));
  const finished = jobs.filter((j) => j.tool === "install" && j.status === "completed").length;
  useEffect(() => {
    api.engines().then(setList).catch(() => setList([]));
  }, [finished]);
  if (!list) return null;
  const missing = ids.filter((id) => !list.find((e) => e.id === id)?.found).filter((id, _i, a) => !(id === "ffprobe" && a.includes("ffmpeg")));
  if (!missing.length) return null;
  return (
    <div className="flex flex-wrap items-center gap-3 rounded-xl border border-amber-500/30 bg-amber-500/5 px-4 py-3 text-sm">
      <AlertTriangle size={16} className="shrink-0 text-amber-300" />
      <span className="min-w-0 flex-1 text-amber-100">
        {t("engine.missing", { names: missing.map((m) => ENGINE_NAMES[m] ?? m).join(", ") })}
        {note && <span className="block text-xs text-amber-200/70">{t(note)}</span>}
      </span>
      {missing.map((id) => {
        const job = installing.find((j) => j.input === id);
        return (
          <Button key={id} variant="gold" disabled={!!job} onClick={() => api.installEngine(id)}>
            {job ? <Loader2 size={14} className="animate-spin" /> : <Download size={14} />}
            {job ? `${Math.round(job.progress * 100)}%` : t("engine.install", { name: ENGINE_NAMES[id] ?? id })}
          </Button>
        );
      })}
    </div>
  );
}

// ------------------------------------------------------------------ inputs

export function Opt({ label, hint, children, wide }: { label: string; hint?: string; children: ReactNode; wide?: boolean }) {
  return (
    <label className={cx("flex min-w-0 flex-col gap-1.5", wide && "sm:col-span-2")}>
      <span className="text-xs font-medium text-ink-300">{label}</span>
      {children}
      {hint && <span className="text-[11px] text-ink-500">{hint}</span>}
    </label>
  );
}

export function Sel<T extends string | number>({ value, onChange, options }: { value: T; onChange: (v: T) => void; options: [T, string][] }) {
  return (
    <select className={cx(selectCls, "w-full")} value={String(value)} onChange={(e) => onChange((typeof value === "number" ? Number(e.target.value) : e.target.value) as T)}>
      {options.map(([v, l]) => (
        <option key={String(v)} value={String(v)}>{l}</option>
      ))}
    </select>
  );
}

export function Num({ value, onChange, min, max, step, placeholder }: { value: number; onChange: (v: number) => void; min?: number; max?: number; step?: number; placeholder?: string }) {
  return <input type="number" className={cx(inputCls, "w-full")} value={Number.isFinite(value) ? value : 0} min={min} max={max} step={step ?? 1} placeholder={placeholder} onChange={(e) => onChange(e.target.value === "" ? 0 : Number(e.target.value))} />;
}

export function Txt({ value, onChange, placeholder, type }: { value: string; onChange: (v: string) => void; placeholder?: string; type?: string }) {
  return <input type={type ?? "text"} className={cx(inputCls, "w-full")} value={value} placeholder={placeholder} onChange={(e) => onChange(e.target.value)} spellCheck={false} />;
}

export function Slider({ value, onChange, min, max, suffix }: { value: number; onChange: (v: number) => void; min: number; max: number; suffix?: string }) {
  return (
    <div className="flex items-center gap-3">
      <input type="range" className="w-full accent-[#d4a72c]" min={min} max={max} value={value} onChange={(e) => onChange(Number(e.target.value))} />
      <span className="w-12 shrink-0 text-right text-sm tabular-nums text-ink-200">{value}{suffix}</span>
    </div>
  );
}

export function Check({ value, onChange, label }: { value: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <div className="flex items-center gap-3 py-1">
      <Toggle checked={value} onChange={onChange} label={label} />
      <span className="text-sm text-ink-200">{label}</span>
    </div>
  );
}

export function OutputDir({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const { t } = useI18n();
  return (
    <Opt label={t("opt.output_dir")} hint={value ? undefined : t("opt.output_dir_hint")} wide>
      <div className="flex gap-2">
        <input className={cx(inputCls, "min-w-0 flex-1")} value={value} placeholder={t("opt.same_folder")} onChange={(e) => onChange(e.target.value)} />
        <Button onClick={async () => { const d = await open({ directory: true }); if (typeof d === "string") onChange(d); }}><FolderOpen size={14} /></Button>
        {value && <Button variant="ghost" onClick={() => onChange("")}><X size={14} /></Button>}
      </div>
    </Opt>
  );
}

export function Tabs<T extends string>({ value, onChange, items }: { value: T; onChange: (v: T) => void; items: [T, string][] }) {
  return (
    <div className="flex flex-wrap gap-1 rounded-xl border border-ink-800 bg-ink-900/70 p-1" role="tablist">
      {items.map(([v, l]) => (
        <button key={v} role="tab" aria-selected={v === value} onClick={() => onChange(v)} className={cx("rounded-lg px-3.5 py-1.5 text-sm transition-colors", v === value ? "bg-gold-500 font-semibold text-ink-950" : "text-ink-300 hover:bg-ink-800 hover:text-ink-100")}>
          {l}
        </button>
      ))}
    </div>
  );
}

// ------------------------------------------------------------------ file list

export const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
export const extOf = (p: string) => (baseName(p).includes(".") ? baseName(p).split(".").pop()!.toLowerCase() : "");

export function useFiles(initial: string[] = []) {
  const [files, setFiles] = useState<string[]>(initial);
  const add = (p: string[]) => setFiles((v) => [...v, ...p.filter((x) => !v.includes(x))]);
  return { files, setFiles, add, remove: (p: string) => setFiles((v) => v.filter((x) => x !== p)), clear: () => setFiles([]) };
}

export function FileList({ files, onAdd, onRemove, onClear, exts, folders, thumbs, single, title, footer }: {
  files: string[];
  onAdd: (p: string[]) => void;
  onRemove: (p: string) => void;
  onClear: () => void;
  exts?: string[];
  folders?: boolean;
  thumbs?: boolean;
  single?: boolean;
  title?: string;
  footer?: ReactNode;
}) {
  const { t } = useI18n();
  useDropTarget((p) => onAdd(single ? p.slice(0, 1) : p));
  const pick = async (dir: boolean) => {
    const r = await open({ multiple: !single && !dir, directory: dir, filters: !dir && exts?.length ? [{ name: t("files.supported"), extensions: exts }, { name: t("files.all"), extensions: ["*"] }] : undefined });
    if (r) onAdd(Array.isArray(r) ? r : [r]);
  };
  return (
    <Card
      title={title ?? (files.length ? t("files.count", { n: files.length }) : t("files.title"))}
      action={
        <div className="flex gap-1">
          <Button onClick={() => pick(false)}><Plus size={14} />{t("files.add")}</Button>
          {folders && <Button onClick={() => pick(true)}><FolderOpen size={14} />{t("files.add_folder")}</Button>}
          {files.length > 0 && <Button variant="ghost" onClick={onClear}><Trash2 size={14} /></Button>}
        </div>
      }
    >
      {files.length === 0 ? (
        <button onClick={() => pick(false)} className="flex w-full flex-col items-center gap-2 rounded-xl border-2 border-dashed border-ink-700 px-6 py-8 text-sm text-ink-400 transition-colors hover:border-gold-500/60 hover:text-ink-200">
          <Plus size={22} />
          {t("files.drop_here")}
          {exts && exts.length > 0 && <span className="max-w-xl text-[11px] uppercase tracking-wide text-ink-500">{exts.slice(0, 30).join(" · ")}</span>}
        </button>
      ) : (
        <ul className="max-h-[260px] space-y-1 overflow-y-auto pr-1">
          {files.map((f) => (
            <li key={f} className="flex items-center gap-3 rounded-lg bg-ink-850 px-3 py-1.5 text-sm">
              {thumbs ? <Thumb path={f} /> : <FileIcon size={15} className="shrink-0 text-ink-400" />}
              <span className="min-w-0 flex-1 truncate" title={f}>{baseName(f)}</span>
              <span className="rounded bg-ink-700 px-1.5 py-0.5 text-[10px] uppercase text-ink-300">{extOf(f) || "—"}</span>
              <button className="rounded p-1 text-ink-500 hover:bg-ink-700 hover:text-red-300" aria-label={t("common.remove")} onClick={() => onRemove(f)}><X size={14} /></button>
            </li>
          ))}
        </ul>
      )}
      {footer}
    </Card>
  );
}

const thumbCache = new Map<string, string>();
export function Thumb({ path, size = 36 }: { path: string; size?: number }) {
  const [src, setSrc] = useState(thumbCache.get(path) ?? "");
  useEffect(() => {
    if (thumbCache.has(path)) return;
    let alive = true;
    api.thumbnail(path, 96).then((d) => { thumbCache.set(path, d); if (alive) setSrc(d); }).catch(() => thumbCache.set(path, ""));
    return () => { alive = false; };
  }, [path]);
  return src ? <img src={src} alt="" className="shrink-0 rounded object-cover" style={{ width: size, height: size }} /> : <div className="shrink-0 rounded bg-ink-700" style={{ width: size, height: size }} />;
}

// ------------------------------------------------------------------ start + results

export function StartBar({ count, onStart, busy, label, disabled, children }: { count: number; onStart: () => void; busy?: boolean; label?: string; disabled?: boolean; children?: ReactNode }) {
  const { t } = useI18n();
  return (
    <div className="flex flex-wrap items-center justify-end gap-3">
      {children}
      <Button variant="gold" className="px-6 py-2.5" disabled={count === 0 || busy || disabled} onClick={onStart}>
        {busy ? <Loader2 size={15} className="animate-spin" /> : <CheckCircle2 size={15} />}
        {label ?? t("tool.start", { n: count })}
      </Button>
    </div>
  );
}

/** After submitting: reports files that could not be queued. */
export function reportQueued(t: (k: Key, v?: Record<string, string | number>) => string, toast: (ok: boolean, s: string) => void, r: { error: string | null }[]) {
  const bad = r.filter((q) => q.error);
  if (bad.length) toast(false, t("toast.skipped", { n: bad.length, why: explain(t, bad[0].error ?? "").text }));
}

export function JobResults({ tools, render, title }: { tools: string[]; render?: (j: JobInfo) => ReactNode; title?: string }) {
  const { t } = useI18n();
  const { jobs } = useApp();
  const list = useMemo(() => jobs.filter((j) => tools.includes(j.tool)), [jobs, tools]);
  if (!list.length) return null;
  return (
    <Card title={title ?? t("tool.results")}>
      <ul className="max-h-[420px] space-y-2 overflow-y-auto pr-1">
        {list.map((j) => <JobRow key={j.id} j={j} render={render} />)}
      </ul>
    </Card>
  );
}

export function JobRow({ j, render }: { j: JobInfo; render?: (j: JobInfo) => ReactNode }) {
  const { t } = useI18n();
  const { toast } = useApp();
  const err = j.status === "failed" ? explain(t, j.error) : null;
  const live = j.status === "waiting" || j.status === "processing";
  const ratio = j.bytes_in > 0 && j.bytes_out > 0 ? (j.bytes_out / j.bytes_in - 1) * 100 : null;
  return (
    <li className="rounded-xl border border-ink-800 bg-ink-850 px-4 py-3">
      <div className="flex items-center gap-3">
        <span className="min-w-0 flex-1 truncate text-sm" title={j.input}>{j.title}</span>
        {j.status === "completed" && j.bytes_out > 0 && (
          <span className="shrink-0 text-xs text-ink-400">
            {j.bytes_in > 0 && <>{formatBytes(j.bytes_in)} → </>}{formatBytes(j.bytes_out)}
            {ratio !== null && Math.abs(ratio) >= 0.5 && <span className={ratio < 0 ? "ml-1 text-emerald-300" : "ml-1 text-amber-300"}>{ratio > 0 ? "+" : ""}{ratio.toFixed(0)}%</span>}
          </span>
        )}
        <StatusBadge status={j.status} />
        {live && <button className="rounded p-1 text-ink-400 hover:bg-ink-700 hover:text-red-300" aria-label={t("common.cancel")} onClick={() => api.cancelJob(j.id)}><X size={15} /></button>}
        {j.status === "completed" && j.output && <Button variant="ghost" className="px-2 py-1 text-xs" onClick={() => api.reveal(j.output).catch((e) => toast(false, explain(t, String(e)).text))}><FolderOpen size={13} />{t("common.show_in_folder")}</Button>}
      </div>
      {j.status === "processing" && (
        <div className="mt-2.5 flex items-center gap-3">
          <Progress value={j.progress} status={j.status} />
          <span className="w-28 shrink-0 text-right text-[11px] text-ink-400">{Math.round(j.progress * 100)}% · {t(`stage.${j.stage || "reading"}` as Key)}</span>
        </div>
      )}
      {err && (
        <div className="mt-1.5 flex flex-wrap items-center gap-2 text-xs text-red-300">
          <span className="selectable min-w-0 flex-1 break-words">{err.text}</span>
          {err.engine && <Button variant="gold" className="px-2.5 py-1 text-xs" onClick={() => api.installEngine(err.engine!)}><Download size={12} />{t("engine.install", { name: ENGINE_NAMES[err.engine] ?? err.engine })}</Button>}
        </div>
      )}
      {j.status === "completed" && (
        <div className="mt-1 text-[11px] text-ink-400">
          {j.finished > 0 && t("queue.took", { t: formatDuration(j.finished - j.started) })}
          {j.output && <span className="ml-2 selectable">{baseName(j.output)}</span>}
        </div>
      )}
      {j.status === "completed" && render?.(j)}
    </li>
  );
}

/** Latest completed result of a job submitted from this page. */
export function useJobResult<T>(jobId: string | null): { job: JobInfo | null; result: T | null } {
  const { jobs } = useApp();
  const job = jobId ? jobs.find((j) => j.id === jobId) ?? null : null;
  return { job, result: job?.status === "completed" ? (job.result as T) : null };
}

export function JobStatusLine({ job }: { job: JobInfo | null }) {
  const { t } = useI18n();
  if (!job || job.status === "completed") return null;
  if (job.status === "failed") return <div className="rounded-lg bg-red-500/10 px-3 py-2 text-sm text-red-300">{explain(t, job.error).text}</div>;
  if (job.status === "cancelled") return <div className="text-sm text-ink-400">{t("status.cancelled")}</div>;
  return (
    <div className="flex items-center gap-3">
      <Progress value={job.progress} status={job.status} />
      <span className="w-32 shrink-0 text-right text-xs text-ink-400">{Math.round(job.progress * 100)}% · {t(`stage.${job.stage || "reading"}` as Key)}</span>
      <Button variant="ghost" onClick={() => api.cancelJob(job.id)}><X size={14} /></Button>
    </div>
  );
}

export { Empty };
