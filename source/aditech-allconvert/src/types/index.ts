export type JobStatus = "waiting" | "processing" | "completed" | "failed" | "cancelled";

export interface JobInfo {
  id: string;
  tool: string;
  title: string;
  input: string;
  output: string;
  status: JobStatus;
  progress: number;
  stage: string;
  error: string;
  result: unknown;
  bytes_in: number;
  bytes_out: number;
  created: number;
  started: number;
  finished: number;
}

export type Category = "image" | "document" | "audio" | "video" | "archive" | "model3d" | "font" | "executable" | "text" | "other";

export interface Detected {
  mime: string;
  real_ext: string;
  name_ext: string;
  category: Category;
  mismatch: boolean;
  description: string;
}

export interface Analysis {
  path: string;
  name: string;
  size: number;
  detected: Detected;
  modified: number;
  created: number;
  readonly: boolean;
  hidden: boolean;
  md5: string;
  sha1: string;
  sha256: string;
  width: number | null;
  height: number | null;
  integrity: "ok" | "damaged" | "unchecked";
  integrity_note: string;
}

export interface HistoryRow {
  id: string;
  tool: string;
  title: string;
  input: string;
  output: string;
  status: JobStatus;
  error: string;
  bytes_in: number;
  bytes_out: number;
  started: number;
  finished: number;
}

export interface Stats {
  total: number;
  completed: number;
  failed: number;
  cancelled: number;
  bytes_in: number;
  bytes_out: number;
  by_tool: [string, number][];
  last_7_days: [string, number][];
}

export interface RecentFile { path: string; name: string; size: number; kind: string; used: number; }
export interface DiskInfo { name: string; mount: string; fs: string; total: number; available: number; removable: boolean; }
export interface Resources { cpu_count: number; total_memory: number; used_memory: number; app_memory: number; app_cpu: number; }
export interface EngineStatus { id: string; name: string; found: boolean; path: string; version: string; source: string; homepage: string; license: string; used_by: string[]; }
export interface AppInfo { name: string; version: string; os: string; data_dir: string; temp_dir: string; engines_dir: string; cpu_count: number; }
export interface Queued { path: string; job_id: string | null; error: string | null; }
export type Settings = Record<string, string>;

export interface Formats { image_write: string[]; video_out: string[]; audio_out: string[]; archive_create: string[]; archive_extract: string[]; }
export interface Comparison { a: [number, number]; b: [number, number]; identical: boolean; changed: number; psnr: number; ssim: number; diff: string; }
export interface MediaStream { index: number; kind: string; codec: string; width: number; height: number; fps: number; sample_rate: number; channels: number; bitrate: number; language: string; }
export interface MediaInfo { duration: number; format: string; bitrate: number; size: number; streams: MediaStream[]; tags: Record<string, unknown>; }
export interface ArchiveEntry { name: string; size: number; packed: number; dir: boolean; encrypted: boolean; }
export interface ModelInfo { format: string; meshes: number; vertices: number; triangles: number; min: number[]; max: number[]; size: number[]; has_normals: boolean; has_uvs: boolean; has_colors: boolean; materials: number; names: string[]; }
export interface ModelPreview { info: ModelInfo; glb: string; }
export interface RenamePlan { from: string; to: string; problem: string; }
export interface MetaItem { group: string; key: string; value: string; }
export interface CleanItem { path: string; name: string; size: number; dir: boolean; age_days: number; }
export interface DeleteResult { done: number; failed: [string, string][]; }
export interface SizeItem { name: string; path: string; size: number; files: number; dir: boolean; }
export interface FolderReport { root: string; total: number; files: number; children: SizeItem[]; largest: SizeItem[]; by_ext: SizeItem[]; }
export interface DupReport { scanned: number; wasted: number; groups: { size: number; hash: string; files: string[] }[]; }
export interface CompareResult { identical: boolean; size_a: number; size_b: number; first_difference: number | null; sha256_a: string; sha256_b: string; text_diff: string | null; lines_added: number; lines_removed: number; }
