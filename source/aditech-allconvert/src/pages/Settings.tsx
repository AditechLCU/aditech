import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CheckCircle2, CircleDashed, ExternalLink, FolderOpen, RefreshCw, RotateCcw } from "lucide-react";
import { useState } from "react";
import { Button, Card, Field, Toggle, selectCls } from "../components/ui";
import { usePoll } from "../hooks/useJobs";
import { LANGS, useI18n } from "../i18n";
import { api } from "../services/api";
import type { Settings as S } from "../types";

export function Settings({ settings, onChange }: { settings: S; onChange: (k: string, v: string) => Promise<void> }) {
  const { t } = useI18n();
  const info = usePoll(() => api.appInfo(), 0);
  const [engKey, setEngKey] = useState(0);
  const engines = usePoll(() => api.engines(), 0, [engKey]);
  const [err, setErr] = useState<string | null>(null);
  const set = (k: string, v: string) => onChange(k, v).then(() => setErr(null)).catch((e) => setErr(String(e)));
  const pickDir = async (k: string) => {
    const r = await open({ directory: true, multiple: false });
    if (typeof r === "string") await set(k, r);
  };
  const pickExe = async (k: string) => {
    const r = await open({ multiple: false, filters: [{ name: "Program", extensions: ["exe"] }] });
    if (typeof r === "string") {
      await set(k, r);
      setEngKey((x) => x + 1);
    }
  };
  const cpus = info.data?.cpu_count ?? 8;
  const sel = `${selectCls} min-w-48`;
  return (
    <div className="space-y-5">
      {err && <div className="selectable rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-3 text-sm text-red-300">{err}</div>}
      <Card title={t("settings.general")}>
        <Field label={t("settings.language")}>
          <select className={sel} value={settings.language} onChange={(e) => set("language", e.target.value)} aria-label={t("settings.language")}>
            <option value="auto">{t("settings.lang_auto")}</option>
            {LANGS.map((l) => (
              <option key={l.code} value={l.code}>{l.name}</option>
            ))}
          </select>
        </Field>
        <Field label={t("settings.theme")}>
          <select className={sel} value={settings.theme} onChange={(e) => set("theme", e.target.value)} aria-label={t("settings.theme")}>
            <option value="dark">{t("settings.theme_dark")}</option>
            <option value="black">{t("settings.theme_black")}</option>
          </select>
        </Field>
        <Field label={t("settings.notifications")} hint={t("settings.notifications_hint")}>
          <Toggle checked={settings.notifications !== "false"} onChange={(v) => set("notifications", String(v))} label={t("settings.notifications")} />
        </Field>
      </Card>

      <Card title={t("settings.output")}>
        <Field label={t("settings.output_dir")} hint={settings.output_dir || t("settings.output_same")}>
          {settings.output_dir && (
            <Button variant="ghost" onClick={() => set("output_dir", "")} title={t("settings.reset")}><RotateCcw size={14} /></Button>
          )}
          <Button onClick={() => pickDir("output_dir")}><FolderOpen size={14} /> {t("settings.choose")}</Button>
        </Field>
        <Field label={t("settings.image_quality")} hint={t("settings.image_quality_hint")}>
          <input type="range" min={1} max={100} value={settings.image_quality} onChange={(e) => set("image_quality", e.target.value)} className="w-40 accent-[var(--color-gold-500)]" aria-label={t("settings.image_quality")} />
          <span className="w-9 text-right text-sm tabular-nums">{settings.image_quality}</span>
        </Field>
        <Field label={t("settings.video_resolution")}>
          <select className={sel} value={settings.video_resolution} onChange={(e) => set("video_resolution", e.target.value)} aria-label={t("settings.video_resolution")}>
            <option value="source">{t("settings.res_source")}</option>
            {["2160", "1440", "1080", "720", "480"].map((r) => (
              <option key={r} value={r}>{r === "2160" ? "4K (2160p)" : `${r}p`}</option>
            ))}
          </select>
        </Field>
      </Card>

      <Card title={t("settings.performance")}>
        <Field label={t("settings.max_parallel")} hint={t("settings.max_parallel_hint", { n: cpus })}>
          <select className={sel} value={settings.max_parallel} onChange={(e) => set("max_parallel", e.target.value)} aria-label={t("settings.max_parallel")}>
            {Array.from({ length: Math.min(16, Math.max(cpus, 1)) }, (_, i) => i + 1).map((n) => (
              <option key={n} value={n}>{n}</option>
            ))}
          </select>
        </Field>
        <Field label={t("settings.hw_accel")} hint={t("settings.hw_accel_hint")}>
          <select className={sel} value={settings.hw_accel} onChange={(e) => set("hw_accel", e.target.value)} aria-label={t("settings.hw_accel")}>
            <option value="auto">{t("settings.hw_auto")}</option>
            <option value="nvidia">NVIDIA (NVENC)</option>
            <option value="intel">Intel (Quick Sync)</option>
            <option value="amd">AMD (AMF)</option>
            <option value="off">{t("settings.hw_off")}</option>
          </select>
        </Field>
        <Field label={t("settings.max_file")} hint={t("settings.max_file_hint")}>
          <select className={sel} value={settings.max_file_mb} onChange={(e) => set("max_file_mb", e.target.value)} aria-label={t("settings.max_file")}>
            <option value="0">{t("settings.no_limit")}</option>
            {[512, 2048, 8192, 32768].map((mb) => (
              <option key={mb} value={mb}>{mb >= 1024 ? `${mb / 1024} GB` : `${mb} MB`}</option>
            ))}
          </select>
        </Field>
        <Field label={t("settings.temp_dir")} hint={settings.temp_dir || info.data?.temp_dir}>
          {settings.temp_dir && (
            <Button variant="ghost" onClick={() => set("temp_dir", "")} title={t("settings.reset")}><RotateCcw size={14} /></Button>
          )}
          <Button onClick={() => pickDir("temp_dir")}><FolderOpen size={14} /> {t("settings.choose")}</Button>
        </Field>
        <Field label={t("settings.auto_cleanup")} hint={t("settings.auto_cleanup_hint")}>
          <Toggle checked={settings.auto_cleanup !== "false"} onChange={(v) => set("auto_cleanup", String(v))} label={t("settings.auto_cleanup")} />
        </Field>
      </Card>

      <Card title={t("settings.engines")} action={<Button variant="ghost" onClick={() => setEngKey((x) => x + 1)}><RefreshCw size={14} /> {t("settings.recheck")}</Button>}>
        <p className="mb-3 text-xs text-ink-400">{t("settings.engines_hint")}</p>
        <div className="divide-y divide-ink-800">
          {(engines.data ?? []).filter((e) => e.id !== "ffprobe").map((e) => {
            const key = `${e.id}_path`;
            return (
              <div key={e.id} className="flex items-center gap-3 py-3">
                {e.found ? <CheckCircle2 size={17} className="shrink-0 text-emerald-400" /> : <CircleDashed size={17} className="shrink-0 text-ink-600" />}
                <div className="min-w-0 flex-1">
                  <div className="text-sm">{e.name} <span className="text-xs text-ink-400">· {e.license}</span></div>
                  <div className="selectable truncate text-xs text-ink-400" title={e.path}>{e.found ? `${e.version || t("settings.engine_found")} — ${e.path}` : t("settings.engine_missing")}</div>
                </div>
                <Button variant="ghost" onClick={() => openUrl(e.homepage)} title={e.homepage}><ExternalLink size={14} /> {t("settings.website")}</Button>
                {settings[key] && <Button variant="ghost" onClick={() => set(key, "").then(() => setEngKey((x) => x + 1))} title={t("settings.reset")}><RotateCcw size={14} /></Button>}
                <Button onClick={() => pickExe(key)}>{t("settings.set_path")}</Button>
              </div>
            );
          })}
          {!engines.data && <div className="py-4 text-sm text-ink-400">{t("settings.checking")}</div>}
        </div>
      </Card>

      <Card title={t("settings.about")}>
        <div className="selectable space-y-1 text-sm text-ink-300">
          <div>Aditech AllConvert v{info.data?.version} · {info.data?.os}</div>
          <div className="text-xs text-ink-400">{t("settings.data_dir")}: {info.data?.data_dir}</div>
          <div className="text-xs text-ink-400">{t("settings.offline_note")}</div>
        </div>
      </Card>
    </div>
  );
}
