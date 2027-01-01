// Thin typed wrappers around the Rust commands. Nothing here fakes a result.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ArchiveEntry, CleanItem, Comparison, DeleteResult, Formats, MediaInfo, MetaItem, ModelPreview, RenamePlan, AppInfo, DiskInfo, EngineStatus, HistoryRow, JobInfo, Queued, RecentFile, Resources, Settings, Stats } from "../types";

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  openUpdate: (lang: string) => invoke<void>("open_update", { lang }),
  getSettings: () => invoke<Settings>("get_settings"),
  setSetting: (key: string, value: string) => invoke<void>("set_setting", { key, value }),
  analyzeFiles: (paths: string[]) => invoke<Queued[]>("analyze_files", { paths }),
  listJobs: () => invoke<JobInfo[]>("list_jobs"),
  cancelJob: (id: string) => invoke<boolean>("cancel_job", { id }),
  cancelAll: () => invoke<void>("cancel_all_jobs"),
  clearFinished: () => invoke<void>("clear_finished_jobs"),
  history: (limit = 200, query = "") => invoke<HistoryRow[]>("get_history", { limit, query }),
  deleteHistory: (id: string) => invoke<void>("delete_history", { id }),
  clearHistory: () => invoke<void>("clear_history"),
  stats: () => invoke<Stats>("get_stats"),
  recent: (limit = 12) => invoke<RecentFile[]>("get_recent", { limit }),
  clearRecent: () => invoke<void>("clear_recent"),
  disks: () => invoke<DiskInfo[]>("get_disks"),
  resources: () => invoke<Resources>("get_resources"),
  engines: () => invoke<EngineStatus[]>("check_engines"),
  reveal: (path: string) => invoke<void>("reveal_path", { path }),
  installEngine: (id: string) => invoke<string>("install_engine", { id }),
  formats: () => invoke<Formats>("formats"),
  thumbnail: (path: string, size = 160) => invoke<string>("thumbnail", { path, size }),
  convertImages: (paths: string[], options: object) => invoke<Queued[]>("convert_images", { paths, options }),
  compareImages: (a: string, b: string) => invoke<Comparison>("compare_images", { a, b }),
  convertPdf: (paths: string[], options: object) => invoke<Queued[]>("convert_pdf", { paths, options }),
  pdfInfo: (path: string, password = "") => invoke<{ pages: number; encrypted: boolean }>("pdf_info", { path, password }),
  convertOffice: (paths: string[], to: string, outputDir = "") => invoke<Queued[]>("convert_office", { paths, to, outputDir }),
  convertText: (paths: string[], to: string, outputDir = "") => invoke<Queued[]>("convert_text", { paths, to, outputDir }),
  documentTargets: (path: string) => invoke<{ kind: string; office: string[]; text: string[] }>("document_targets", { path }),
  convertMedia: (paths: string[], options: object) => invoke<Queued[]>("convert_media", { paths, options }),
  mergeMedia: (paths: string[], options: object) => invoke<Queued>("merge_media", { paths, options }),
  probeMedia: (path: string) => invoke<MediaInfo>("probe_media", { path }),
  mediaFrame: (path: string, at: number, size = 480) => invoke<string>("media_frame", { path, at, size }),
  createArchive: (paths: string[], options: object) => invoke<Queued>("create_archive", { paths, options }),
  extractArchives: (paths: string[], options: object) => invoke<Queued[]>("extract_archives", { paths, options }),
  listArchive: (path: string, password = "") => invoke<ArchiveEntry[]>("list_archive", { path, password }),
  convertModels: (paths: string[], options: object) => invoke<Queued[]>("convert_models", { paths, options }),
  previewModel: (path: string) => invoke<ModelPreview>("preview_model", { path }),
  scanFolder: (path: string) => invoke<Queued>("scan_folder", { path }),
  findDuplicates: (paths: string[], minSize = 1) => invoke<Queued>("find_duplicates", { paths, minSize }),
  compareFiles: (a: string, b: string) => invoke<Queued>("compare_files", { a, b }),
  renamePreview: (paths: string[], rule: object) => invoke<RenamePlan[]>("rename_preview", { paths, rule }),
  renameApply: (plans: RenamePlan[]) => invoke<{ renamed: number; failed: [string, string][] }>("rename_apply", { plans }),
  readMetadata: (path: string) => invoke<MetaItem[]>("read_metadata", { path }),
  stripMetadata: (paths: string[]) => invoke<Queued[]>("strip_metadata", { paths }),
  splitFile: (path: string, sizeMb: number) => invoke<Queued>("split_file", { path, sizeMb }),
  joinFiles: (path: string) => invoke<Queued>("join_files", { path }),
  scanTemp: (minAgeDays = 1) => invoke<CleanItem[]>("scan_temp", { minAgeDays }),
  scanEmptyFolders: (path: string) => invoke<string[]>("scan_empty_folders", { path }),
  removeEmptyFolders: (dirs: string[]) => invoke<DeleteResult>("remove_empty_folders", { dirs }),
  recycle: (paths: string[]) => invoke<DeleteResult>("recycle_paths", { paths }),
  readFileBase64: (path: string) => invoke<string>("read_file_base64", { path }),
  writeOutputFile: (path: string, content: string, base64 = false) => invoke<void>("write_output_file", { path, content, base64 }),
  onJob: (cb: (j: JobInfo) => void): Promise<UnlistenFn> => listen<JobInfo>("job-update", (e) => cb(e.payload)),
};

export function formatBytes(n: number, digits = 1): string {
  if (!Number.isFinite(n) || n < 0) return "–";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${i === 0 ? v : v.toFixed(digits)} ${u[i]}`;
}

export function formatDuration(ms: number): string {
  if (ms < 1000) return `${Math.max(0, Math.round(ms))} ms`;
  const s = ms / 1000;
  if (s < 60) return `${s.toFixed(1)} s`;
  const m = Math.floor(s / 60);
  return `${m}:${String(Math.round(s % 60)).padStart(2, "0")}`;
}
