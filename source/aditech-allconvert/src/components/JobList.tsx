import { FileSearch, ListChecks, X } from "lucide-react";
import { api, formatBytes, formatDuration } from "../services/api";
import { useI18n, type Key } from "../i18n";
import type { JobInfo } from "../types";
import { explain } from "./tool";
import { Button, Card, Empty, Progress, StatusBadge } from "./ui";

export function JobList({ jobs, onOpen, onClear }: { jobs: JobInfo[]; onOpen: (j: JobInfo) => void; onClear: () => void }) {
  const { t } = useI18n();
  const live = jobs.filter((j) => j.status === "waiting" || j.status === "processing");
  const done = jobs.length - live.length;
  return (
    <Card
      title={
        <span className="flex items-center gap-2">
          {t("queue.title")}
          {live.length > 0 && <span className="text-xs font-normal text-ink-400">{t("queue.active", { n: live.length })}</span>}
        </span>
      }
      action={
        <div className="flex gap-1">
          {live.length > 0 && (
            <Button variant="ghost" onClick={() => api.cancelAll()}>
              {t("queue.cancel_all")}
            </Button>
          )}
          {done > 0 && (
            <Button variant="ghost" onClick={onClear}>
              {t("queue.clear_done")}
            </Button>
          )}
        </div>
      }
    >
      {jobs.length === 0 ? (
        <Empty icon={<ListChecks size={30} />} text={t("queue.empty")} />
      ) : (
        <ul className="max-h-[340px] space-y-2 overflow-y-auto pr-1">
          {jobs.map((j) => (
            <li key={j.id} className="rounded-xl border border-ink-800 bg-ink-850 px-4 py-3">
              <div className="flex items-center gap-3">
                <FileSearch size={16} className="shrink-0 text-ink-400" />
                <button className="min-w-0 flex-1 truncate text-left text-sm hover:text-gold-300 disabled:hover:text-inherit" title={j.input} disabled={j.status !== "completed"} onClick={() => onOpen(j)}>
                  {j.title}
                </button>
                <span className="shrink-0 text-xs text-ink-400">{formatBytes(j.bytes_in)}</span>
                <StatusBadge status={j.status} />
                {(j.status === "waiting" || j.status === "processing") && (
                  <button className="rounded p-1 text-ink-400 hover:bg-ink-700 hover:text-red-300" aria-label={t("common.cancel")} title={t("common.cancel")} onClick={() => api.cancelJob(j.id)}>
                    <X size={15} />
                  </button>
                )}
              </div>
              {j.status === "processing" && (
                <div className="mt-2.5 flex items-center gap-3">
                  <Progress value={j.progress} status={j.status} />
                  <span className="w-24 shrink-0 text-right text-[11px] text-ink-400">
                    {Math.round(j.progress * 100)}% · {t(`stage.${j.stage || "reading"}` as Key)}
                  </span>
                </div>
              )}
              {j.status === "failed" && <div className="selectable mt-1.5 text-xs text-red-300">{explain(t, j.error).text}</div>}
              {j.status === "completed" && j.finished > 0 && (
                <div className="mt-1 text-[11px] text-ink-400">
                  {t("queue.took", { t: formatDuration(j.finished - j.started) })} · <button className="text-gold-400 hover:underline" onClick={() => onOpen(j)}>{t("queue.view_result")}</button>
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}
