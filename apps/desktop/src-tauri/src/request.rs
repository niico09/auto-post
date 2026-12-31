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

/// Declared inputs the standalone send fills from globals when the caller did
/// not provide a value (currently only `base_url`).
fn injected_input_names(def: &RequestDef, globals: &Map<String, Value>) -> Vec<String> {
    let mut names = Vec::new();
    if def
        .inputs
        .get("base_url")
        .is_some_and(|input| input.default.is_none())
        && globals
            .get("base_url")
            .is_some_and(|value| !value.is_null())
    {
        names.push("base_url".to_owned());
    }
    names
}

fn resolve_globals(
    service_dir: &Path,
    workspace: Option<&str>,
) -> Result<(Map<String, Value>, BaseUrlInfo), String> {
    if let Some(workspace_file) = workspace {
        let path = fs::canonicalize(workspace_file)
            .map_err(|err| format!("cannot resolve `{workspace_file}`: {err}"))?;
        if !path.is_file() {
            return Err(format!("`{workspace_file}` is not a file"));
        }
        let workspace = load_workspace(&path).map_err(|err| err.to_string())?;
        let service = workspace
            .services()
            .find(|service| {
                fs::canonicalize(service.dir())
                    .map(|dir| dir == service_dir)
                    .unwrap_or(false)
            })
            .ok_or_else(|| {
                format!(
                    "service `{}` is not part of workspace `{}`",
                    service_dir.display(),
                    path.display()
                )
            })?;
        let globals = workspace
            .initial_globals(service.name(), None)
            .map_err(|err| err.to_string())?;
        let resolved = workspace
            .resolve_global(service.name(), None, "base_url")
            .map_err(|err| err.to_string())?;
        return Ok((globals, base_url_info(resolved)));
    }
    let globals = read_globals_file(&service_dir.join("globals.json"))?;
    let value = globals.get("base_url").filter(|value| !value.is_null());
    let base_url = match value {
        Some(value) => BaseUrlInfo {
            value: Some(stringify(value)),
            source: Some(BaseUrlSource::Service),
        },
        None => BaseUrlInfo {
            value: None,
            source: None,
        },
    };
    Ok((globals, base_url))
}

fn base_url_info(resolved: Option<ResolvedGlobal>) -> BaseUrlInfo {
    match resolved {
        Some(ResolvedGlobal { value, source }) if !value.is_null() => BaseUrlInfo {
            value: Some(stringify(&value)),
            source: Some(match source {
                GlobalSource::Workspace => BaseUrlSource::Workspace,
                GlobalSource::Service => BaseUrlSource::Service,
            }),
        },
        _ => BaseUrlInfo {
            value: None,
            source: None,
        },
    }
}

fn read_globals_file(path: &Path) -> Result<Map<String, Value>, String> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let text = fs::read_to_string(path)
        .map_err(|err| format!("cannot read `{}`: {err}", path.display()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|err| format!("invalid JSON in `{}`: {err}", path.display()))?;
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(format!("`{}` must contain a JSON object", path.display())),
    }
}

fn stringify(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Validates the candidate request in the context of its service so a save
/// cannot leave an invalid manifest on disk (unknown fields, broken workflow
/// bindings, malformed sibling files).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValidationMode {
    Local,
    Workspace,
}

fn validate_in_project(
    service_dir: &Path,
    name: &str,
    def: &RequestDef,
    mode: ValidationMode,
) -> Result<(), String> {
    if name.contains(':') {
        return Err("request and workflow names must not contain `:`".to_owned());
    }
    let mut requests = BTreeMap::new();
    let target_file = format!("{name}.json");
    for path in list_json(&service_dir.join("requests"))? {
        let stem = stem(&path);
        let def = if path.file_name().and_then(|f| f.to_str()) == Some(target_file.as_str()) {
            def.clone()
        } else {
            parse_file::<RequestDef>(&path)?
        };
        if stem.contains(':') {
            return Err(format!(
                "`{}`: request and workflow names must not contain `:`",
                path.display()
            ));
        }
        requests.insert(stem, def);
    }
    requests.insert(name.to_owned(), def.clone());
    let mut workflows = BTreeMap::new();
    for path in list_json(&service_dir.join("workflows"))? {
        let stem = stem(&path);
        if stem.contains(':') {
            return Err(format!(
                "`{}`: request and workflow names must not contain `:`",
                path.display()
            ));
        }
        workflows.insert(stem, parse_file::<Workflow>(&path)?);
    }
    let globals = read_globals_file(&service_dir.join("globals.json"))?;
    let result = match mode {
        ValidationMode::Workspace => {
            Project::from_parts_with_external_refs(requests, workflows, globals)
        }
        ValidationMode::Local => Project::from_parts(requests, workflows, globals),
    };
    result.map(|_| ()).map_err(|err| err.to_string())
}

fn parse_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("cannot read `{}`: {err}", path.display()))?;
    serde_json::from_str(&text).map_err(|err| format!("invalid `{}`: {err}", path.display()))
}

fn list_json(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let entries =
        fs::read_dir(folder).map_err(|err| format!("cannot read `{}`: {err}", folder.display()))?;
    for entry in entries {
        let path = entry
            .map_err(|err| format!("cannot read `{}`: {err}", folder.display()))?
            .path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "json") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn write(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn service(root: &Path) -> PathBuf {
        let dir = root.join("orders");
        write(
            &dir,
            "requests/create.json",
            r#"{
              "method": "POST",
              "url": "{{inputs.base_url}}/orders",
              "headers": {"Authorization": "Bearer {{inputs.token}}"},
              "body": {"sku": "{{inputs.sku}}"},
              "inputs": {"base_url": {}, "token": {}, "sku": {"default": "A1"}},
              "outputs": {"id": {"from": "body", "path": "$.id"}}
            }"#,
        );
        write(
            &dir,
            "workflows/main.json",
            r#"{"steps":[{"id":"c","request":"create","with":{"base_url":"x","token":"x"}}]}"#,
        );
        write(&dir, "globals.json", r#"{"base_url":"http://global"}"#);
        fs::canonicalize(&dir).unwrap()
    }

    #[test]
    fn reads_a_request_and_resolves_base_url_from_service_globals() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = service(tmp.path());

        let doc = read_request(&dir.display().to_string(), "requests/create.json", None).unwrap();

        assert_eq!(doc.name, "create");
        assert_eq!(doc.file, "requests/create.json");
        assert_eq!(doc.request.url, "{{inputs.base_url}}/orders");
        assert_eq!(
            doc.request.inputs["sku"].default.as_ref(),
            Some(&Value::from("A1"))
        );
        assert_eq!(
            doc.base_url,
            BaseUrlInfo {
                value: Some("http://global".to_owned()),
                source: Some(BaseUrlSource::Service),
            }
        );
        assert_eq!(doc.injected_inputs, ["base_url"]);
        let json = serde_json::to_value(&doc).unwrap();
        assert_eq!(json["baseUrl"]["source"], "service");
        assert_eq!(json["injectedInputs"][0], "base_url");
        assert_eq!(json["request"]["method"], "POST");
    }

    #[test]
    fn workspace_base_url_prefers_service_override_and_falls_back_to_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let orders = service(root);
        write(
            root,
            "auth/requests/ping.json",
            r#"{"method":"GET","url":"{{inputs.base_url}}/ping"}"#,
        );
        write(root, "auth/workflows/noop.json", r#"{"steps":[]}"#);
        let workspace = root.join("auto-post.workspace.json");
        write(
            root,
            "auto-post.workspace.json",
            r#"{
              "version": 1,
              "services": [
                {"name": "orders", "path": "orders", "hue": 1},
                {"name": "auth", "path": "auth", "hue": 2}
              ],
              "globals": {"base_url": "http://workspace"},
              "overrides": {"orders": {"globals": {"base_url": "http://override"}}}
            }"#,
        );
        let ws = workspace.display().to_string();
        let dir_str = orders.display().to_string();

        let orders_doc = read_request(&dir_str, "requests/create.json", Some(&ws)).unwrap();
        assert_eq!(
            orders_doc.base_url.value.as_deref(),
            Some("http://override")
        );
        assert_eq!(orders_doc.base_url.source, Some(BaseUrlSource::Service));

        let auth_dir = fs::canonicalize(root.join("auth"))
            .unwrap()
            .display()
            .to_string();
        let auth_doc = read_request(&auth_dir, "requests/ping.json", Some(&ws)).unwrap();
        assert_eq!(auth_doc.base_url.value.as_deref(), Some("http://workspace"));
        assert_eq!(auth_doc.base_url.source, Some(BaseUrlSource::Workspace));
    }

    #[test]
    fn save_rejects_unknown_fields_and_invalid_manifest_without_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = service(tmp.path());
        let dir_str = dir.display().to_string();
        let original = fs::read_to_string(dir.join("requests/create.json")).unwrap();

        let mut with_extra = serde_json::to_value(
            read_request(&dir_str, "requests/create.json", None)
                .unwrap()
                .request,
        )
        .unwrap();
        with_extra["surprise"] = Value::from(true);
        let err = save_request(&dir_str, "requests/create.json", None, &with_extra).unwrap_err();
        assert!(err.contains("unknown field"), "{err}");
        assert_eq!(
            fs::read_to_string(dir.join("requests/create.json")).unwrap(),
            original
        );

        let mut missing_input = serde_json::to_value(
            read_request(&dir_str, "requests/create.json", None)
                .unwrap()
                .request,
        )
        .unwrap();
        missing_input["inputs"]
            .as_object_mut()
            .unwrap()
            .remove("token");
        let err = save_request(&dir_str, "requests/create.json", None, &missing_input).unwrap_err();
        assert!(err.contains("declares no input `token`"), "{err}");
        assert_eq!(
            fs::read_to_string(dir.join("requests/create.json")).unwrap(),
            original
        );
    }

    #[test]
    fn save_writes_a_valid_pretty_request_round_trippable_by_the_engine() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = service(tmp.path());
        let dir_str = dir.display().to_string();
        let mut request = serde_json::to_value(
            read_request(&dir_str, "requests/create.json", None)
                .unwrap()
                .request,
        )
        .unwrap();
        request["url"] = Value::from("{{inputs.base_url}}/v2/orders");
        request["outputs"]["status"] = serde_json::json!({"from": "status"});

        let saved = save_request(&dir_str, "requests/create.json", None, &request).unwrap();

        assert_eq!(saved.request.url, "{{inputs.base_url}}/v2/orders");
        let text = fs::read_to_string(dir.join("requests/create.json")).unwrap();
        assert!(text.contains("\"url\": \"{{inputs.base_url}}/v2/orders\""));
        assert!(text.ends_with('\n'));
        assert!(!text.contains("\"headers\": {}"));
        let reloaded = read_request(&dir_str, "requests/create.json", None).unwrap();
        assert_eq!(reloaded.request.url, "{{inputs.base_url}}/v2/orders");
        assert_eq!(
            reloaded.request.outputs["status"].from,
            auto_post_core::manifest::ExtractSource::Status
        );
        assert_eq!(reloaded.request.outputs["status"].path, None);
    }

    #[test]
    fn rejects_request_paths_outside_the_service() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = service(tmp.path());
        let dir_str = dir.display().to_string();

        for bad in [
            "../secret.json",
            "/etc/passwd",
            "workflows/main.json",
            "requests/../x.json",
        ] {
            let err = read_request(&dir_str, bad, None).unwrap_err();
            assert!(err.contains("invalid request file"), "{bad}: {err}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_request_files_and_directories_for_read_and_save() {
        use std::os::unix::fs::symlink;

        let tmp = tempfile::tempdir().unwrap();
        let dir = service(tmp.path());
        let dir_str = dir.display().to_string();
        write(
            &dir,
            "requests/other.json",
            r#"{"method":"GET","url":"http://x/other"}"#,
        );
        let other_path = dir.join("requests/other.json");
        let other_before = fs::read_to_string(&other_path).unwrap();
        let request = serde_json::to_value(
            read_request(&dir_str, "requests/create.json", None)
                .unwrap()
                .request,
        )
        .unwrap();

        symlink("other.json", dir.join("requests/alias.json")).unwrap();
        for command in ["read", "save"] {
            let err = if command == "read" {
                read_request(&dir_str, "requests/alias.json", None).unwrap_err()
            } else {
                save_request(&dir_str, "requests/alias.json", None, &request).unwrap_err()
            };
            assert!(err.contains("invalid request file"), "{command}: {err}");
        }
        assert_eq!(fs::read_to_string(&other_path).unwrap(), other_before);

        let outside = tmp.path().join("outside.json");
        write(
            tmp.path(),
            "outside.json",
            r#"{"method":"GET","url":"http://x/outside"}"#,
        );
        let outside_before = fs::read_to_string(&outside).unwrap();
        symlink(&outside, dir.join("requests/escape.json")).unwrap();
        assert!(
            read_request(&dir_str, "requests/escape.json", None)
                .unwrap_err()
                .contains("invalid request file")
        );
        assert!(
            save_request(&dir_str, "requests/escape.json", None, &request)
                .unwrap_err()
                .contains("invalid request file")
        );
        assert_eq!(fs::read_to_string(&outside).unwrap(), outside_before);

        let alias_service = tmp.path().join("alias-service");
        fs::create_dir_all(&alias_service).unwrap();
        symlink(dir.join("requests"), alias_service.join("requests")).unwrap();
        let err = read_request(
            &alias_service.display().to_string(),
            "requests/create.json",
            None,
        )
        .unwrap_err();
        assert!(err.contains("invalid request file"), "{err}");
    }

    #[test]
    fn failed_workspace_resolution_leaves_the_file_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = service(tmp.path());
        let dir_str = dir.display().to_string();
        let original = fs::read_to_string(dir.join("requests/create.json")).unwrap();
        let mut request = serde_json::to_value(
            read_request(&dir_str, "requests/create.json", None)
                .unwrap()
                .request,
        )
        .unwrap();
        request["url"] = Value::from("http://changed");
        let missing_workspace = tmp.path().join("missing.workspace.json");

        let err = save_request(
            &dir_str,
            "requests/create.json",
            Some(&missing_workspace.display().to_string()),
            &request,
        )
        .unwrap_err();

        assert!(err.contains("cannot resolve"), "{err}");
        assert_eq!(
            fs::read_to_string(dir.join("requests/create.json")).unwrap(),
            original
        );
    }

    fn serve_once(status: u16, body: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(2)))
                .unwrap();
            let raw = read_http(&mut stream);
            let response = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nSet-Cookie: session=secret\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
            raw
        });
        (url, handle)
    }

    fn read_http(stream: &mut TcpStream) -> String {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let n = stream.read(&mut chunk).unwrap();
            if n == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buffer).into_owned();
            if let Some(head_end) = text.find("\r\n\r\n") {
                let length = text[..head_end]
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                if buffer.len() >= head_end + 4 + length {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&buffer).into_owned()
    }

    #[test]
    fn send_executes_with_globals_and_current_inputs_against_a_local_server() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = service(tmp.path());
        let (url, handle) = serve_once(201, r#"{"id":"ord_1","ok":true}"#);
        write(&dir, "globals.json", &format!(r#"{{"base_url":"{url}"}}"#));
        let dir_str = dir.display().to_string();
        let request = serde_json::to_value(
            read_request(&dir_str, "requests/create.json", None)
                .unwrap()
                .request,
        )
        .unwrap();
        let inputs = serde_json::json!({"token": "abc", "sku": "SKU-9"});
        let inputs: Map<String, Value> = inputs.as_object().unwrap().clone();

        let response = tauri::async_runtime::block_on(send_request(
            &dir_str,
            "requests/create.json",
            None,
            &request,
            inputs,
        ))
        .unwrap();

        let raw = handle.join().unwrap();
        assert!(raw.starts_with("POST /orders HTTP/1.1"), "{raw}");
        assert!(
            raw.to_ascii_lowercase()
                .contains("authorization: bearer abc"),
            "{raw}"
        );
        assert!(raw.contains(r#""sku":"SKU-9""#), "{raw}");
        assert_eq!(response.status, 201);
        assert_eq!(
            response.json,
            Some(serde_json::json!({"id":"ord_1","ok":true}))
        );
        assert_eq!(response.body, r#"{"id":"ord_1","ok":true}"#);
        assert_eq!(response.size_bytes, response.body.len());
        assert_eq!(response.headers["set-cookie"], "***");
        assert_eq!(response.headers["content-type"], "application/json");
    }

    #[test]
    fn send_reports_missing_inputs_and_transport_errors_as_messages() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = service(tmp.path());
        write(&dir, "globals.json", r#"{"base_url":"http://127.0.0.1:1"}"#);
        let dir_str = dir.display().to_string();
        let request = serde_json::to_value(
            read_request(&dir_str, "requests/create.json", None)
                .unwrap()
                .request,
        )
        .unwrap();

        let err = tauri::async_runtime::block_on(send_request(
            &dir_str,
            "requests/create.json",
            None,
            &request,
            Map::new(),
        ))
        .unwrap_err();
        assert!(err.contains("missing required input `token`"), "{err}");

        let inputs = serde_json::json!({"token": "abc", "sku": "SKU-9"});
        let inputs: Map<String, Value> = inputs.as_object().unwrap().clone();
        let err = tauri::async_runtime::block_on(send_request(
            &dir_str,
            "requests/create.json",
            None,
            &request,
            inputs,
        ))
        .unwrap_err();
        assert!(err.contains("request to"), "{err}");
        assert!(err.contains("failed"), "{err}");
    }
}
