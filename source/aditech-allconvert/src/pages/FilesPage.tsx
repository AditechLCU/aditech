import { open } from "@tauri-apps/plugin-dialog";
import { CheckCircle2, FileSearch, FolderOpen, Loader2, Trash2, XCircle } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Button, Card, Confirm, cx } from "../components/ui";
import { baseName, Check, explain, extOf, FileList, JobResults, JobStatusLine, Num, Opt, reportQueued, Sel, Tabs, Txt, useApp, useDropTarget, useFiles, useJobResult } from "../components/tool";
import { CompareView } from "../components/ResultView";
import { useI18n, type Key } from "../i18n";
import { api, formatBytes } from "../services/api";
import type { Analysis, CleanItem, CompareResult, DupReport, FolderReport, MetaItem, RenamePlan } from "../types";

type Tab = "analyzer" | "size" | "dup" | "hash" | "rename" | "meta" | "split" | "compare" | "temp" | "empty";
const TABS: Tab[] = ["analyzer", "size", "dup", "hash", "rename", "meta", "split", "compare", "temp", "empty"];

export function FilesPage({ onAnalyze }: { onAnalyze: (p: string[]) => void }) {
  const { t } = useI18n();
  const [tab, setTab] = useState<Tab>("analyzer");
  return (
    <div className="space-y-5">
      <Tabs value={tab} onChange={setTab} items={TABS.map((x) => [x, t(`fmtab.${x}` as Key)])} />
      {tab === "analyzer" && <Analyzer onFiles={onAnalyze} />}
      {tab === "size" && <FolderSize />}
      {tab === "dup" && <Duplicates />}
      {tab === "hash" && <HashCheck />}
      {tab === "rename" && <Rename />}
      {tab === "meta" && <Metadata />}
      {tab === "split" && <SplitJoin />}
      {tab === "compare" && <CompareFiles />}
      {tab === "temp" && <TempCleaner />}
      {tab === "empty" && <EmptyFolders />}
      <p className="text-xs text-ink-500">{t("ft.cleaner_rule")}</p>
    </div>
  );
}

function Analyzer({ onFiles }: { onFiles: (p: string[]) => void }) {
  const { t } = useI18n();
  useDropTarget(onFiles);
  const pick = async () => {
    const r = await open({ multiple: true });
    if (r) onFiles(Array.isArray(r) ? r : [r]);
  };
  return (
    <Card>
      <div className="flex items-start gap-4">
        <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-2xl bg-gold-500 text-ink-950"><FileSearch size={24} /></div>
        <div className="flex-1">
          <h2 className="text-xl font-semibold">{t("ft.analyzer")}</h2>
          <p className="mt-1 max-w-2xl text-sm text-ink-300">{t("ft.analyzer_desc")}</p>
          <div className="mt-4 flex gap-2"><Button variant="gold" onClick={pick}>{t("drop.choose_files")}</Button></div>
          <p className="mt-3 text-xs text-ink-400">{t("ft.analyzer_hint")}</p>
        </div>
      </div>
    </Card>
  );
}

function FolderPick({ value, onChange, label }: { value: string; onChange: (v: string) => void; label?: string }) {
  const { t } = useI18n();
  useDropTarget((p) => p[0] && onChange(p[0]));
  return (
    <div className="flex gap-2">
      <div className="min-w-0 flex-1"><Txt value={value} onChange={onChange} placeholder={label ?? t("fm.pick_folder")} /></div>
      <Button onClick={async () => { const d = await open({ directory: true }); if (typeof d === "string") onChange(d); }}><FolderOpen size={14} />{t("files.add_folder")}</Button>
    </div>
  );
}

function Bar({ part, total }: { part: number; total: number }) {
  return <div className="h-1.5 w-full overflow-hidden rounded-full bg-ink-800"><div className="h-full rounded-full bg-gold-500" style={{ width: `${total ? Math.max(1, (part / total) * 100) : 0}%` }} /></div>;
}

function FolderSize() {
  const { t } = useI18n();
  const [dir, setDir] = useState("");
  const [job, setJob] = useState<string | null>(null);
  const { job: j, result } = useJobResult<FolderReport>(job);
  const [view, setView] = useState<"children" | "largest" | "by_ext">("children");
  return (
    <>
      <Card title={t("fm.size")}>
        <FolderPick value={dir} onChange={setDir} />
        <div className="mt-3 flex justify-end"><Button variant="gold" disabled={!dir} onClick={async () => setJob((await api.scanFolder(dir)).job_id)}>{t("fm.scan")}</Button></div>
        <div className="mt-3"><JobStatusLine job={j} /></div>
      </Card>
      {result && (
        <Card title={t("fm.size_total", { size: formatBytes(result.total), n: result.files.toLocaleString() })} action={<Tabs value={view} onChange={setView} items={[["children", t("fm.by_folder")], ["largest", t("fm.largest")], ["by_ext", t("fm.by_type")]]} />}>
          <ul className="max-h-[460px] space-y-1.5 overflow-y-auto pr-1">
            {result[view].map((it) => (
              <li key={it.path + it.name} className="rounded-lg bg-ink-850 px-3 py-2 text-sm">
                <div className="flex items-center gap-3">
                  <span className="min-w-0 flex-1 truncate" title={it.path}>{it.dir ? "📁 " : ""}{it.name}</span>
                  <span className="text-xs text-ink-400">{t("fm.n_files", { n: it.files.toLocaleString() })}</span>
                  <span className="w-20 text-right tabular-nums">{formatBytes(it.size)}</span>
                  {it.path && <button className="text-ink-400 hover:text-gold-300" onClick={() => api.reveal(it.path)} aria-label={t("common.show_in_folder")}><FolderOpen size={14} /></button>}
                </div>
                <div className="mt-1.5"><Bar part={it.size} total={result.total} /></div>
              </li>
            ))}
          </ul>
        </Card>
      )}
    </>
  );
}

function Duplicates() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [min, setMin] = useState(1);
  const [job, setJob] = useState<string | null>(null);
  const { job: j, result } = useJobResult<DupReport>(job);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [ask, setAsk] = useState(false);
  const [removed, setRemoved] = useState<Set<string>>(new Set());
  useEffect(() => {
    // pre-select every copy except the first of each group
    if (result) setPicked(new Set(result.groups.flatMap((g) => g.files.slice(1))));
    setRemoved(new Set());
  }, [result]);
  const sel = [...picked].filter((p) => !removed.has(p));
  const freed = result ? result.groups.reduce((a, g) => a + g.files.filter((p) => picked.has(p) && !removed.has(p)).length * g.size, 0) : 0;
  const del = async () => {
    setAsk(false);
    const r = await api.recycle(sel);
    setRemoved((v) => new Set([...v, ...sel.filter((p) => !r.failed.some(([q]) => q === p))]));
    toast(r.failed.length === 0, t("fm.recycled", { n: r.done, failed: r.failed.length }));
  };
  const toggle = (p: string) => setPicked((v) => { const n = new Set(v); if (n.has(p)) n.delete(p); else n.add(p); return n; });
  return (
    <>
      <FileList files={f.files} onAdd={f.add} onRemove={f.remove} onClear={f.clear} folders title={t("fm.dup_where")} />
      <Card>
        <div className="flex flex-wrap items-end gap-4">
          <div className="w-48"><Opt label={t("fm.min_size")}><Num value={min} onChange={setMin} min={0} /></Opt></div>
          <div className="flex-1" />
          <Button variant="gold" disabled={!f.files.length} onClick={async () => { try { setJob((await api.findDuplicates(f.files, min * 1024)).job_id); } catch (e) { toast(false, String(e)); } }}>{t("fm.scan")}</Button>
        </div>
        <div className="mt-3"><JobStatusLine job={j} /></div>
      </Card>
      {result && (
        <Card title={t("fm.dup_found", { n: result.groups.length, size: formatBytes(result.wasted) })} action={sel.length > 0 && <Button variant="danger" onClick={() => setAsk(true)}><Trash2 size={14} />{t("fm.recycle_n", { n: sel.length, size: formatBytes(freed) })}</Button>}>
          {result.groups.length === 0 ? <p className="text-sm text-ink-300">{t("fm.no_dups", { n: result.scanned })}</p> : (
            <div className="max-h-[520px] space-y-3 overflow-y-auto pr-1">
              {result.groups.map((g) => (
                <div key={g.hash} className="rounded-xl border border-ink-800 p-3">
                  <div className="mb-2 text-xs text-ink-400">{formatBytes(g.size)} × {g.files.length} · <code>{g.hash.slice(0, 16)}…</code></div>
                  {g.files.map((p) => (
                    <label key={p} className={cx("flex items-center gap-3 rounded px-2 py-1 text-sm", removed.has(p) && "line-through opacity-40")}>
                      <input type="checkbox" className="accent-[#d4a72c]" disabled={removed.has(p)} checked={picked.has(p)} onChange={() => toggle(p)} />
                      <span className="selectable min-w-0 flex-1 truncate" title={p}>{p}</span>
                      <button className="text-ink-400 hover:text-gold-300" onClick={(e) => { e.preventDefault(); api.reveal(p); }}><FolderOpen size={13} /></button>
                    </label>
                  ))}
                </div>
              ))}
            </div>
          )}
        </Card>
      )}
      <Confirm open={ask} title={t("fm.confirm_recycle_title")} body={t("fm.confirm_recycle", { n: sel.length, size: formatBytes(freed) })} confirm={t("fm.recycle")} onConfirm={del} onCancel={() => setAsk(false)} />
    </>
  );
}

function HashCheck() {
  const { t } = useI18n();
  const f = useFiles();
  const [expected, setExpected] = useState("");
  const { jobs } = useApp();
  const [job, setJob] = useState<string | null>(null);
  const j = jobs.find((x) => x.id === job) ?? null;
  const a = j?.status === "completed" ? (j.result as Analysis) : null;
  const exp = expected.trim().toLowerCase();
  const match = a && exp ? [a.md5, a.sha1, a.sha256].find((h) => h === exp) : undefined;
  const run = async (p: string[]) => {
    f.setFiles(p.slice(0, 1));
    const r = await api.analyzeFiles(p.slice(0, 1));
    setJob(r[0]?.job_id ?? null);
  };
  return (
    <>
      <FileList files={f.files} onAdd={run} onRemove={f.remove} onClear={f.clear} single />
      <Card title={t("fm.hash")}>
        <Opt label={t("fm.expected_hash")} hint={t("fm.expected_hint")}><Txt value={expected} onChange={setExpected} placeholder="e3b0c44298fc1c149afbf4c8996fb924…" /></Opt>
        <div className="mt-3"><JobStatusLine job={j} /></div>
        {a && (
          <div className="mt-4 space-y-1.5 text-sm">
            {([["MD5", a.md5], ["SHA-1", a.sha1], ["SHA-256", a.sha256]] as const).map(([k, v]) => (
              <div key={k} className={cx("flex gap-3 rounded-lg px-3 py-2", exp && v === exp ? "bg-emerald-500/10" : "bg-ink-850")}>
                <span className="w-16 shrink-0 text-xs text-ink-400">{k}</span><code className="selectable break-all text-xs">{v}</code>
              </div>
            ))}
            {exp && (
              <div className={cx("mt-3 flex items-center gap-2 rounded-lg px-3 py-2.5 font-medium", match ? "bg-emerald-500/15 text-emerald-200" : "bg-red-500/15 text-red-200")}>
                {match ? <CheckCircle2 size={18} /> : <XCircle size={18} />}{match ? t("fm.hash_match") : t("fm.hash_nomatch")}
              </div>
            )}
          </div>
        )}
      </Card>
    </>
  );
}

function Rename() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [rule, setRule] = useState({ pattern: "{name}", find: "", replace: "", case_sensitive: false, case: "", start: 1, step: 1, ext: "", trim: true });
  const set = (p: Partial<typeof rule>) => setRule((v) => ({ ...v, ...p }));
  const [plans, setPlans] = useState<RenamePlan[]>([]);
  useEffect(() => {
    let alive = true;
    const tm = setTimeout(() => api.renamePreview(f.files, rule).then((p) => alive && setPlans(p)), 150);
    return () => { alive = false; clearTimeout(tm); };
  }, [f.files, rule]);
  const ok = plans.filter((p) => !p.problem);
  const apply = async () => {
    const r = await api.renameApply(plans);
    toast(r.failed.length === 0, t("fm.renamed", { n: r.renamed, failed: r.failed.length }));
    const done = new Map(plans.filter((p) => !p.problem && !r.failed.some(([q]) => q === p.from)).map((p) => [p.from, p.to]));
    f.setFiles(f.files.map((p) => done.get(p) ?? p));
  };
  return (
    <>
      <FileList files={f.files} onAdd={f.add} onRemove={f.remove} onClear={f.clear} />
      <Card title={t("tool.options")}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <Opt label={t("fm.pattern")} hint={t("fm.pattern_hint")} wide><Txt value={rule.pattern} onChange={(v) => set({ pattern: v })} /></Opt>
          <Opt label={t("fm.find")}><Txt value={rule.find} onChange={(v) => set({ find: v })} /></Opt>
          <Opt label={t("fm.replace")}><Txt value={rule.replace} onChange={(v) => set({ replace: v })} /></Opt>
          <Opt label={t("fm.case")}><Sel value={rule.case} onChange={(v) => set({ case: v })} options={[["", t("fm.case_keep")], ["lower", "lowercase"], ["upper", "UPPERCASE"], ["title", "Title Case"]]} /></Opt>
          <Opt label={t("fm.start")}><Num value={rule.start} onChange={(v) => set({ start: v })} min={0} /></Opt>
          <Opt label={t("fm.step")}><Num value={rule.step} onChange={(v) => set({ step: v })} min={1} /></Opt>
          <Opt label={t("fm.new_ext")}><Txt value={rule.ext} onChange={(v) => set({ ext: v })} placeholder={t("fm.keep")} /></Opt>
          <Check value={rule.case_sensitive} onChange={(v) => set({ case_sensitive: v })} label={t("fm.case_sensitive")} />
          <Check value={rule.trim} onChange={(v) => set({ trim: v })} label={t("fm.trim")} />
        </div>
      </Card>
      {plans.length > 0 && (
        <Card title={t("fm.preview")} action={<Button variant="gold" disabled={!ok.length} onClick={apply}>{t("fm.rename_n", { n: ok.length })}</Button>}>
          <div className="max-h-[380px] overflow-y-auto">
            <table className="w-full text-sm">
              <tbody>
                {plans.map((p) => (
                  <tr key={p.from} className="border-t border-ink-800">
                    <td className="max-w-0 truncate py-1.5 text-ink-400" title={p.from}>{baseName(p.from)}</td>
                    <td className="w-8 text-center text-ink-600">→</td>
                    <td className={cx("max-w-0 truncate", p.problem ? "text-red-300" : "text-emerald-200")} title={p.to}>{baseName(p.to)}</td>
                    <td className="w-32 text-right text-xs text-red-300">{p.problem && t(`fm.problem_${p.problem}` as Key)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}
    </>
  );
}

function Metadata() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [items, setItems] = useState<MetaItem[] | null>(null);
  const [err, setErr] = useState("");
  const path = f.files[0];
  useEffect(() => {
    setItems(null);
    setErr("");
    if (path) api.readMetadata(path).then(setItems).catch((e) => setErr(explain(t, String(e)).text));
  }, [path, t]);
  const ext = path ? extOf(path) : "";
  const groups = useMemo(() => {
    const m = new Map<string, MetaItem[]>();
    items?.forEach((i) => m.set(i.group, [...(m.get(i.group) ?? []), i]));
    return [...m.entries()];
  }, [items]);
  const clean = async () => {
    if (["pdf", "docx", "xlsx", "pptx"].includes(ext)) reportQueued(t, toast, await api.stripMetadata([path]));
    else if (["jpg", "jpeg", "png", "webp", "tiff", "tif", "heic"].includes(ext)) reportQueued(t, toast, await api.convertImages([path], { format: "same", keep_exif: false, suffix: "-clean" }));
    else if (items?.some((i) => i.group === "media" || i.group === "streams")) reportQueued(t, toast, await api.convertMedia([path], { op: "convert", format: "", video_codec: "copy", audio_codec: "copy", strip_metadata: true, suffix: "-clean" }));
    else toast(false, t("err.unsupported", { what: ext }));
  };
  return (
    <>
      <FileList files={f.files} onAdd={(p) => f.setFiles(p.slice(0, 1))} onRemove={f.remove} onClear={f.clear} single />
      {path && (
        <Card title={t("fm.meta")} action={<Button variant="gold" onClick={clean}>{t("fm.clean_copy")}</Button>}>
          {err && <div className="text-sm text-red-300">{err}</div>}
          {!items && !err && <Loader2 className="animate-spin text-ink-400" />}
          <div className="max-h-[480px] space-y-4 overflow-y-auto pr-1">
            {groups.map(([g, list]) => (
              <div key={g}>
                <div className="mb-1 text-xs font-semibold uppercase tracking-wider text-gold-400">{g}</div>
                {list.map((i, k) => (
                  <div key={k} className="flex gap-3 border-b border-ink-800 py-1 text-sm last:border-0">
                    <span className="w-48 shrink-0 truncate text-ink-400" title={i.key}>{i.key}</span>
                    <span className="selectable min-w-0 flex-1 break-words">{g === "file" && i.key === "size" ? formatBytes(Number(i.value)) : i.value}</span>
                  </div>
                ))}
              </div>
            ))}
          </div>
          <p className="mt-3 text-xs text-ink-400">{t("fm.clean_note")}</p>
        </Card>
      )}
      <JobResults tools={["metadata", "image", "video", "audio"]} />
    </>
  );
}

function SplitJoin() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [mb, setMb] = useState(100);
  const path = f.files[0];
  const isPart = path ? /\.\d{3,}$/.test(path) : false;
  const go = async () => {
    try {
      reportQueued(t, toast, [isPart ? await api.joinFiles(path) : await api.splitFile(path, mb)]);
    } catch (e) {
      toast(false, explain(t, String(e)).text);
    }
  };
  return (
    <>
      <FileList files={f.files} onAdd={(p) => f.setFiles(p.slice(0, 1))} onRemove={f.remove} onClear={f.clear} single />
      <Card title={isPart ? t("fm.join") : t("fm.split")}>
        {!isPart && <div className="w-56"><Opt label={t("fm.part_size")}><Num value={mb} onChange={setMb} min={0.01} step={1} /></Opt></div>}
        <p className="mt-3 text-sm text-ink-300">{isPart ? t("fm.join_hint") : t("fm.split_hint")}</p>
        <div className="mt-3 flex justify-end"><Button variant="gold" disabled={!path} onClick={go}>{isPart ? t("fm.join") : t("fm.split")}</Button></div>
      </Card>
      <JobResults tools={["split", "join"]} />
    </>
  );
}

function CompareFiles() {
  const { t } = useI18n();
  const [a, setA] = useState("");
  const [b, setB] = useState("");
  const [job, setJob] = useState<string | null>(null);
  const { job: j, result } = useJobResult<CompareResult>(job);
  useDropTarget((p) => { if (p.length >= 2) { setA(p[0]); setB(p[1]); } else if (!a) setA(p[0]); else setB(p[0]); });
  const pick = async (set: (v: string) => void) => { const r = await open({}); if (typeof r === "string") set(r); };
  return (
    <>
      <Card title={t("fm.compare")}>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {[[a, setA], [b, setB]].map(([v, set], i) => (
            <div key={i} className="flex gap-2">
              <div className="min-w-0 flex-1"><Txt value={v as string} onChange={set as (s: string) => void} placeholder={i ? "B" : "A"} /></div>
              <Button onClick={() => pick(set as (s: string) => void)}><FolderOpen size={14} /></Button>
            </div>
          ))}
        </div>
        <div className="mt-3 flex justify-end"><Button variant="gold" disabled={!a || !b} onClick={async () => setJob((await api.compareFiles(a, b)).job_id)}>{t("fm.compare")}</Button></div>
        <div className="mt-3"><JobStatusLine job={j} /></div>
      </Card>
      {result && (
        <Card>
          <CompareView r={result} />
        </Card>
      )}
    </>
  );
}

function TempCleaner() {
  const { t } = useI18n();
  const { toast } = useApp();
  const [age, setAge] = useState(2);
  const [items, setItems] = useState<CleanItem[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [ask, setAsk] = useState(false);
  const scan = async () => {
    setBusy(true);
    try {
      const r = await api.scanTemp(age);
      setItems(r);
      setPicked(new Set(r.map((i) => i.path)));
    } finally {
      setBusy(false);
    }
  };
  const sel = items?.filter((i) => picked.has(i.path)) ?? [];
  const size = sel.reduce((a, i) => a + i.size, 0);
  const del = async () => {
    setAsk(false);
    const r = await api.recycle(sel.map((i) => i.path));
    toast(true, t("fm.recycled", { n: r.done, failed: r.failed.length }));
    scan();
  };
  return (
    <>
      <Card title={t("fm.temp")}>
        <div className="flex flex-wrap items-end gap-4">
          <div className="w-56"><Opt label={t("fm.older_than")}><Sel value={age} onChange={setAge} options={[[0, t("fm.any_age")], [1, t("fm.days", { n: 1 })], [2, t("fm.days", { n: 2 })], [7, t("fm.days", { n: 7 })], [30, t("fm.days", { n: 30 })]]} /></Opt></div>
          <div className="flex-1" />
          <Button variant="gold" disabled={busy} onClick={scan}>{busy && <Loader2 size={14} className="animate-spin" />}{t("fm.scan")}</Button>
        </div>
        <p className="mt-3 text-xs text-ink-400">{t("fm.temp_hint")}</p>
      </Card>
      {items && (
        <Card title={t("fm.temp_found", { n: items.length, size: formatBytes(items.reduce((a, i) => a + i.size, 0)) })} action={sel.length > 0 && <Button variant="danger" onClick={() => setAsk(true)}><Trash2 size={14} />{t("fm.recycle_n", { n: sel.length, size: formatBytes(size) })}</Button>}>
          <ul className="max-h-[440px] space-y-1 overflow-y-auto pr-1">
            {items.map((i) => (
              <label key={i.path} className="flex items-center gap-3 rounded bg-ink-850 px-3 py-1.5 text-sm">
                <input type="checkbox" className="accent-[#d4a72c]" checked={picked.has(i.path)} onChange={() => setPicked((v) => { const n = new Set(v); if (n.has(i.path)) n.delete(i.path); else n.add(i.path); return n; })} />
                <span className="min-w-0 flex-1 truncate" title={i.path}>{i.dir ? "📁 " : ""}{i.name}</span>
                <span className="text-xs text-ink-400">{t("fm.days", { n: i.age_days })}</span>
                <span className="w-20 text-right tabular-nums">{formatBytes(i.size)}</span>
              </label>
            ))}
          </ul>
        </Card>
      )}
      <Confirm open={ask} title={t("fm.confirm_recycle_title")} body={t("fm.confirm_recycle", { n: sel.length, size: formatBytes(size) })} confirm={t("fm.recycle")} onConfirm={del} onCancel={() => setAsk(false)} />
    </>
  );
}

function EmptyFolders() {
  const { t } = useI18n();
  const { toast } = useApp();
  const [dir, setDir] = useState("");
  const [list, setList] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [ask, setAsk] = useState(false);
  const scan = async () => {
    setBusy(true);
    try {
      setList(await api.scanEmptyFolders(dir));
    } catch (e) {
      toast(false, explain(t, String(e)).text);
    } finally {
      setBusy(false);
    }
  };
  const del = async () => {
    setAsk(false);
    const r = await api.removeEmptyFolders(list ?? []);
    toast(true, t("fm.removed_empty", { n: r.done }));
    scan();
  };
  return (
    <>
      <Card title={t("fm.empty")}>
        <FolderPick value={dir} onChange={setDir} />
        <div className="mt-3 flex justify-end"><Button variant="gold" disabled={!dir || busy} onClick={scan}>{busy && <Loader2 size={14} className="animate-spin" />}{t("fm.scan")}</Button></div>
      </Card>
      {list && (
        <Card title={t("fm.empty_found", { n: list.length })} action={list.length > 0 && <Button variant="danger" onClick={() => setAsk(true)}><Trash2 size={14} />{t("fm.remove_empty")}</Button>}>
          <ul className="selectable max-h-[400px] space-y-1 overflow-y-auto text-sm">
            {list.map((p) => <li key={p} className="truncate rounded bg-ink-850 px-3 py-1.5" title={p}>{p}</li>)}
          </ul>
        </Card>
      )}
      <Confirm open={ask} title={t("fm.remove_empty")} body={t("fm.confirm_empty", { n: list?.length ?? 0 })} confirm={t("fm.remove_empty")} onConfirm={del} onCancel={() => setAsk(false)} />
    </>
  );
}
