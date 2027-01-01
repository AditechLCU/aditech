//! Tauri commands: the only way the UI talks to the engine.

use crate::converters::{analyzer, image as img};
use crate::database::{Db, HistoryRow, RecentFile, Stats};
use crate::engine::deps::{self, EngineStatus};
use crate::engine::jobs::{now_ms, JobInfo, JobManager};
use crate::engine::system::{self, DiskInfo, Monitor, Resources};
use crate::security;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

pub struct AppState {
    pub db: Arc<Db>,
    pub jobs: JobManager,
    pub data_dir: PathBuf,
    pub engines_dir: PathBuf,
    pub default_temp: PathBuf,
    pub monitor: Mutex<Monitor>,
}

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Defaults for every setting; the UI only ever sees complete settings.
pub fn default_settings() -> HashMap<String, String> {
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    [
        ("language", "auto".to_string()),
        ("theme", "dark".to_string()),
        ("output_dir", String::new()),
        ("image_quality", "90".to_string()),
        ("video_resolution", "source".to_string()),
        ("max_parallel", (cpus / 2).max(1).to_string()),
        ("temp_dir", String::new()),
        ("auto_cleanup", "true".to_string()),
        ("hw_accel", "auto".to_string()),
        ("ffmpeg_path", String::new()),
        ("blender_path", String::new()),
        ("tesseract_path", String::new()),
        ("libreoffice_path", String::new()),
        ("imagemagick_path", String::new()),
        ("notifications", "true".to_string()),
        ("max_file_mb", "0".to_string()),
        ("overwrite", "never".to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

fn setting(state: &AppState, key: &str) -> String {
    state.db.get_setting(key).unwrap_or_else(|| default_settings().get(key).cloned().unwrap_or_default())
}

fn max_bytes(state: &AppState) -> u64 {
    setting(state, "max_file_mb").parse::<u64>().unwrap_or(0) * 1024 * 1024
}

/// Applies settings that change how the engine runs.
pub fn apply_engine_settings(state: &AppState) {
    state.jobs.set_max_parallel(setting(state, "max_parallel").parse().unwrap_or(2));
    state.jobs.set_auto_cleanup(setting(state, "auto_cleanup") != "false");
    let t = setting(state, "temp_dir");
    state.jobs.set_temp_root(if t.trim().is_empty() { state.default_temp.clone() } else { PathBuf::from(t) });
}

#[derive(Serialize)]
pub struct AppInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub os: String,
    pub data_dir: String,
    pub temp_dir: String,
    pub engines_dir: String,
    pub cpu_count: usize,
}

#[tauri::command]
pub fn app_info(state: State<AppState>) -> AppInfo {
    AppInfo {
        name: "Aditech AllConvert",
        version: env!("ADITECH_VERSION"),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        data_dir: state.data_dir.display().to_string(),
        temp_dir: state.jobs.temp_root().display().to_string(),
        engines_dir: state.engines_dir.display().to_string(),
        cpu_count: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
    }
}

/// The update window of Aditech programs, in the language of this one.
#[tauri::command]
pub fn open_update(lang: String) {
    aditech_update::language(&lang);
    aditech_update::open();
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> CmdResult<HashMap<String, String>> {
    let mut s = default_settings();
    s.extend(state.db.all_settings().map_err(err)?);
    Ok(s)
}

#[tauri::command]
pub fn set_setting(state: State<AppState>, key: String, value: String) -> CmdResult<()> {
    if !default_settings().contains_key(&key) {
        return Err(format!("unknown setting: {key}"));
    }
    let value = match key.as_str() {
        "max_parallel" => value.parse::<usize>().map_err(|_| "must be a number".to_string())?.clamp(1, 32).to_string(),
        "image_quality" => value.parse::<u32>().map_err(|_| "must be a number".to_string())?.clamp(1, 100).to_string(),
        "max_file_mb" => value.parse::<u64>().map_err(|_| "must be a number".to_string())?.to_string(),
        "output_dir" | "temp_dir" if !value.trim().is_empty() => {
            let p = PathBuf::from(value.trim());
            std::fs::create_dir_all(&p).map_err(|e| format!("cannot use this folder: {e}"))?;
            p.display().to_string()
        }
        _ => value,
    };
    state.db.set_setting(&key, &value).map_err(err)?;
    apply_engine_settings(&state);
    Ok(())
}

/// Setting key that overrides an engine's location.
fn engine_setting(id: &str) -> String {
    match id {
        "ffprobe" => "ffmpeg_path".into(),
        other => format!("{other}_path"),
    }
}

/// Where an engine is (no version probe). ffprobe sits next to ffmpeg.
pub fn engine_path(state: &AppState, id: &str) -> Option<PathBuf> {
    let def = deps::def(id)?;
    let mut ov = state.db.get_setting(&engine_setting(id));
    if id == "ffprobe" {
        ov = ov.map(|p| {
            let pb = PathBuf::from(&p);
            if pb.is_file() { pb.parent().map(|d| d.display().to_string()).unwrap_or(p) } else { p }
        });
    }
    deps::find_path(def, ov.as_deref(), &state.engines_dir).map(|(p, _)| p)
}

/// Expands folders (one level) and validates every input file.
pub fn expand_inputs(paths: &[String], limit: u64) -> Vec<(PathBuf, Result<u64, String>)> {
    let mut files: Vec<PathBuf> = Vec::new();
    for p in paths {
        let pb = PathBuf::from(p);
        if pb.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&pb) {
                let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                v.sort();
                files.extend(v);
            }
        } else {
            files.push(pb);
        }
    }
    files.into_iter().map(|p| {
        let r = security::validate_input(&p, limit).map_err(|e| e.to_string());
        (p, r)
    }).collect()
}

/// Queues one job per input file. `make` builds the task for a file.
pub fn queue_each<T: crate::engine::jobs::Task>(state: &AppState, tool: &str, paths: &[String], mut make: impl FnMut(PathBuf) -> T) -> Vec<Queued> {
    let limit = max_bytes(state);
    expand_inputs(paths, limit)
        .into_iter()
        .map(|(p, r)| {
            let path = p.display().to_string();
            match r {
                Ok(size) => {
                    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.clone());
                    let kind = security::detect(&p).ok().and_then(|d| serde_json::to_value(d.category).ok()).and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
                    let _ = state.db.touch_recent(&RecentFile { path: path.clone(), name: name.clone(), size: size as i64, kind, used: now_ms() });
                    let id = state.jobs.submit(tool, &name, &path, size, make(p));
                    Queued { path, job_id: Some(id), error: None }
                }
                Err(e) => Queued { path, job_id: None, error: Some(e) },
            }
        })
        .collect()
}

#[derive(Serialize)]
pub struct Queued {
    pub path: String,
    pub job_id: Option<String>,
    pub error: Option<String>,
}

/// Adds dropped / picked files to the queue for analysis. Folders are expanded (one level deep for safety).
#[tauri::command]
pub fn analyze_files(state: State<AppState>, paths: Vec<String>) -> Vec<Queued> {
    let limit = max_bytes(&state);
    queue_each(&state, "analyze", &paths, |p| analyzer::task(p, limit))
}

// ------------------------------------------------------------------ images

#[tauri::command]
pub fn convert_images(state: State<AppState>, paths: Vec<String>, options: img::ImageOptions) -> Vec<Queued> {
    let mut o = options;
    o.magick = engine_path(&state, "imagemagick");
    if o.quality == 0 && o.format != "same" {
        o.quality = setting(&state, "image_quality").parse().unwrap_or(90);
    }
    let out_default = setting(&state, "output_dir");
    queue_each(&state, "image", &paths, |p| img::task(p, o.clone(), out_default.clone()))
}

#[tauri::command]
pub async fn compare_images(state: State<'_, AppState>, a: String, b: String) -> CmdResult<img::Comparison> {
    let magick = engine_path(&state, "imagemagick");
    tauri::async_runtime::spawn_blocking(move || img::compare(std::path::Path::new(&a), std::path::Path::new(&b), magick.as_deref())).await.map_err(err)?
}

/// Small preview (data URL) of an image, PDF page or video frame.
#[tauri::command]
pub async fn thumbnail(state: State<'_, AppState>, path: String, size: Option<u32>) -> CmdResult<String> {
    let magick = engine_path(&state, "imagemagick");
    let ffmpeg = engine_path(&state, "ffmpeg");
    let size = size.unwrap_or(320);
    tauri::async_runtime::spawn_blocking(move || crate::converters::preview::thumbnail(std::path::Path::new(&path), size, magick.as_deref(), ffmpeg.as_deref())).await.map_err(err)?
}

#[tauri::command]
pub fn install_engine(state: State<AppState>, id: String) -> CmdResult<String> {
    let name = deps::def(&id).map(|d| d.name).unwrap_or("engine");
    if crate::engine::install::winget_id(&id).is_none() {
        return Err("this engine cannot be installed automatically".into());
    }
    Ok(state.jobs.submit("install", name, &id, 0, crate::engine::install::task(id.clone())))
}

#[tauri::command]
pub fn list_jobs(state: State<AppState>) -> Vec<JobInfo> {
    state.jobs.list()
}

#[tauri::command]
pub fn cancel_job(state: State<AppState>, id: String) -> bool {
    state.jobs.cancel(&id)
}

#[tauri::command]
pub fn cancel_all_jobs(state: State<AppState>) {
    state.jobs.cancel_all()
}

#[tauri::command]
pub fn clear_finished_jobs(state: State<AppState>) {
    state.jobs.clear_finished()
}

#[tauri::command]
pub fn get_history(state: State<AppState>, limit: Option<i64>, query: Option<String>) -> CmdResult<Vec<HistoryRow>> {
    state.db.history(limit.unwrap_or(200).clamp(1, 5000), query.as_deref().unwrap_or("")).map_err(err)
}

#[tauri::command]
pub fn delete_history(state: State<AppState>, id: String) -> CmdResult<()> {
    state.db.delete_history(&id).map(|_| ()).map_err(err)
}

#[tauri::command]
pub fn clear_history(state: State<AppState>) -> CmdResult<()> {
    state.db.clear_history().map(|_| ()).map_err(err)
}

#[tauri::command]
pub fn get_stats(state: State<AppState>) -> CmdResult<Stats> {
    state.db.stats(now_ms()).map_err(err)
}

#[tauri::command]
pub fn get_recent(state: State<AppState>, limit: Option<i64>) -> CmdResult<Vec<RecentFile>> {
    let mut v = state.db.recent(limit.unwrap_or(12)).map_err(err)?;
    // hide files that were moved or deleted since
    v.retain(|f| std::path::Path::new(&f.path).exists());
    Ok(v)
}

#[tauri::command]
pub fn clear_recent(state: State<AppState>) -> CmdResult<()> {
    state.db.clear_recent().map(|_| ()).map_err(err)
}

#[tauri::command]
pub fn get_disks() -> Vec<DiskInfo> {
    system::disks()
}

#[tauri::command]
pub fn get_resources(state: State<AppState>) -> Resources {
    let mut r = state.monitor.lock().sample();
    r.app_cpu = r.app_cpu.max(0.0);
    r
}

#[tauri::command]
pub async fn check_engines(state: State<'_, AppState>) -> CmdResult<Vec<EngineStatus>> {
    let db = state.db.clone();
    let root = state.engines_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let lookup = |id: &str| {
            let v = db.get_setting(&engine_setting(id));
            if id == "ffprobe" {
                // ffmpeg_path may point at ffmpeg.exe; ffprobe lives next to it
                return v.map(|p| {
                    let pb = PathBuf::from(&p);
                    if pb.is_file() { pb.parent().map(|d| d.display().to_string()).unwrap_or(p) } else { p }
                });
            }
            v
        };
        deps::locate_all(&lookup, &root)
    })
    .await
    .map_err(err)
}

/// Opens Explorer with the file selected.
#[tauri::command]
pub fn reveal_path(path: String) -> CmdResult<()> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("file_gone".into());
    }
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("explorer.exe");
        // Explorer wants quotes around the path only: with the whole argument quoted, a path
        // that has a space in it opens the Documents folder instead.
        use std::os::windows::process::CommandExt;
        c.raw_arg(format!("/select,\"{}\"", p.display()));
        c.spawn().map_err(err)?;
    }
    #[cfg(not(windows))]
    {
        let dir = if p.is_dir() { p.clone() } else { p.parent().map(|d| d.to_path_buf()).unwrap_or(p.clone()) };
        std::process::Command::new("xdg-open").arg(dir).spawn().map_err(err)?;
    }
    Ok(())
}

/// Called by the job manager when a job ends: stores it in history.
pub fn record_history(db: &Db, j: &JobInfo) {
    let row = HistoryRow {
        id: j.id.clone(),
        tool: j.tool.clone(),
        title: j.title.clone(),
        input: j.input.clone(),
        output: j.output.clone(),
        status: j.status.as_str().into(),
        error: j.error.clone(),
        bytes_in: j.bytes_in as i64,
        bytes_out: j.bytes_out as i64,
        started: if j.started > 0 { j.started } else { j.created },
        finished: j.finished,
    };
    if let Err(e) = db.add_history(&row) {
        eprintln!("history write failed: {e}");
    }
}

// ------------------------------------------------------------------ documents

use crate::converters::{archive, media, office, pdf, textdoc};

fn out_dir(state: &AppState) -> String {
    setting(state, "output_dir")
}

/// Pages, split, compress, OCR … one job per PDF; merge / images→PDF one job for all.
#[tauri::command]
pub fn convert_pdf(state: State<AppState>, paths: Vec<String>, options: pdf::PdfOptions) -> Vec<Queued> {
    let mut o = options;
    o.tesseract = engine_path(&state, "tesseract");
    let dd = out_dir(&state);
    if o.op == "merge" || o.op == "images_to_pdf" {
        let limit = max_bytes(&state);
        let mut ok = Vec::new();
        let mut out = Vec::new();
        let mut total = 0u64;
        for (p, r) in expand_inputs(&paths, limit) {
            match r {
                Ok(s) => {
                    total += s;
                    ok.push(p)
                }
                Err(e) => out.push(Queued { path: p.display().to_string(), job_id: None, error: Some(e) }),
            }
        }
        if ok.is_empty() {
            return out;
        }
        let title = format!("{} × {}", if o.op == "merge" { "PDF" } else { "IMG→PDF" }, ok.len());
        let first = ok[0].display().to_string();
        let id = state.jobs.submit("pdf", &title, &first, total, pdf::multi_task(ok, o, dd));
        out.push(Queued { path: first, job_id: Some(id), error: None });
        return out;
    }
    queue_each(&state, "pdf", &paths, |p| pdf::task(p, o.clone(), dd.clone()))
}

#[derive(Serialize)]
pub struct PdfInfo {
    pub pages: i32,
    pub encrypted: bool,
}

#[tauri::command]
pub async fn pdf_info(path: String, password: Option<String>) -> CmdResult<PdfInfo> {
    tauri::async_runtime::spawn_blocking(move || match pdf::page_count(std::path::Path::new(&path), password.as_deref().unwrap_or("")) {
        Ok(n) => Ok(PdfInfo { pages: n, encrypted: false }),
        Err(e) if e == "pdf_password" => Ok(PdfInfo { pages: 0, encrypted: true }),
        Err(e) => Err(e),
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn convert_office(state: State<AppState>, paths: Vec<String>, to: String, output_dir: Option<String>) -> Vec<Queued> {
    let o = office::OfficeOptions { to, output_dir: output_dir.unwrap_or_default(), suffix: String::new(), soffice: engine_path(&state, "libreoffice") };
    let dd = out_dir(&state);
    queue_each(&state, "office", &paths, |p| office::task(p, o.clone(), dd.clone()))
}

#[tauri::command]
pub fn convert_text(state: State<AppState>, paths: Vec<String>, to: String, output_dir: Option<String>) -> Vec<Queued> {
    let dd = out_dir(&state);
    let od = output_dir.unwrap_or_default();
    queue_each(&state, "text", &paths, |p| textdoc::task(p, to.clone(), od.clone(), dd.clone()))
}

#[derive(Serialize)]
pub struct Targets {
    pub kind: String,
    pub office: Vec<String>,
    pub text: Vec<String>,
}

/// What a document can become, and which engine does it.
#[tauri::command]
pub fn document_targets(path: String) -> Targets {
    let p = std::path::Path::new(&path);
    let ext = security::detect(p).map(|d| d.real_ext).unwrap_or_else(|_| p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default());
    Targets {
        kind: ext.clone(),
        office: office::targets_for(&ext).iter().map(|s| s.to_string()).collect(),
        text: textdoc::targets_for(&ext).iter().map(|s| s.to_string()).collect(),
    }
}

// ------------------------------------------------------------------ audio / video

fn media_opts(state: &AppState, mut o: media::MediaOptions) -> media::MediaOptions {
    o.ffmpeg = engine_path(state, "ffmpeg");
    o.ffprobe = engine_path(state, "ffprobe");
    if o.hw.is_empty() {
        o.hw = setting(state, "hw_accel");
    }
    o
}

#[tauri::command]
pub fn convert_media(state: State<AppState>, paths: Vec<String>, options: media::MediaOptions) -> Vec<Queued> {
    let o = media_opts(&state, options);
    let dd = out_dir(&state);
    let tool = if media::AUDIO_OUT.contains(&o.format.as_str()) || o.op == "extract_audio" { "audio" } else { "video" };
    queue_each(&state, tool, &paths, |p| media::task(p, o.clone(), dd.clone()))
}

#[tauri::command]
pub fn merge_media(state: State<AppState>, paths: Vec<String>, options: media::MediaOptions) -> CmdResult<Queued> {
    let o = media_opts(&state, options);
    let limit = max_bytes(&state);
    let mut ok = Vec::new();
    let mut total = 0;
    for (p, r) in expand_inputs(&paths, limit) {
        total += r.map_err(|e| format!("{}: {e}", p.display()))?;
        ok.push(p);
    }
    if ok.len() < 2 {
        return Err("need_two_files".into());
    }
    let first = ok[0].display().to_string();
    let title = format!("merge × {}", ok.len());
    let tool = if media::AUDIO_OUT.contains(&o.format.as_str()) { "audio" } else { "video" };
    let id = state.jobs.submit(tool, &title, &first, total, media::merge_task(ok, o, out_dir(&state)));
    Ok(Queued { path: first, job_id: Some(id), error: None })
}

#[tauri::command]
pub async fn probe_media(state: State<'_, AppState>, path: String) -> CmdResult<media::MediaInfo> {
    let probe = engine_path(&state, "ffprobe").ok_or("need_engine:ffmpeg:FFmpeg")?;
    tauri::async_runtime::spawn_blocking(move || media::probe(&probe, std::path::Path::new(&path))).await.map_err(err)?
}

#[tauri::command]
pub async fn media_frame(state: State<'_, AppState>, path: String, at: f64, size: Option<u32>) -> CmdResult<String> {
    let ff = engine_path(&state, "ffmpeg").ok_or("need_engine:ffmpeg:FFmpeg")?;
    tauri::async_runtime::spawn_blocking(move || media::frame_at(std::path::Path::new(&path), at, size.unwrap_or(480), &ff)).await.map_err(err)?
}

// ------------------------------------------------------------------ archives

#[tauri::command]
pub fn create_archive(state: State<AppState>, paths: Vec<String>, options: archive::ArchiveOptions) -> CmdResult<Queued> {
    let inputs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    for p in &inputs {
        if !p.exists() {
            return Err(format!("{}: not found", p.display()));
        }
    }
    if inputs.is_empty() {
        return Err("no files".into());
    }
    let first = inputs[0].display().to_string();
    let title = if inputs.len() == 1 { inputs[0].file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { format!("{} × {}", options.format, inputs.len()) };
    let id = state.jobs.submit("archive", &title, &first, 0, archive::create_task(inputs, options, out_dir(&state)));
    Ok(Queued { path: first, job_id: Some(id), error: None })
}

#[tauri::command]
pub fn extract_archives(state: State<AppState>, paths: Vec<String>, options: archive::ArchiveOptions) -> Vec<Queued> {
    let dd = out_dir(&state);
    queue_each(&state, "extract", &paths, |p| archive::extract_task(p, options.clone(), dd.clone()))
}

#[tauri::command]
pub async fn list_archive(path: String, password: Option<String>) -> CmdResult<Vec<archive::Entry>> {
    tauri::async_runtime::spawn_blocking(move || archive::list(std::path::Path::new(&path), password.as_deref().unwrap_or(""))).await.map_err(err)?
}

#[derive(Serialize)]
pub struct Formats {
    pub image_write: Vec<&'static str>,
    pub video_out: Vec<&'static str>,
    pub audio_out: Vec<&'static str>,
    pub archive_create: Vec<&'static str>,
    pub archive_extract: Vec<&'static str>,
}

#[tauri::command]
pub fn formats() -> Formats {
    Formats {
        image_write: img::WRITE_FORMATS.to_vec(),
        video_out: media::VIDEO_OUT.to_vec(),
        audio_out: media::AUDIO_OUT.to_vec(),
        archive_create: archive::CREATE.to_vec(),
        archive_extract: archive::EXTRACT.to_vec(),
    }
}

// ------------------------------------------------------------------ 3D models

use crate::converters::{filetools as ft, model3d};

#[tauri::command]
pub fn convert_models(state: State<AppState>, paths: Vec<String>, options: model3d::ModelOptions) -> Vec<Queued> {
    let mut o = options;
    o.blender = engine_path(&state, "blender");
    let dd = out_dir(&state);
    queue_each(&state, "model3d", &paths, |p| model3d::task(p, o.clone(), dd.clone()))
}

/// Model statistics + a GLB (base64) for the 3D viewer.
#[tauri::command]
pub async fn preview_model(state: State<'_, AppState>, path: String) -> CmdResult<model3d::Preview> {
    let blender = engine_path(&state, "blender");
    let scratch = state.jobs.temp_root().join(format!("preview-{}", uuid::Uuid::new_v4()));
    let p = PathBuf::from(&path);
    security::validate_input(&p, max_bytes(&state)).map_err(err)?;
    let r = tauri::async_runtime::spawn_blocking(move || {
        let r = model3d::preview(&p, blender.as_deref(), &scratch);
        let _ = std::fs::remove_dir_all(&scratch);
        r
    })
    .await
    .map_err(err)?;
    r
}

// ------------------------------------------------------------------ file management

fn single_path(state: &AppState, tool: &str, path: &str, task: impl crate::engine::jobs::Task) -> Queued {
    let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
    let id = state.jobs.submit(tool, &name, path, 0, task);
    Queued { path: path.to_string(), job_id: Some(id), error: None }
}

#[tauri::command]
pub fn scan_folder(state: State<AppState>, path: String) -> Queued {
    single_path(&state, "folder", &path.clone(), ft::folder_task(PathBuf::from(path)))
}

#[tauri::command]
pub fn find_duplicates(state: State<AppState>, paths: Vec<String>, min_size: Option<u64>) -> CmdResult<Queued> {
    let first = paths.first().cloned().ok_or("no folder")?;
    let roots: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    Ok(single_path(&state, "duplicates", &first, ft::dup_task(roots, min_size.unwrap_or(1))))
}

#[tauri::command]
pub fn compare_files(state: State<AppState>, a: String, b: String) -> Queued {
    let title = a.clone();
    single_path(&state, "compare", &title, ft::compare_task(PathBuf::from(a), PathBuf::from(b)))
}

#[tauri::command]
pub fn rename_preview(paths: Vec<String>, rule: ft::RenameRule) -> Vec<ft::RenamePlan> {
    let mut v: Vec<PathBuf> = paths.iter().map(PathBuf::from).filter(|p| p.exists()).collect();
    v.dedup();
    ft::rename_preview(&v, &rule)
}

#[tauri::command]
pub fn rename_apply(plans: Vec<ft::RenamePlan>) -> ft::RenameDone {
    ft::rename_apply(&plans)
}

#[tauri::command]
pub async fn read_metadata(state: State<'_, AppState>, path: String) -> CmdResult<Vec<ft::MetaItem>> {
    let probe = engine_path(&state, "ffprobe");
    tauri::async_runtime::spawn_blocking(move || ft::read_metadata(std::path::Path::new(&path), probe.as_deref())).await.map_err(err)?
}

/// Metadata cleaner for PDF and Office files (images and media use their own tools).
#[tauri::command]
pub fn strip_metadata(state: State<AppState>, paths: Vec<String>, output_dir: Option<String>) -> Vec<Queued> {
    let dd = out_dir(&state);
    let od = output_dir.unwrap_or_default();
    queue_each(&state, "metadata", &paths, |p| ft::strip_task(p, od.clone(), dd.clone()))
}

#[tauri::command]
pub fn split_file(state: State<AppState>, path: String, size_mb: f64) -> CmdResult<Queued> {
    if !(size_mb > 0.0) {
        return Err("size must be > 0".into());
    }
    let p = PathBuf::from(&path);
    security::validate_input(&p, 0).map_err(err)?;
    let bytes = (size_mb * 1024.0 * 1024.0) as u64;
    let t = move |ctx: &crate::engine::jobs::JobCtx| {
        let parts = ft::split_keep(&p, bytes, Some(ctx))?;
        let files: Vec<String> = parts.iter().map(|p| p.display().to_string()).collect();
        Ok(crate::engine::jobs::TaskOutput { output: files.first().cloned().unwrap_or_default(), bytes_out: 0, result: serde_json::json!({ "files": files }) })
    };
    Ok(single_path(&state, "split", &path, t))
}

#[tauri::command]
pub fn join_files(state: State<AppState>, path: String) -> CmdResult<Queued> {
    let vols = archive::volumes(std::path::Path::new(&path)).ok_or("not_a_volume")?;
    let t = move |ctx: &crate::engine::jobs::JobCtx| {
        let dest = ft::join_parts(&vols, Some(ctx))?;
        let n = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        Ok(crate::engine::jobs::TaskOutput { output: dest.display().to_string(), bytes_out: n, result: serde_json::json!({ "files": [dest.display().to_string()] }) })
    };
    Ok(single_path(&state, "join", &path, t))
}

#[tauri::command]
pub async fn scan_temp(state: State<'_, AppState>, min_age_days: Option<u64>) -> CmdResult<Vec<ft::CleanItem>> {
    let mut roots = vec![std::env::temp_dir()];
    let ours = state.jobs.temp_root();
    if !roots.contains(&ours) {
        roots.push(ours);
    }
    let age = min_age_days.unwrap_or(1);
    tauri::async_runtime::spawn_blocking(move || ft::scan_temp(&roots, age, None)).await.map_err(err)?
}

#[tauri::command]
pub async fn scan_empty_folders(path: String) -> CmdResult<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || ft::scan_empty(std::path::Path::new(&path), None)).await.map_err(err)?
}

#[derive(Serialize)]
pub struct DeleteResult {
    pub done: usize,
    pub failed: Vec<(String, String)>,
}

#[tauri::command]
pub fn remove_empty_folders(dirs: Vec<String>) -> DeleteResult {
    let (done, failed) = ft::remove_empty(&dirs);
    DeleteResult { done, failed }
}

/// Moves the given files to the Recycle Bin (the UI always asks first).
#[tauri::command]
pub async fn recycle_paths(paths: Vec<String>) -> CmdResult<DeleteResult> {
    tauri::async_runtime::spawn_blocking(move || {
        let (done, failed) = ft::recycle(&paths);
        DeleteResult { done, failed }
    })
    .await
    .map_err(err)
}

/// Reads a small file for the developer tools (base64 / hash of a file).
#[tauri::command]
pub async fn read_file_base64(path: String) -> CmdResult<String> {
    use base64::Engine as _;
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&path);
        let size = security::validate_input(&p, 0).map_err(err)?;
        if size > 25 * 1024 * 1024 {
            return Err("file_too_big_25mb".to_string());
        }
        let data = std::fs::read(&p).map_err(err)?;
        Ok(base64::engine::general_purpose::STANDARD.encode(data))
    })
    .await
    .map_err(err)?
}

/// Saves text (or base64 when `base64` is true) chosen by the user in a save dialog.
#[tauri::command]
pub fn write_output_file(path: String, content: String, base64: Option<bool>) -> CmdResult<()> {
    use base64::Engine as _;
    let data = if base64.unwrap_or(false) { base64::engine::general_purpose::STANDARD.decode(content.trim()).map_err(|_| "invalid base64".to_string())? } else { content.into_bytes() };
    img::write_atomic(std::path::Path::new(&path), &data)
}
