import { Clock, Cpu, FolderOpen, HardDrive, RotateCcw } from "lucide-react";
import { ResultView } from "../components/ResultView";
import { DropZone } from "../components/DropZone";
import { JobList } from "../components/JobList";
import { Button, Card, Empty, StatusBadge, cx } from "../components/ui";
import { NAV, type PageId } from "../features/nav";
import { usePoll } from "../hooks/useJobs";
import { useI18n, type Key } from "../i18n";
import { api, formatBytes } from "../services/api";
import type { JobInfo } from "../types";
import { useState } from "react";

export function Dashboard({ jobs, dragging, onFiles, onClear, onPage, refreshKey }: { jobs: JobInfo[]; dragging: boolean; onFiles: (p: string[]) => void; onClear: () => void; onPage: (p: PageId) => void; refreshKey: number }) {
  const { t, locale } = useI18n();
  const [open, setOpen] = useState<JobInfo | null>(null);
  const recent = usePoll(() => api.recent(8), 0, [refreshKey]);
  const history = usePoll(() => api.history(6), 0, [refreshKey]);
  const stats = usePoll(() => api.stats(), 0, [refreshKey]);
  const disks = usePoll(() => api.disks(), 30000);
  const res = usePoll(() => api.resources(), 3000);

  const s = stats.data;
  const maxDay = Math.max(1, ...(s?.last_7_days.map((d) => d[1]) ?? [1]));
  return (
    <div className="space-y-5">
      <div className="grid grid-cols-1 gap-5 xl:grid-cols-[1.35fr_1fr]">
        <DropZone dragging={dragging} onFiles={onFiles} />
        <Card title={t("dash.quick_tools")}>
          <div className="grid grid-cols-2 gap-2">
            {NAV.filter((n) => !["dashboard", "history", "settings"].includes(n.id)).map((n) => {
              const Icon = n.icon;
              return (
                <button key={n.id} onClick={() => onPage(n.id)} className="flex items-center gap-2.5 rounded-xl border border-ink-800 bg-ink-850 px-3 py-2.5 text-left text-sm transition-colors hover:border-gold-500/50 hover:text-gold-300">
                  <Icon size={16} className="shrink-0 text-gold-500" />
                  <span className="truncate">{t(n.label)}</span>
                </button>
              );
            })}
          </div>
        </Card>
      </div>

      <JobList jobs={jobs} onClear={onClear} onOpen={setOpen} />

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-2">
        <Card title={t("dash.recent_files")} action={recent.data && recent.data.length > 0 ? <Button variant="ghost" onClick={() => api.clearRecent().then(recent.reload)}>{t("common.clear")}</Button> : undefined}>
          {!recent.data || recent.data.length === 0 ? (
            <Empty icon={<Clock size={28} />} text={t("dash.no_recent")} />
          ) : (
            <ul className="divide-y divide-ink-800">
              {recent.data.map((f) => (
                <li key={f.path} className="flex items-center gap-3 py-2">
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm" title={f.path}>{f.name}</div>
                    <div className="text-[11px] text-ink-400">{t(`cat.${f.kind || "other"}` as Key)} · {formatBytes(f.size)}</div>
                  </div>
                  <button className="rounded p-1.5 text-ink-400 hover:bg-ink-800 hover:text-gold-300" title={t("dash.analyze_again")} aria-label={t("dash.analyze_again")} onClick={() => onFiles([f.path])}>
                    <RotateCcw size={14} />
                  </button>
                  <button className="rounded p-1.5 text-ink-400 hover:bg-ink-800 hover:text-gold-300" title={t("common.show_in_folder")} aria-label={t("common.show_in_folder")} onClick={() => api.reveal(f.path)}>
                    <FolderOpen size={14} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Card>
        <Card title={t("dash.recent_conversions")} action={<Button variant="ghost" onClick={() => onPage("history")}>{t("dash.see_all")}</Button>}>
          {!history.data || history.data.length === 0 ? (
            <Empty icon={<Clock size={28} />} text={t("dash.no_history")} />
          ) : (
            <ul className="divide-y divide-ink-800">
              {history.data.map((h) => (
                <li key={h.id} className="flex items-center gap-3 py-2">
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm" title={h.input}>{h.title}</div>
                    <div className="text-[11px] text-ink-400">{t(`tool.${h.tool}` as Key)} · {new Date(h.finished).toLocaleString(locale)}</div>
                  </div>
                  <StatusBadge status={h.status} />
                </li>
              ))}
            </ul>
          )}
        </Card>
      </div>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-3">
        <Card title={t("dash.stats")}>
          <div className="grid grid-cols-3 gap-2 text-center">
            {[
              [t("status.completed"), s?.completed ?? 0, "text-emerald-300"],
              [t("status.failed"), s?.failed ?? 0, "text-red-300"],
              [t("status.cancelled"), s?.cancelled ?? 0, "text-ink-300"],
            ].map(([k, v, c]) => (
              <div key={k as string} className="rounded-xl bg-ink-850 py-3">
                <div className={cx("text-2xl font-semibold tabular-nums", c as string)}>{(v as number).toLocaleString(locale)}</div>
                <div className="mt-0.5 text-[11px] text-ink-400">{k}</div>
              </div>
            ))}
          </div>
          <div className="mt-4 text-xs text-ink-400">{t("dash.processed", { size: formatBytes(s?.bytes_in ?? 0) })}</div>
          <div className="mt-3 flex h-20 items-end gap-1.5" aria-label={t("dash.last7")}>
            {(s?.last_7_days ?? []).map(([d, n]) => (
              <div key={d} className="flex flex-1 flex-col items-center gap-1" title={`${d}: ${n}`}>
                <div className="w-full rounded-t bg-gold-500/80" style={{ height: `${Math.max(3, (n / maxDay) * 64)}px`, opacity: n ? 1 : 0.25 }} />
                <div className="text-[10px] text-ink-600">{new Date(d + "T00:00").toLocaleDateString(locale, { weekday: "narrow" })}</div>
              </div>
            ))}
          </div>
        </Card>
        <Card title={t("dash.storage")}>
          {!disks.data ? (
            <Empty icon={<HardDrive size={28} />} text={t("common.loading")} />
          ) : (
            <ul className="max-h-48 space-y-3 overflow-y-auto pr-1">
              {disks.data.map((d) => {
                const used = d.total - d.available;
                const pct = d.total ? used / d.total : 0;
                return (
                  <li key={d.mount}>
                    <div className="flex justify-between text-sm">
                      <span className="truncate">{d.mount}</span>
                      <span className="text-xs text-ink-400">{t("dash.free_of", { free: formatBytes(d.available), total: formatBytes(d.total) })}</span>
                    </div>
                    <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-ink-700">
                      <div className={cx("h-full rounded-full", pct > 0.9 ? "bg-red-500" : "bg-gold-500")} style={{ width: `${pct * 100}%` }} />
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
        </Card>
        <Card title={t("dash.resources")}>
          {res.data ? (
            <div className="space-y-3 text-sm">
              <div className="flex items-center gap-2"><Cpu size={15} className="text-gold-500" />{t("dash.app_cpu", { pct: res.data.app_cpu.toFixed(0), n: res.data.cpu_count })}</div>
              <div className="flex items-center gap-2"><HardDrive size={15} className="text-gold-500" />{t("dash.app_ram", { ram: formatBytes(res.data.app_memory) })}</div>
              <div className="text-xs text-ink-400">{t("dash.system_ram", { used: formatBytes(res.data.used_memory), total: formatBytes(res.data.total_memory) })}</div>
              <div className="text-xs text-ink-400">{t("dash.running", { n: jobs.filter((j) => j.status === "processing").length, w: jobs.filter((j) => j.status === "waiting").length })}</div>
            </div>
          ) : (
            <Empty icon={<Cpu size={28} />} text={t("common.loading")} />
          )}
        </Card>
      </div>
      {open && <ResultView j={open} onClose={() => setOpen(null)} />}
    </div>
  );
}
