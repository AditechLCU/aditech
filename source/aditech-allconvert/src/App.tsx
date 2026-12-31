import { getCurrentWebview } from "@tauri-apps/api/webview";
import { AlertTriangle, CheckCircle2, X } from "lucide-react";
import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { Sidebar } from "./components/Sidebar";
import { cx } from "./components/ui";
import { NAV, type PageId } from "./features/nav";
import { useJobs, usePoll } from "./hooks/useJobs";
import { useI18n } from "./i18n";
import { Dashboard } from "./pages/Dashboard";
import { AppContext, routeDrop } from "./components/tool";
import { ArchivePage } from "./pages/ArchivePage";
import { DocumentPage } from "./pages/DocumentPage";
import { FilesPage } from "./pages/FilesPage";
import { ImagePage } from "./pages/ImagePage";
import { MediaPage } from "./pages/MediaPage";
import { History } from "./pages/History";
import { Settings } from "./pages/Settings";
import { api } from "./services/api";
import type { JobInfo, Settings as S } from "./types";

const Model3dPage = lazy(() => import("./pages/Model3dPage").then((m) => ({ default: m.Model3dPage })));
const DevPage = lazy(() => import("./pages/DevPage").then((m) => ({ default: m.DevPage })));

interface Toast { id: number; ok: boolean; text: string }

export default function App() {
  const { t, setPref } = useI18n();
  const [page, setPage] = useState<PageId>("dashboard");
  const [dragging, setDragging] = useState(false);
  const [settings, setSettings] = useState<S | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [refreshKey, setRefreshKey] = useState(0);
  const info = usePoll(() => api.appInfo(), 0);

  const toast = useCallback((ok: boolean, text: string) => {
    const id = Date.now() + Math.random();
    setToasts((v) => [...v.slice(-3), { id, ok, text }]);
    setTimeout(() => setToasts((v) => v.filter((x) => x.id !== id)), 5000);
  }, []);

  const onFinished = useCallback(
    (j: JobInfo) => {
      setRefreshKey((k) => k + 1);
      if (settings?.notifications === "false" || j.status === "cancelled") return;
      toast(j.status === "completed", j.status === "completed" ? t("toast.done", { name: j.title }) : t("toast.failed", { name: j.title }));
    },
    [settings, t, toast],
  );
  const { jobs, clearFinished } = useJobs(onFinished);

  useEffect(() => {
    api.getSettings().then((s) => {
      setSettings(s);
      setPref(s.language);
    });
  }, [setPref]);

  useEffect(() => {
    document.documentElement.dataset.theme = settings?.theme ?? "dark";
  }, [settings?.theme]);

  const addFiles = useCallback(
    async (paths: string[]) => {
      if (!paths.length) return;
      const r = await api.analyzeFiles(paths);
      const bad = r.filter((q) => q.error);
      if (bad.length) toast(false, t("toast.skipped", { n: bad.length, why: bad[0].error ?? "" }));
      if (r.some((q) => q.job_id)) setPage("dashboard");
      setRefreshKey((k) => k + 1);
    },
    [t, toast],
  );

  // real file paths come from the Tauri window, not from HTML5 drag & drop
  useEffect(() => {
    let un: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((e) => {
        if (e.payload.type === "enter" || e.payload.type === "over") setDragging(true);
        else if (e.payload.type === "leave") setDragging(false);
        else if (e.payload.type === "drop") {
          setDragging(false);
          if (!routeDrop(e.payload.paths)) addFiles(e.payload.paths);
        }
      })
      .then((u) => (un = u));
    return () => un?.();
  }, [addFiles]);

  // development builds only: files "dropped" by the test harness
  useEffect(() => {
    if (!import.meta.env.DEV) return;
    let un: (() => void) | undefined;
    import("@tauri-apps/api/event").then(({ listen }) =>
      listen<string>("debug-drop", (e) => {
        const [pg, list] = e.payload.split("|");
        setPage(pg as PageId);
        setTimeout(() => routeDrop(list.split(";").filter(Boolean)), 400);
      }).then((u) => (un = u)),
    );
    return () => un?.();
  }, []);

  const change = async (k: string, v: string) => {
    await api.setSetting(k, v);
    const s = await api.getSettings();
    setSettings(s);
    if (k === "language") setPref(v);
  };

  const active = jobs.filter((j) => j.status === "processing" || j.status === "waiting").length;
  const nav = NAV.find((n) => n.id === page)!;
  const ctx = { jobs, toast, go: (p: string) => setPage(p as PageId) };
  return (
    <AppContext.Provider value={ctx}>
    <div className="flex h-full">
      <Sidebar page={page} onPage={setPage} active={active} version={info.data?.version ?? ""} />
      <main className="flex min-w-0 flex-1 flex-col">
        <header className="flex items-center justify-between border-b border-ink-800 px-8 py-5">
          <div>
            <h1 className="text-xl font-semibold">{t(nav.label)}</h1>
            <p className="mt-0.5 text-sm text-ink-400">{t(`sub.${page}`)}</p>
          </div>
          {active > 0 && <div className="rounded-full border border-gold-500/40 bg-gold-500/10 px-3 py-1 text-xs text-gold-300">{t("queue.active", { n: active })}</div>}
        </header>
        <div className="flex-1 overflow-y-auto px-8 py-6">
          {page === "dashboard" && <Dashboard jobs={jobs} dragging={dragging} onFiles={addFiles} onClear={clearFinished} onPage={setPage} refreshKey={refreshKey} />}
          {page === "files" && <FilesPage onAnalyze={addFiles} />}
          {page === "image" && <ImagePage />}
          {page === "document" && <DocumentPage />}
          {page === "audio" && <MediaPage key="audio" kind="audio" />}
          {page === "video" && <MediaPage key="video" kind="video" />}
          {page === "archive" && <ArchivePage />}
          {page === "dev" && <Suspense fallback={null}><DevPage /></Suspense>}
          {page === "model3d" && <Suspense fallback={null}><Model3dPage /></Suspense>}
          {page === "history" && <History refreshKey={refreshKey} />}
          {page === "settings" && settings && <Settings settings={settings} onChange={change} />}
        </div>
      </main>
      {dragging && page !== "dashboard" && <div className="pointer-events-none fixed inset-3 z-30 rounded-2xl border-2 border-dashed border-gold-400 bg-gold-500/5" />}
      <div className="fixed bottom-5 right-5 z-50 flex w-80 flex-col gap-2" aria-live="polite">
        {toasts.map((x) => (
          <div key={x.id} className={cx("flex items-start gap-2 rounded-xl border px-4 py-3 text-sm shadow-xl animate-fade-in", x.ok ? "border-emerald-500/30 bg-ink-850 text-emerald-200" : "border-red-500/30 bg-ink-850 text-red-200")}>
            {x.ok ? <CheckCircle2 size={16} className="mt-0.5 shrink-0" /> : <AlertTriangle size={16} className="mt-0.5 shrink-0" />}
            <span className="min-w-0 flex-1 break-words">{x.text}</span>
            <button onClick={() => setToasts((v) => v.filter((y) => y.id !== x.id))} aria-label={t("common.close")} className="text-ink-400 hover:text-ink-100"><X size={14} /></button>
          </div>
        ))}
      </div>
    </div>
    </AppContext.Provider>
  );
}
