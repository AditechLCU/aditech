import { FolderOpen, History as HistoryIcon, Search, Trash2 } from "lucide-react";
import { useState } from "react";
import { Button, Card, Confirm, Empty, StatusBadge, inputCls } from "../components/ui";
import { usePoll } from "../hooks/useJobs";
import { useI18n, type Key } from "../i18n";
import { api, formatBytes, formatDuration } from "../services/api";

export function History({ refreshKey }: { refreshKey: number }) {
  const { t, locale } = useI18n();
  const [q, setQ] = useState("");
  const [ask, setAsk] = useState(false);
  const h = usePoll(() => api.history(500, q), 0, [q, refreshKey]);
  return (
    <Card
      title={t("nav.history")}
      action={
        <div className="flex items-center gap-2">
          <label className="relative">
            <Search size={14} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-ink-400" />
            <input className={`${inputCls} w-64 pl-8`} placeholder={t("history.search")} value={q} onChange={(e) => setQ(e.target.value)} aria-label={t("history.search")} />
          </label>
          <Button variant="danger" disabled={!h.data?.length} onClick={() => setAsk(true)}>
            <Trash2 size={14} /> {t("history.clear")}
          </Button>
        </div>
      }
    >
      {!h.data || h.data.length === 0 ? (
        <Empty icon={<HistoryIcon size={30} />} text={q ? t("history.no_match") : t("dash.no_history")} />
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead>
              <tr className="border-b border-ink-700 text-left text-xs text-ink-400">
                <th className="py-2 pr-3 font-medium">{t("history.file")}</th>
                <th className="py-2 pr-3 font-medium">{t("history.tool")}</th>
                <th className="py-2 pr-3 font-medium">{t("history.status")}</th>
                <th className="py-2 pr-3 font-medium">{t("analysis.size")}</th>
                <th className="py-2 pr-3 font-medium">{t("history.time")}</th>
                <th className="py-2 pr-3 font-medium">{t("history.when")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {h.data.map((r) => (
                <tr key={r.id} className="border-b border-ink-800 last:border-0">
                  <td className="max-w-[320px] py-2.5 pr-3">
                    <div className="truncate" title={r.input}>{r.title}</div>
                    {r.error && <div className="selectable truncate text-xs text-red-300" title={r.error}>{r.error}</div>}
                  </td>
                  <td className="py-2.5 pr-3 text-ink-300">{t(`tool.${r.tool}` as Key)}</td>
                  <td className="py-2.5 pr-3"><StatusBadge status={r.status} /></td>
                  <td className="py-2.5 pr-3 text-ink-300">{formatBytes(r.bytes_in)}</td>
                  <td className="py-2.5 pr-3 text-ink-300">{formatDuration(r.finished - r.started)}</td>
                  <td className="py-2.5 pr-3 text-ink-300">{new Date(r.finished).toLocaleString(locale)}</td>
                  <td className="py-2.5 text-right whitespace-nowrap">
                    <button className="rounded p-1.5 text-ink-400 hover:bg-ink-800 hover:text-gold-300" title={t("common.show_in_folder")} aria-label={t("common.show_in_folder")} onClick={() => api.reveal(r.output || r.input).catch(() => {})}>
                      <FolderOpen size={14} />
                    </button>
                    <button className="rounded p-1.5 text-ink-400 hover:bg-ink-800 hover:text-red-300" title={t("history.delete")} aria-label={t("history.delete")} onClick={() => api.deleteHistory(r.id).then(h.reload)}>
                      <Trash2 size={14} />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <Confirm open={ask} title={t("history.clear")} body={t("history.clear_body")} confirm={t("history.clear")} onCancel={() => setAsk(false)} onConfirm={() => api.clearHistory().then(() => (setAsk(false), h.reload()))} />
    </Card>
  );
}
