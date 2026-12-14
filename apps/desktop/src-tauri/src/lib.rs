//! Tauri backend: exposes `auto-post-core` to the desktop UI.

mod catalog;

use std::fs;

use catalog::ServiceSummary;

/// Opens the auto-post project at `path` as a workspace service.
#[tauri::command]
fn open_service(path: String) -> Result<ServiceSummary, String> {
    let canonical =
        fs::canonicalize(&path).map_err(|err| format!("cannot resolve `{path}`: {err}"))?;
    if !canonical.is_dir() {
        return Err(format!("`{path}` is not a directory"));
    }
    catalog::read_service(&canonical).map_err(|err| err.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![open_service])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
