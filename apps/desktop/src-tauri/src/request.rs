//! Request editor backend: reads and saves one request file and sends it
//! through the real engine against the service/workspace globals.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use auto_post_core::http::{ReqwestClient, mask_header_value};
use auto_post_core::manifest::{Project, RequestDef, Workflow};
use auto_post_core::runner::send_request as send_core_request;
use auto_post_core::workspace::{GlobalSource, ResolvedGlobal, load_workspace};
use serde::Serialize;
use serde_json::{Map, Value};

/// A request file as the editor loads it, plus the resolved `base_url` the
/// prototype shows next to the inputs.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestDocument {
    pub name: String,
    pub file: String,
    pub service_dir: String,
    pub request: RequestDef,
    pub base_url: BaseUrlInfo,
    /// Declared inputs the backend will fill from globals when absent.
    pub injected_inputs: Vec<String>,
}

/// Resolved `base_url` value and where it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BaseUrlInfo {
    pub value: Option<String>,
    pub source: Option<BaseUrlSource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BaseUrlSource {
    Workspace,
    Service,
}

/// Result of sending a single request through the engine.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestResponse {
    pub status: u16,
    pub duration_ms: u64,
    pub size_bytes: usize,
    pub headers: BTreeMap<String, String>,
    pub body: String,
    /// Present when the response body is valid JSON (including JSON `null`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json: Option<Value>,
}

pub fn read_request(
    service_dir: &str,
    file: &str,
    workspace: Option<&str>,
) -> Result<RequestDocument, String> {
    let (dir, path) = resolve_request_path(service_dir, file)?;
    let text = fs::read_to_string(&path)
        .map_err(|err| format!("cannot read `{}`: {err}", relative(&dir, &path)))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|err| format!("invalid request `{file}`: {err}"))?;
    let def = parse_request_def(file, &value)?;
    let (globals, base_url) = resolve_globals(&dir, workspace)?;
    let injected_inputs = injected_input_names(&def, &globals);
    Ok(document(&dir, &path, def, base_url, injected_inputs))
}

pub fn save_request(
    service_dir: &str,
    file: &str,
    workspace: Option<&str>,
    request: &Value,
) -> Result<RequestDocument, String> {
    let (dir, path, name, def) = resolve_request_target(service_dir, file, request)?;
    let mode = if workspace.is_some() {
        ValidationMode::Workspace
    } else {
        ValidationMode::Local
    };
    validate_in_project(&dir, &name, &def, mode)?;
    // Resolve globals (and thus workspace validity) before mutating the file.
    let (globals, base_url) = resolve_globals(&dir, workspace)?;
    let injected_inputs = injected_input_names(&def, &globals);
    let text = serde_json::to_string_pretty(&def)
        .map_err(|err| format!("cannot serialize request `{name}`: {err}"))?
        + "\n";
    fs::write(&path, text)
        .map_err(|err| format!("cannot write `{}`: {err}", relative(&dir, &path)))?;
    Ok(document(&dir, &path, def, base_url, injected_inputs))
}

pub async fn send_request(
    service_dir: &str,
    file: &str,
    workspace: Option<&str>,
    request: &Value,
    inputs: Map<String, Value>,
) -> Result<RequestResponse, String> {
    let (dir, _path, name, def) = resolve_request_target(service_dir, file, request)?;
    let (globals, _) = resolve_globals(&dir, workspace)?;
    let mut inputs = inputs;
    // Request definitions never see globals; the editor's declared inputs are
    // injected from globals when the UI did not supply a value.
    for input in injected_input_names(&def, &globals) {
        if !inputs.contains_key(&input)
            && let Some(value) = globals.get(&input)
        {
            inputs.insert(input, value.clone());
        }
    }
    let http = ReqwestClient::default();
    let started = Instant::now();
    let response = send_core_request(&name, &def, inputs, &http)
        .await
        .map_err(|err| err.to_string())?;
    let duration_ms = started.elapsed().as_millis() as u64;
    let body = response.body_text().to_owned();
    let size_bytes = body.len();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| (name.clone(), mask_header_value(name, value).to_owned()))
        .collect();
    let json = serde_json::from_str::<Value>(&body).ok();
    Ok(RequestResponse {
        status: response.status(),
        duration_ms,
        size_bytes,
        headers,
        body,
        json,
    })
}

fn document(
    dir: &Path,
    path: &Path,
    request: RequestDef,
    base_url: BaseUrlInfo,
    injected_inputs: Vec<String>,
) -> RequestDocument {
    RequestDocument {
        name: stem(path),
        file: relative(dir, path),
        service_dir: dir.display().to_string(),
        request,
        base_url,
        injected_inputs,
    }
}

fn resolve_service_dir(dir: &str) -> Result<PathBuf, String> {
    let path = fs::canonicalize(dir).map_err(|err| format!("cannot resolve `{dir}`: {err}"))?;
    if !path.is_dir() {
        return Err(format!("`{dir}` is not a directory"));
    }
    Ok(path)
}

fn resolve_request_path(service_dir: &str, file: &str) -> Result<(PathBuf, PathBuf), String> {
    let dir = resolve_service_dir(service_dir)?;
    let path = resolve_request_file(&dir, file)?;
    Ok((dir, path))
}

fn resolve_request_target(
    service_dir: &str,
    file: &str,
    request: &Value,
) -> Result<(PathBuf, PathBuf, String, RequestDef), String> {
    let (dir, path) = resolve_request_path(service_dir, file)?;
    let name = stem(&path);
    let def = parse_request_def(file, request)?;
    Ok((dir, path, name, def))
}

fn parse_request_def(file: &str, request: &Value) -> Result<RequestDef, String> {
    serde_json::from_value(request.clone())
        .map_err(|err| format!("invalid request `{file}`: {err}"))
}

/// Resolves `requests/<name>.json` inside the service directory, rejecting
/// absolute paths, `..` and symlinks anywhere on the path.
fn resolve_request_file(service_dir: &Path, file: &str) -> Result<PathBuf, String> {
    let rel = Path::new(file);
    let components: Vec<_> = rel.components().collect();
    let safe = !rel.is_absolute()
        && components.len() == 2
        && components
            .iter()
            .all(|component| matches!(component, Component::Normal(_)));
    if !safe || rel.parent() != Some(Path::new("requests")) {
        return Err(format!("invalid request file `{file}`"));
    }
    if rel.extension().and_then(|ext| ext.to_str()) != Some("json") {
        return Err(format!("invalid request file `{file}`"));
    }
    let Some(file_name) = rel.file_name() else {
        return Err(format!("invalid request file `{file}`"));
    };
    let requests_dir = service_dir.join("requests");
    let requests_meta = fs::symlink_metadata(&requests_dir)
        .map_err(|err| format!("cannot resolve request `{file}`: {err}"))?;
    if requests_meta.file_type().is_symlink() || !requests_meta.is_dir() {
        return Err(format!("invalid request file `{file}`"));
    }
    let path = requests_dir.join(file_name);
    let meta = fs::symlink_metadata(&path)
        .map_err(|err| format!("cannot resolve request `{file}`: {err}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("invalid request file `{file}`"));
    }
    let canonical_requests = fs::canonicalize(&requests_dir)
        .map_err(|err| format!("cannot resolve request `{file}`: {err}"))?;
    if canonical_requests != requests_dir {
        return Err(format!("invalid request file `{file}`"));
    }
    let canonical =
        fs::canonicalize(&path).map_err(|err| format!("cannot resolve request `{file}`: {err}"))?;
    if canonical.parent() != Some(canonical_requests.as_path())
        || canonical.file_name() != Some(file_name)
    {
        return Err(format!("invalid request file `{file}`"));
    }
    Ok(canonical)
}
