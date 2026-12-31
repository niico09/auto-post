//! Shared service-directory helpers for the Tauri backend: path confinement,
//! manifest directory loading and globals parsing.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use auto_post_core::manifest::{RequestDef, Workflow};
use auto_post_core::workspace::{Workspace, load_workspace};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

pub fn resolve_service_dir(dir: &str) -> Result<PathBuf, String> {
    let path = fs::canonicalize(dir).map_err(|err| format!("cannot resolve `{dir}`: {err}"))?;
    if !path.is_dir() {
        return Err(format!("`{dir}` is not a directory"));
    }
    Ok(path)
}

/// Resolves `<folder>/<name>.json` inside `service_dir`, rejecting absolute
/// paths, `..`, other folders/extensions and symlinks anywhere on the path.
/// `label` names the kind in error messages (`request`, `workflow`).
pub fn resolve_manifest_file(
    service_dir: &Path,
    folder: &str,
    file: &str,
    label: &str,
) -> Result<PathBuf, String> {
    let rel = Path::new(file);
    let components: Vec<_> = rel.components().collect();
    let safe = !rel.is_absolute()
        && components.len() == 2
        && components
            .iter()
            .all(|component| matches!(component, Component::Normal(_)));
    if !safe || rel.parent() != Some(Path::new(folder)) {
        return Err(format!("invalid {label} file `{file}`"));
    }
    if rel.extension().and_then(|ext| ext.to_str()) != Some("json") {
        return Err(format!("invalid {label} file `{file}`"));
    }
    let Some(file_name) = rel.file_name() else {
        return Err(format!("invalid {label} file `{file}`"));
    };
    let folder_dir = service_dir.join(folder);
    let folder_meta = fs::symlink_metadata(&folder_dir)
        .map_err(|err| format!("cannot resolve {label} `{file}`: {err}"))?;
    if folder_meta.file_type().is_symlink() || !folder_meta.is_dir() {
        return Err(format!("invalid {label} file `{file}`"));
    }
    let path = folder_dir.join(file_name);
    let meta = fs::symlink_metadata(&path)
        .map_err(|err| format!("cannot resolve {label} `{file}`: {err}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("invalid {label} file `{file}`"));
    }
    let canonical_folder = fs::canonicalize(&folder_dir)
        .map_err(|err| format!("cannot resolve {label} `{file}`: {err}"))?;
    if canonical_folder != folder_dir {
        return Err(format!("invalid {label} file `{file}`"));
    }
    let canonical =
        fs::canonicalize(&path).map_err(|err| format!("cannot resolve {label} `{file}`: {err}"))?;
    if canonical.parent() != Some(canonical_folder.as_path())
        || canonical.file_name() != Some(file_name)
    {
        return Err(format!("invalid {label} file `{file}`"));
    }
    Ok(canonical)
}

pub fn read_globals_file(path: &Path) -> Result<Map<String, Value>, String> {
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

pub fn parse_file<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("cannot read `{}`: {err}", path.display()))?;
    serde_json::from_str(&text).map_err(|err| format!("invalid `{}`: {err}", path.display()))
}

pub fn parse_optional<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn list_json(folder: &Path) -> Result<Vec<PathBuf>, String> {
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

pub fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn service_basename(dir: &Path) -> String {
    dir.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.display().to_string())
}

pub fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

fn load_named_dir<T: DeserializeOwned>(
    service_dir: &Path,
    folder: &str,
    skip: Option<&str>,
) -> Result<BTreeMap<String, T>, String> {
    let mut loaded = BTreeMap::new();
    for path in list_json(&service_dir.join(folder))? {
        let name = stem(&path);
        if name.contains(':') {
            return Err(format!(
                "`{}`: request and workflow names must not contain `:`",
                path.display()
            ));
        }
        if skip == Some(name.as_str()) {
            continue;
        }
        loaded.insert(name, parse_file::<T>(&path)?);
    }
    Ok(loaded)
}

/// Loads the service's requests, workflows and globals, optionally replacing
/// one manifest entry with a candidate (read without parsing the old target).
pub type ServiceParts = (
    BTreeMap<String, RequestDef>,
    BTreeMap<String, Workflow>,
    Map<String, Value>,
);

pub fn load_service_parts(
    service_dir: &Path,
    request_override: Option<(&str, &RequestDef)>,
    workflow_override: Option<(&str, &Workflow)>,
) -> Result<ServiceParts, String> {
    let mut requests = load_named_dir::<RequestDef>(
        service_dir,
        "requests",
        request_override.map(|(name, _)| name),
    )?;
    if let Some((name, def)) = request_override {
        requests.insert(name.to_owned(), def.clone());
    }
    let mut workflows = load_named_dir::<Workflow>(
        service_dir,
        "workflows",
        workflow_override.map(|(name, _)| name),
    )?;
    if let Some((name, workflow)) = workflow_override {
        workflows.insert(name.to_owned(), workflow.clone());
    }
    let globals = read_globals_file(&service_dir.join("globals.json"))?;
    Ok((requests, workflows, globals))
}

/// A loaded workspace and the workspace service name matching a canonical
/// service directory (`None` when the directory is not part of the workspace).
pub struct LoadedWorkspace {
    pub path: PathBuf,
    pub workspace: Workspace,
    pub service_name: Option<String>,
}

pub fn load_workspace_for_service(
    workspace_file: &str,
    service_dir: &Path,
) -> Result<LoadedWorkspace, String> {
    let path = fs::canonicalize(workspace_file)
        .map_err(|err| format!("cannot resolve `{workspace_file}`: {err}"))?;
    if !path.is_file() {
        return Err(format!("`{workspace_file}` is not a file"));
    }
    let workspace = load_workspace(&path).map_err(|err| err.to_string())?;
    let service_name = workspace
        .services()
        .find(|service| {
            fs::canonicalize(service.dir())
                .map(|resolved| resolved == service_dir)
                .unwrap_or(false)
        })
        .map(|service| service.name().to_owned());
    Ok(LoadedWorkspace {
        path,
        workspace,
        service_name,
    })
}
