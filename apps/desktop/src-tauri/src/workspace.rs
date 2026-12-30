//! Read-only view of a multi-service workspace for the UI.

use std::fs;
use std::path::Path;

use auto_post_core::workspace::{WorkspaceProblem, load_workspace};
use serde::Serialize;

use crate::catalog::{self, RequestEntry, WorkflowEntry};

/// A workspace as the UI shows it: its services, shared environments and
/// workspace-level validation problems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSummary {
    pub path: String,
    pub services: Vec<WorkspaceServiceSummary>,
    pub problems: Vec<WorkspaceProblemEntry>,
    pub environments: Vec<String>,
    pub default_environment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceServiceSummary {
    pub name: String,
    pub dir: String,
    pub hue: u16,
    pub enabled: bool,
    pub requests: Vec<RequestEntry>,
    pub workflows: Vec<WorkflowEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceProblemEntry {
    pub service: String,
    pub workflow: Option<String>,
    pub step: Option<String>,
    pub message: String,
}

impl From<&WorkspaceProblem> for WorkspaceProblemEntry {
    fn from(problem: &WorkspaceProblem) -> Self {
        Self {
            service: problem.service.clone(),
            workflow: problem.workflow.clone(),
            step: problem.step.clone(),
            message: problem.message.clone(),
        }
    }
}

/// Loads the workspace at `path` through the engine and lists every service's
/// files plus the workspace-level problems and environments.
pub fn read_workspace(path: &Path) -> Result<WorkspaceSummary, String> {
    let workspace = load_workspace(path).map_err(|err| err.to_string())?;
    let mut services = Vec::new();
    for service in workspace.services() {
        let dir = fs::canonicalize(service.dir())
            .map_err(|err| format!("cannot resolve `{}`: {err}", service.dir().display()))?;
        let files = catalog::read_service(&dir).map_err(|err| err.to_string())?;
        services.push(WorkspaceServiceSummary {
            name: service.name().to_owned(),
            dir: dir.display().to_string(),
            hue: service.hue(),
            enabled: service.enabled(),
            requests: files.requests,
            workflows: files.workflows,
        });
    }
    Ok(WorkspaceSummary {
        path: path.display().to_string(),
        services,
        problems: workspace
            .problems()
            .iter()
            .map(WorkspaceProblemEntry::from)
            .collect(),
        environments: workspace.environments().map(str::to_owned).collect(),
        default_environment: workspace.default_environment().map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn project(root: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(dir.join("requests")).unwrap();
        fs::create_dir_all(dir.join("workflows")).unwrap();
        for (rel, content) in files {
            write(&dir.join(rel), content);
        }
        dir
    }

    #[test]
    fn opens_a_workspace_with_services_problems_and_environments() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        project(
            root,
            "auth",
            &[
                (
                    "requests/login.json",
                    r#"{"method":"POST","url":"http://x/login"}"#,
                ),
                (
                    "workflows/refresh.json",
                    r#"{"steps":[{"id":"l","request":"login"}]}"#,
                ),
            ],
        );
        project(
            root,
            "orders",
            &[
                (
                    "requests/place.json",
                    r#"{"method":"POST","url":"http://x/place"}"#,
                ),
                (
                    "workflows/main.json",
                    r#"{"steps":[
                        {"id":"call_auth","request":"auth:login"},
                        {"id":"ghost","request":"billing:charge"}
                    ]}"#,
                ),
            ],
        );
        project(
            root,
            "legacy",
            &[
                (
                    "requests/ping.json",
                    r#"{"method":"GET","url":"http://x/ping"}"#,
                ),
                ("workflows/noop.json", r#"{"steps":[]}"#),
            ],
        );
        let file = root.join("auto-post.workspace.json");
        write(
            &file,
            &serde_json::to_string_pretty(&serde_json::json!({
                "version": 1,
                "services": [
                    {"name": "auth", "path": "auth", "hue": 265},
                    {"name": "orders", "path": "orders", "hue": 195},
                    {"name": "legacy", "path": "legacy", "hue": 110, "enabled": false}
                ],
                "globals": {"base_url": "http://x"},
                "environments": {
                    "dev": {"base_url": "http://dev"},
                    "prod": {"base_url": "http://prod"}
                },
                "defaultEnvironment": "dev"
            }))
            .unwrap(),
        );

        let summary = crate::open_workspace(file.display().to_string()).unwrap();

        assert_eq!(
            summary.path,
            fs::canonicalize(&file).unwrap().display().to_string()
        );
        assert_eq!(
            summary
                .services
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["auth", "legacy", "orders"]
        );
        let auth = &summary.services[0];
        assert_eq!(auth.hue, 265);
        assert!(auth.enabled);
        assert_eq!(
            auth.dir,
            fs::canonicalize(root.join("auth"))
                .unwrap()
                .display()
                .to_string()
        );
        assert_eq!(auth.requests.len(), 1);
        assert_eq!(auth.requests[0].name, "login");
        assert_eq!(auth.requests[0].file, "requests/login.json");
        assert_eq!(auth.requests[0].method.as_deref(), Some("POST"));
        assert_eq!(
            auth.workflows
                .iter()
                .map(|w| (w.name.as_str(), w.steps))
                .collect::<Vec<_>>(),
            [("refresh", Some(1))]
        );
        let legacy = &summary.services[1];
        assert_eq!(legacy.hue, 110);
        assert!(!legacy.enabled);
        let orders = &summary.services[2];
        assert_eq!(orders.hue, 195);
        assert!(orders.enabled);
        assert_eq!(
            summary.problems,
            [WorkspaceProblemEntry {
                service: "orders".to_owned(),
                workflow: Some("main".to_owned()),
                step: Some("ghost".to_owned()),
                message: r#"unknown service "billing" in reference "billing:charge""#.to_owned(),
            }]
        );
        assert_eq!(summary.environments, ["dev", "prod"]);
        assert_eq!(summary.default_environment.as_deref(), Some("dev"));

        let json = serde_json::to_value(&summary).unwrap();
        assert!(json.get("defaultEnvironment").is_some());
        assert_eq!(json["services"][0]["hue"], 265);
        assert_eq!(json["services"][0]["enabled"], true);
        assert_eq!(json["problems"][0]["workflow"], "main");
        assert_eq!(json["problems"][0]["step"], "ghost");
    }

    #[test]
    fn rejects_a_path_that_is_not_a_file() {
        let tmp = tempfile::tempdir().unwrap();

        let err = crate::open_workspace(tmp.path().display().to_string()).unwrap_err();

        assert!(err.contains("is not a file"), "{err}");
    }

    #[test]
    fn surfaces_workspace_load_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("auto-post.workspace.json");
        write(&file, r#"{"version": 2, "services": []}"#);

        let err = crate::open_workspace(file.display().to_string()).unwrap_err();

        assert!(err.contains("unsupported workspace version 2"), "{err}");
    }
}
