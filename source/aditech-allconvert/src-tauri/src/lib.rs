pub mod commands;
pub mod converters;
pub mod database;
pub mod engine;
pub mod security;

use commands::AppState;
use engine::jobs::JobManager;
use parking_lot::Mutex;
use std::sync::Arc;
use tauri::{Emitter, Manager};

/// Where the app keeps its database and downloaded engines:
/// `%APPDATA%\Aditech\AllConvert` on Windows (shared Aditech folder, like the other apps).
pub fn data_dir() -> std::path::PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("Aditech").join("AllConvert")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    aditech_update::start("allconvert", "Aditech AllConvert", env!("ADITECH_VERSION"));
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data = data_dir();
            std::fs::create_dir_all(&data)?;
            let db = Arc::new(database::Db::open(&data.join("allconvert.db"))?);
            let default_temp = std::env::temp_dir().join("Aditech-AllConvert");
            let _ = std::fs::create_dir_all(&default_temp);
            engine::jobs::sweep_temp(&default_temp);
            let jobs = JobManager::new(2, default_temp.clone());
            let handle = app.handle().clone();
            jobs.on_update(move |j| {
                let _ = handle.emit("job-update", j);
            });
            let db2 = db.clone();
            jobs.on_finish(move |j| commands::record_history(&db2, j));
            let state = AppState {
                db,
                jobs,
                engines_dir: data.join("engines"),
                data_dir: data,
                default_temp,
                monitor: Mutex::new(engine::system::Monitor::new()),
            };
            commands::apply_engine_settings(&state);
            // debug builds only: queue files from ALLCONVERT_ANALYZE (UI tests without a file dialog)
            #[cfg(debug_assertions)]
            if let Ok(list) = std::env::var("ALLCONVERT_ANALYZE") {
                let jobs = state.jobs.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    for p in list.split(';').filter(|p| !p.is_empty()) {
                        let pb = std::path::PathBuf::from(p);
                        let size = std::fs::metadata(&pb).map(|m| m.len()).unwrap_or(0);
                        let name = pb.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        jobs.submit("analyze", &name, p, size, converters::analyzer::task(pb, 0));
                    }
                });
            }
            // debug builds only: pretend files were dropped on a page (ALLCONVERT_DROP="page|a;b")
            #[cfg(debug_assertions)]
            if let Ok(spec) = std::env::var("ALLCONVERT_DROP") {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(4));
                    let _ = h.emit("debug-drop", spec);
                });
            }
            app.manage(state);
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::Destroyed = e {
                // stop helper processes and work when the window closes
                if let Some(s) = w.try_state::<AppState>() {
                    s.jobs.cancel_all();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::open_update,
            commands::get_settings,
            commands::set_setting,
            commands::analyze_files,
            commands::list_jobs,
            commands::cancel_job,
            commands::cancel_all_jobs,
            commands::clear_finished_jobs,
            commands::get_history,
            commands::delete_history,
            commands::clear_history,
            commands::get_stats,
            commands::get_recent,
            commands::clear_recent,
            commands::get_disks,
            commands::get_resources,
            commands::check_engines,
            commands::reveal_path,
            commands::convert_images,
            commands::compare_images,
            commands::thumbnail,
            commands::install_engine,
            commands::convert_pdf,
            commands::pdf_info,
            commands::convert_office,
            commands::convert_text,
            commands::document_targets,
            commands::convert_media,
            commands::merge_media,
            commands::probe_media,
            commands::media_frame,
            commands::create_archive,
            commands::extract_archives,
            commands::list_archive,
            commands::formats,
            commands::convert_models,
            commands::preview_model,
            commands::scan_folder,
            commands::find_duplicates,
            commands::compare_files,
            commands::rename_preview,
            commands::rename_apply,
            commands::read_metadata,
            commands::strip_metadata,
            commands::split_file,
            commands::join_files,
            commands::scan_temp,
            commands::scan_empty_folders,
            commands::remove_empty_folders,
            commands::recycle_paths,
            commands::read_file_base64,
            commands::write_output_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aditech AllConvert");
}
