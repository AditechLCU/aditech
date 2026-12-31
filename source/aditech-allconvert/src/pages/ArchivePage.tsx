import { Folder, Lock } from "lucide-react";
import { useEffect, useState } from "react";
import { Card } from "../components/ui";
import { baseName, Check, explain, FileList, JobResults, Num, Opt, OutputDir, reportQueued, Sel, Slider, StartBar, Tabs, Txt, useApp, useFiles } from "../components/tool";
import { useI18n } from "../i18n";
import { api, formatBytes } from "../services/api";
import type { ArchiveEntry } from "../types";

const EXTRACT = ["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "xz", "cab", "iso", "001"];
const CREATE = ["zip", "7z", "tar", "tar.gz", "tar.bz2", "tar.xz", "gz", "bz2", "xz"];

export function ArchivePage() {
  const { t } = useI18n();
  const [tab, setTab] = useState<"create" | "extract" | "browse">("extract");
  return (
    <div className="space-y-5">
      <Tabs value={tab} onChange={setTab} items={[["extract", t("arc.extract")], ["create", t("arc.create")], ["browse", t("arc.browse")]]} />
      {tab === "create" && <Create />}
      {tab === "extract" && <Extract />}
      {tab === "browse" && <Browse />}
      <JobResults tools={["archive", "extract"]} />
      <p className="text-xs text-ink-500">{t("arc.note")}</p>
    </div>
  );
}

function Create() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [o, setO] = useState({ format: "zip", level: 6, password: "", split_mb: 0, name: "", output_dir: "" });
  const set = (p: Partial<typeof o>) => setO((v) => ({ ...v, ...p }));
  const canPw = o.format === "zip" || o.format === "7z";
  const single = ["gz", "bz2", "xz"].includes(o.format);
  const start = async () => {
    try {
      reportQueued(t, toast, [await api.createArchive(f.files, { ...o, op: "create", password: canPw ? o.password : "" })]);
    } catch (e) {
      toast(false, explain(t, String(e)).text);
    }
  };
  return (
    <>
      <FileList files={f.files} onAdd={f.add} onRemove={f.remove} onClear={f.clear} folders title={t("arc.create_files", { n: f.files.length })} />
      <Card title={t("tool.options")}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <Opt label={t("opt.format")} hint={single ? t("arc.single_hint") : undefined}><Sel value={o.format} onChange={(v) => set({ format: v })} options={CREATE.map((x) => [x, x.toUpperCase()] as [string, string])} /></Opt>
          <Opt label={t("arc.level")}><Slider value={o.level} onChange={(v) => set({ level: v })} min={0} max={9} /></Opt>
          <Opt label={t("arc.name")}><Txt value={o.name} onChange={(v) => set({ name: v })} placeholder={f.files[0] ? baseName(f.files[0]).replace(/\.[^.]+$/, "") : "archive"} /></Opt>
          {canPw && <Opt label={t("arc.password")} hint={t("arc.password_hint")}><Txt type="password" value={o.password} onChange={(v) => set({ password: v })} /></Opt>}
          <Opt label={t("arc.split")} hint={t("arc.split_hint")}><Num value={o.split_mb} onChange={(v) => set({ split_mb: v })} min={0} /></Opt>
          <OutputDir value={o.output_dir} onChange={(v) => set({ output_dir: v })} />
        </div>
      </Card>
      <StartBar count={f.files.length} onStart={start} disabled={single && f.files.length !== 1} label={t("arc.create_btn")} />
    </>
  );
}

function Extract() {
  const { t } = useI18n();
  const { toast } = useApp();
  const f = useFiles();
  const [o, setO] = useState({ password: "", own_folder: true, output_dir: "" });
  const set = (p: Partial<typeof o>) => setO((v) => ({ ...v, ...p }));
  const start = async () => reportQueued(t, toast, await api.extractArchives(f.files, { ...o, op: "extract" }));
  return (
    <>
      <FileList files={f.files} onAdd={f.add} onRemove={f.remove} onClear={f.clear} exts={EXTRACT} />
      <Card title={t("tool.options")}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <Opt label={t("arc.password")} hint={t("arc.password_extract_hint")}><Txt type="password" value={o.password} onChange={(v) => set({ password: v })} /></Opt>
          <OutputDir value={o.output_dir} onChange={(v) => set({ output_dir: v })} />
          <Check value={o.own_folder} onChange={(v) => set({ own_folder: v })} label={t("arc.own_folder")} />
        </div>
        <p className="mt-4 text-xs text-ink-400">{t("arc.safety")}</p>
      </Card>
      <StartBar count={f.files.length} onStart={start} label={t("arc.extract_btn", { n: f.files.length })} />
    </>
  );
}

function Browse() {
  const { t } = useI18n();
  const f = useFiles();
  const [pw, setPw] = useState("");
  const [list, setList] = useState<ArchiveEntry[] | null>(null);
  const [err, setErr] = useState("");
  const path = f.files[0];
  useEffect(() => {
    setList(null);
    setErr("");
    if (!path) return;
    api.listArchive(path, pw).then(setList).catch((e) => setErr(explain(t, String(e)).text));
  }, [path, pw, t]);
  const total = list?.reduce((a, e) => a + e.size, 0) ?? 0;
  return (
    <>
      <FileList files={f.files} onAdd={(p) => f.setFiles(p.slice(0, 1))} onRemove={f.remove} onClear={f.clear} exts={EXTRACT} single />
      {path && (
        <Card title={list ? t("arc.entries", { n: list.length, size: formatBytes(total) }) : t("common.loading")} action={<div className="w-56"><Txt type="password" value={pw} onChange={setPw} placeholder={t("arc.password")} /></div>}>
          {err && <div className="rounded-lg bg-red-500/10 px-3 py-2 text-sm text-red-300">{err}</div>}
          {list && (
            <div className="max-h-[420px] overflow-y-auto">
              <table className="w-full text-sm">
                <thead className="sticky top-0 bg-ink-900 text-left text-xs text-ink-400"><tr><th className="py-1.5">{t("arc.col_name")}</th><th className="w-28 text-right">{t("arc.col_size")}</th><th className="w-28 text-right">{t("arc.col_packed")}</th></tr></thead>
                <tbody>
                  {list.slice(0, 5000).map((e, i) => (
                    <tr key={i} className="border-t border-ink-800">
                      <td className="selectable flex items-center gap-2 py-1">{e.dir ? <Folder size={13} className="text-gold-400" /> : <span className="w-[13px]" />}{e.encrypted && <Lock size={12} className="text-amber-300" />}<span className="truncate">{e.name}</span></td>
                      <td className="text-right tabular-nums text-ink-300">{e.dir ? "" : formatBytes(e.size)}</td>
                      <td className="text-right tabular-nums text-ink-400">{e.dir || !e.packed ? "" : formatBytes(e.packed)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      )}
    </>
  );
}
