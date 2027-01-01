import { NAV, type PageId } from "../features/nav";
import { RefreshCw } from "lucide-react";
import { useI18n } from "../i18n";
import { api } from "../services/api";
import { cx } from "./ui";

export function Sidebar({ page, onPage, active, version }: { page: PageId; onPage: (p: PageId) => void; active: number; version: string }) {
  const { t, lang } = useI18n();
  return (
    <aside className="flex w-60 shrink-0 flex-col border-r border-ink-800 bg-ink-900">
      <div className="flex items-center gap-3 px-5 pb-5 pt-6">
        <img src="/logo.png" alt="" className="h-9 w-9" draggable={false} />
        <div className="leading-tight">
          <div className="text-[15px] font-semibold tracking-wide">AllConvert</div>
          <div className="text-[11px] uppercase tracking-[.18em] text-gold-500">Aditech</div>
        </div>
      </div>
      <nav className="flex-1 space-y-0.5 overflow-y-auto px-3" aria-label={t("nav.label")}>
        {NAV.map((n, i) => {
          const Icon = n.icon;
          const on = n.id === page;
          return (
            <div key={n.id}>
              {(i === 9) && <div className="mx-2 my-3 border-t border-ink-800" />}
              <button
                onClick={() => onPage(n.id)}
                aria-current={on ? "page" : undefined}
                className={cx(
                  "group flex w-full items-center gap-3 rounded-lg px-3 py-2.5 text-left text-sm transition-colors",
                  on ? "bg-gold-500/12 text-gold-300" : "text-ink-300 hover:bg-ink-800 hover:text-ink-100",
                )}
              >
                <Icon size={17} className={on ? "text-gold-400" : "text-ink-400 group-hover:text-ink-300"} />
                <span className="flex-1 truncate">{t(n.label)}</span>
                {n.id === "dashboard" && active > 0 && <span className="rounded-full bg-gold-500 px-1.5 text-[10px] font-bold text-ink-950">{active}</span>}
                {n.phase > 0 && <span className="text-[10px] text-ink-600">{t("nav.soon")}</span>}
              </button>
            </div>
          );
        })}
      </nav>
      <div className="flex items-center justify-between px-5 py-4 text-[11px] text-ink-600">
        <span>v{version}</span>
        <button onClick={() => void api.openUpdate(lang)} className="flex items-center gap-1.5 rounded-md border border-ink-700 px-2 py-1 text-ink-300 transition-colors hover:border-gold-500 hover:text-gold-300">
          <RefreshCw size={12} /> {t("nav.update")}
        </button>
      </div>
    </aside>
  );
}
