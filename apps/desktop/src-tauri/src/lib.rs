//! Tauri backend: exposes `auto-post-core` to the desktop UI.

mod catalog;
mod request;
mod service;
mod workflow;
mod workspace;

use std::fs;
use std::path::PathBuf;

use catalog::ServiceSummary;
use request::{RequestDocument, RequestResponse};
use serde_json::{Map, Value};
use workflow::{WorkflowDocument, WorkflowProblem};
use workspace::WorkspaceSummary;

fn resolve_existing(path: &str) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(|err| format!("cannot resolve `{path}`: {err}"))
}

/// Opens the auto-post project at `path` as a workspace service.
#[tauri::command]
fn open_service(path: String) -> Result<ServiceSummary, String> {
    let canonical = resolve_existing(&path)?;
    if !canonical.is_dir() {
        return Err(format!("`{path}` is not a directory"));
    }
    catalog::read_service(&canonical).map_err(|err| err.to_string())
}

/// Opens the multi-service workspace file at `path`.
#[tauri::command]
fn open_workspace(path: String) -> Result<WorkspaceSummary, String> {
    let canonical = resolve_existing(&path)?;
    if !canonical.is_file() {
        return Err(format!("`{path}` is not a file"));
    }
    workspace::read_workspace(&canonical)
}

/// Loads one request file for the editor.
#[tauri::command]
fn read_request(
    service_dir: String,
    file: String,
    workspace: Option<String>,
) -> Result<RequestDocument, String> {
    request::read_request(&service_dir, &file, workspace.as_deref())
}

/// Validates and saves one request file, keeping the manifest valid.
#[tauri::command]
fn save_request(
    service_dir: String,
    file: String,
    workspace: Option<String>,
    request: Value,
) -> Result<RequestDocument, String> {
    request::save_request(&service_dir, &file, workspace.as_deref(), &request)
}

/// Sends one request through the engine with the service/workspace globals and
/// the current input values.
#[tauri::command]
async fn send_request(
    service_dir: String,
    file: String,
    workspace: Option<String>,
    request: Value,
    inputs: Map<String, Value>,
) -> Result<RequestResponse, String> {
    request::send_request(&service_dir, &file, workspace.as_deref(), &request, inputs).await
}

/// Loads one workflow file for the builder.
#[tauri::command]
fn read_workflow(
    service_dir: String,
    file: String,
    workspace: Option<String>,
) -> Result<WorkflowDocument, String> {
    workflow::read_workflow(&service_dir, &file, workspace.as_deref())
}

/// Validates and saves one workflow file, keeping the manifest valid.
#[tauri::command]
fn save_workflow(
    service_dir: String,
    file: String,
    workspace: Option<String>,
    workflow: Value,
) -> Result<WorkflowDocument, String> {
    workflow::save_workflow(&service_dir, &file, workspace.as_deref(), &workflow)
}

/// Validates a candidate workflow through the real engine, reporting every
/// workspace or standalone manifest problem.
#[tauri::command]
fn validate_workflow(
    service_dir: String,
    file: String,
    workspace: Option<String>,
    workflow: Value,
) -> Result<Vec<WorkflowProblem>, String> {
    workflow::validate_workflow(&service_dir, &file, workspace.as_deref(), &workflow)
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
        .invoke_handler(tauri::generate_handler![
            open_service,
            open_workspace,
            read_request,
            save_request,
            send_request,
            read_workflow,
            save_workflow,
            validate_workflow
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
