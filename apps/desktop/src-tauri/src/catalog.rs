//! Read-only view of one auto-post project ("service") for the UI sidebar.
//!
//! Files are listed straight from disk so a service with validation errors is
//! still browsable; the engine's verdict is attached as `problems`.

use std::fs;
use std::path::{Path, PathBuf};

use auto_post_core::manifest::{ManifestError, RequestDef, Workflow, load_project};
use serde::Serialize;
use serde_json::Value;

/// A service as the UI shows it: its files plus the engine's validation result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceSummary {
    pub name: String,
    pub dir: String,
    pub requests: Vec<RequestEntry>,
    pub workflows: Vec<WorkflowEntry>,
    pub problems: Vec<Problem>,
}

/// A request file. `method`/`url` are `None` when the file cannot be parsed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestEntry {
    pub name: String,
    pub file: String,
    pub method: Option<String>,
    pub url: Option<String>,
}

/// A workflow file. `steps` is `None` when the file cannot be parsed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEntry {
    pub name: String,
    pub file: String,
    pub steps: Option<usize>,
}

/// One validation problem; `file` is relative to the service directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub message: String,
    pub file: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("`{0}` is not an auto-post project: missing `{1}/` folder")]
    NotAProject(String, &'static str),
    #[error("cannot read `{path}`: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

/// Lists the requests and workflows of the project at `dir` and validates it.
pub fn read_service(dir: &Path) -> Result<ServiceSummary, CatalogError> {
    for folder in ["requests", "workflows"] {
        if !dir.join(folder).is_dir() {
            return Err(CatalogError::NotAProject(display(dir), folder));
        }
    }
    let requests = list_json(&dir.join("requests"))?
        .into_iter()
        .map(|file| request_entry(dir, &file))
        .collect();
    let workflows = list_json(&dir.join("workflows"))?
        .into_iter()
        .map(|file| workflow_entry(dir, &file))
        .collect();
    Ok(ServiceSummary {
        name: service_name(dir),
        dir: display(dir),
        requests,
        workflows,
        problems: problems_of(dir),
    })
}

fn request_entry(root: &Path, file: &Path) -> RequestEntry {
    let def = read_json(file).and_then(|json| serde_json::from_value::<RequestDef>(json).ok());
    let method = def
        .as_ref()
        .and_then(|def| serde_json::to_value(def.method).ok())
        .and_then(|value| value.as_str().map(str::to_owned));
    RequestEntry {
        name: stem(file),
        file: relative(root, file),
        method,
        url: def.map(|def| def.url),
    }
}

fn workflow_entry(root: &Path, file: &Path) -> WorkflowEntry {
    let steps = read_json(file)
        .and_then(|json| serde_json::from_value::<Workflow>(json).ok())
        .map(|workflow| workflow.steps.len());
    WorkflowEntry {
        name: stem(file),
        file: relative(root, file),
        steps,
    }
}

fn problems_of(dir: &Path) -> Vec<Problem> {
    match load_project(dir) {
        Ok(_) => Vec::new(),
        Err(err) => {
            let file = match &err {
                ManifestError::Io { path, .. }
                | ManifestError::Parse { path, .. }
                | ManifestError::GlobalsNotObject { path }
                | ManifestError::InvalidName { path } => Some(relative(dir, path)),
                _ => None,
            };
            vec![Problem {
                message: err.to_string(),
                file,
            }]
        }
    }
}

fn list_json(folder: &Path) -> Result<Vec<PathBuf>, CatalogError> {
    let io = |source| CatalogError::Io {
        path: display(folder),
        source,
    };
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "json") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn read_json(file: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(file).ok()?).ok()
}

fn service_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| display(dir))
}

fn stem(file: &Path) -> String {
    file.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/basic")
    }

    fn write(dir: &Path, rel: &str, body: &str) {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    #[test]
    fn lists_files_of_a_valid_project_without_problems() {
        let summary = read_service(&example_dir()).unwrap();

        assert_eq!(summary.name, "basic");
        let names: Vec<_> = summary.requests.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["get_profile", "login", "refresh"]);
        let login = &summary.requests[1];
        assert_eq!(login.file, "requests/login.json");
        assert_eq!(login.method.as_deref(), Some("POST"));
        assert_eq!(login.url.as_deref(), Some("{{inputs.base_url}}/auth/login"));
        let flows: Vec<_> = summary
            .workflows
            .iter()
            .map(|w| (w.name.as_str(), w.steps))
            .collect();
        assert_eq!(flows, [("login", Some(1)), ("profile", Some(3))]);
        assert!(summary.problems.is_empty());
    }

    #[test]
    fn keeps_listing_when_a_file_is_malformed_and_reports_it() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "requests/broken.json", "{ not json");
        write(tmp.path(), "workflows/empty.json", r#"{"steps": []}"#);

        let summary = read_service(tmp.path()).unwrap();

        assert_eq!(summary.requests.len(), 1);
        assert_eq!(summary.requests[0].method, None);
        assert_eq!(summary.problems.len(), 1);
        assert_eq!(
            summary.problems[0].file.as_deref(),
            Some("requests/broken.json")
        );
        assert!(summary.problems[0].message.contains("invalid JSON"));
    }

    #[test]
    fn rejects_a_folder_that_is_not_a_project() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "requests/a.json", "{}");

        let err = read_service(tmp.path()).unwrap_err();

        assert!(matches!(err, CatalogError::NotAProject(_, "workflows")));
        assert!(err.to_string().contains("missing `workflows/` folder"));
    }

    #[test]
    fn ignores_non_json_files() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "requests/notes.txt", "hi");
        fs::create_dir_all(tmp.path().join("workflows")).unwrap();

        let summary = read_service(tmp.path()).unwrap();

        assert!(summary.requests.is_empty());
    }
}
