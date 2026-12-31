//! Workflow builder backend: reads, saves and validates one workflow file
//! through the real engine, with workspace-aware catalog and problems.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use auto_post_core::manifest::{
    InputDef, ProblemKind, Project, RequestDef, Workflow, validate_parts,
};
use auto_post_core::workspace::{Workspace, WorkspaceProblem};
use serde::Serialize;
use serde_json::Value;

use crate::service::{
    list_json, load_service_parts, load_workspace_for_service, parse_optional, read_globals_file,
    relative, resolve_manifest_file, resolve_service_dir, service_basename, stem,
};

/// A workflow file as the builder loads it, plus the catalog of available
/// targets and global key names.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDocument {
    pub name: String,
    pub file: String,
    pub service_dir: String,
    pub service: String,
    pub workflow: Value,
    pub catalog: Vec<WorkflowTarget>,
    pub globals: Vec<String>,
}

/// One request or workflow that a step can target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowTarget {
    pub service: String,
    pub kind: String,
    pub name: String,
    pub method: Option<String>,
    pub inputs: Vec<WorkflowInput>,
    pub outputs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowInput {
    pub name: String,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowProblem {
    pub service: String,
    pub workflow: Option<String>,
    pub step: Option<String>,
    pub kind: ProblemKind,
    pub reference: Option<String>,
    pub cycle: Option<Vec<String>>,
    pub message: String,
}

impl From<WorkspaceProblem> for WorkflowProblem {
    fn from(problem: WorkspaceProblem) -> Self {
        Self {
            service: problem.service,
            workflow: problem.workflow,
            step: problem.step,
            kind: problem.kind,
            reference: problem.reference,
            cycle: problem.cycle,
            message: problem.message,
        }
    }
}

pub fn read_workflow(
    service_dir: &str,
    file: &str,
    workspace: Option<&str>,
) -> Result<WorkflowDocument, String> {
    let (dir, path) = resolve_workflow_path(service_dir, file)?;
    let text = fs::read_to_string(&path)
        .map_err(|err| format!("cannot read `{}`: {err}", relative(&dir, &path)))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|err| format!("invalid workflow `{file}`: {err}"))?;
    parse_workflow(file, &value)?;
    let context = resolve_document_context(&dir, workspace)?;
    Ok(document(&dir, &path, value, context))
}

pub fn save_workflow(
    service_dir: &str,
    file: &str,
    workspace: Option<&str>,
    workflow: &Value,
) -> Result<WorkflowDocument, String> {
    let (dir, path) = resolve_workflow_path(service_dir, file)?;
    let name = stem(&path);
    let candidate = parse_workflow(file, workflow)?;
    if name.contains(':') {
        return Err("request and workflow names must not contain `:`".to_owned());
    }
    let loaded = match workspace {
        Some(workspace_file) => Some(load_workspace_for_service(workspace_file, &dir)?),
        None => None,
    };
    let member = loaded
        .as_ref()
        .and_then(|loaded| loaded.service_name.as_deref().map(|name| (loaded, name)));
    let mut context = if let Some((loaded, service_name)) = member {
        validate_candidate_manifest(&dir, &name, &candidate, true)?;
        let problems =
            loaded
                .workspace
                .validate_workflow_candidate(service_name, &name, &candidate);
        let qualified = format!("{service_name}:{name}");
        if let Some(problem) = problems.into_iter().find(|problem| {
            problem.kind == ProblemKind::Cycle
                && problem
                    .cycle
                    .as_ref()
                    .is_some_and(|members| members.iter().any(|member| member == &qualified))
        }) {
            return Err(problem.message);
        }
        workspace_context(&loaded.workspace, service_name)?
    } else {
        validate_candidate_manifest(&dir, &name, &candidate, false)?;
        local_document_context(&dir)?
    };
    upsert_workflow_target(
        &mut context.catalog,
        &context.service_name,
        &name,
        &candidate,
    );
    let text = serde_json::to_string_pretty(workflow)
        .map_err(|err| format!("cannot serialize workflow `{name}`: {err}"))?
        + "\n";
    fs::write(&path, text)
        .map_err(|err| format!("cannot write `{}`: {err}", relative(&dir, &path)))?;
    Ok(document(&dir, &path, workflow.clone(), context))
}

pub fn validate_workflow(
    service_dir: &str,
    file: &str,
    workspace: Option<&str>,
    workflow: &Value,
) -> Result<Vec<WorkflowProblem>, String> {
    let (dir, path) = resolve_workflow_path(service_dir, file)?;
    let name = stem(&path);
    let candidate = parse_workflow(file, workflow)?;
    if let Some(workspace_file) = workspace {
        let loaded = load_workspace_for_service(workspace_file, &dir)?;
        let Some(service_name) = loaded.service_name else {
            return Err(format!(
                "service `{}` is not part of workspace `{}`",
                dir.display(),
                loaded.path.display()
            ));
        };
        return Ok(loaded
            .workspace
            .validate_workflow_candidate(&service_name, &name, &candidate)
            .into_iter()
            .map(WorkflowProblem::from)
            .collect());
    }
    let (requests, workflows, _globals) =
        load_service_parts(&dir, None, Some((&name, &candidate)))?;
    let service = service_basename(&dir);
    Ok(validate_parts(&requests, &workflows, false)
        .into_iter()
        .map(|problem| {
            WorkflowProblem::from(WorkspaceProblem::from_manifest(service.clone(), problem))
        })
        .collect())
}

struct DocumentContext {
    service_name: String,
    catalog: Vec<WorkflowTarget>,
    globals: Vec<String>,
}

fn workspace_context(workspace: &Workspace, service_name: &str) -> Result<DocumentContext, String> {
    let globals = workspace
        .initial_globals(service_name, None)
        .map_err(|err| err.to_string())?;
    Ok(DocumentContext {
        service_name: service_name.to_owned(),
        catalog: workspace_catalog(workspace),
        globals: sorted_keys(&globals),
    })
}

fn local_document_context(service_dir: &Path) -> Result<DocumentContext, String> {
    let globals = read_globals_file(&service_dir.join("globals.json"))?;
    Ok(DocumentContext {
        service_name: service_basename(service_dir),
        catalog: local_catalog(service_dir)?,
        globals: sorted_keys(&globals),
    })
}

fn resolve_document_context(
    service_dir: &Path,
    workspace: Option<&str>,
) -> Result<DocumentContext, String> {
    if let Some(workspace_file) = workspace {
        let loaded = load_workspace_for_service(workspace_file, service_dir)?;
        if let Some(service_name) = loaded.service_name {
            return workspace_context(&loaded.workspace, &service_name);
        }
    }
    local_document_context(service_dir)
}

fn document(
    dir: &Path,
    path: &Path,
    workflow: Value,
    context: DocumentContext,
) -> WorkflowDocument {
    WorkflowDocument {
        name: stem(path),
        file: relative(dir, path),
        service_dir: dir.display().to_string(),
        service: context.service_name,
        workflow,
        catalog: context.catalog,
        globals: context.globals,
    }
}

fn workspace_catalog(workspace: &Workspace) -> Vec<WorkflowTarget> {
    let mut targets = Vec::new();
    for service in workspace.services() {
        let project = service.project();
        for name in project.request_names() {
            if let Some(def) = project.request(name) {
                targets.push(request_target(service.name(), name, def));
            }
        }
        for name in project.workflow_names() {
            if let Some(workflow) = project.workflow(name) {
                targets.push(workflow_target(service.name(), name, workflow));
            }
        }
    }
    targets
}

fn local_catalog(service_dir: &Path) -> Result<Vec<WorkflowTarget>, String> {
    let service = service_basename(service_dir);
    let mut targets = Vec::new();
    let mut requests = BTreeMap::new();
    for path in list_json(&service_dir.join("requests"))? {
        if let Some(def) = parse_optional::<RequestDef>(&path) {
            requests.insert(stem(&path), def);
        }
    }
    for (name, def) in &requests {
        targets.push(request_target(&service, name, def));
    }
    let mut workflows = BTreeMap::new();
    for path in list_json(&service_dir.join("workflows"))? {
        if let Some(workflow) = parse_optional::<Workflow>(&path) {
            workflows.insert(stem(&path), workflow);
        }
    }
    for (name, workflow) in &workflows {
        targets.push(workflow_target(&service, name, workflow));
    }
    Ok(targets)
}

fn request_target(service: &str, name: &str, def: &RequestDef) -> WorkflowTarget {
    WorkflowTarget {
        service: service.to_owned(),
        kind: "request".to_owned(),
        name: name.to_owned(),
        method: serde_json::to_value(def.method)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned)),
        inputs: input_entries(&def.inputs),
        outputs: def.outputs.keys().cloned().collect(),
    }
}

fn workflow_target(service: &str, name: &str, workflow: &Workflow) -> WorkflowTarget {
    WorkflowTarget {
        service: service.to_owned(),
        kind: "workflow".to_owned(),
        name: name.to_owned(),
        method: None,
        inputs: input_entries(&workflow.inputs),
        outputs: workflow.outputs.keys().cloned().collect(),
    }
}

fn input_entries(inputs: &BTreeMap<String, InputDef>) -> Vec<WorkflowInput> {
    inputs
        .iter()
        .map(|(name, def)| WorkflowInput {
            name: name.clone(),
            required: def.is_required(),
        })
        .collect()
}

fn upsert_workflow_target(
    catalog: &mut Vec<WorkflowTarget>,
    service: &str,
    name: &str,
    workflow: &Workflow,
) {
    let target = workflow_target(service, name, workflow);
    if let Some(existing) = catalog
        .iter_mut()
        .find(|entry| entry.service == service && entry.kind == "workflow" && entry.name == name)
    {
        *existing = target;
    } else {
        catalog.push(target);
    }
    catalog.sort_by(|a, b| {
        (a.service.as_str(), a.kind.as_str(), a.name.as_str()).cmp(&(
            b.service.as_str(),
            b.kind.as_str(),
            b.name.as_str(),
        ))
    });
}

fn sorted_keys(map: &serde_json::Map<String, Value>) -> Vec<String> {
    let mut keys: Vec<String> = map.keys().cloned().collect();
    keys.sort();
    keys
}

fn parse_workflow(file: &str, workflow: &Value) -> Result<Workflow, String> {
    serde_json::from_value(workflow.clone())
        .map_err(|err| format!("invalid workflow `{file}`: {err}"))
}

fn validate_candidate_manifest(
    service_dir: &Path,
    name: &str,
    workflow: &Workflow,
    external_refs: bool,
) -> Result<(), String> {
    let (requests, workflows, globals) =
        load_service_parts(service_dir, None, Some((name, workflow)))?;
    let result = if external_refs {
        Project::from_parts_with_external_refs(requests, workflows, globals)
    } else {
        Project::from_parts(requests, workflows, globals)
    };
    result.map(|_| ()).map_err(|err| err.to_string())
}

fn resolve_workflow_path(service_dir: &str, file: &str) -> Result<(PathBuf, PathBuf), String> {
    let dir = resolve_service_dir(service_dir)?;
    let path = resolve_manifest_file(&dir, "workflows", file, "workflow")?;
    if stem(&path).contains(':') {
        return Err("request and workflow names must not contain `:`".to_owned());
    }
    Ok((dir, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn write(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn project(root: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(dir.join("requests")).unwrap();
        fs::create_dir_all(dir.join("workflows")).unwrap();
        for (rel, content) in files {
            write(&dir, rel, content);
        }
        fs::canonicalize(dir).unwrap()
    }

    fn workspace_fixture() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let auth = project(
            root,
            "auth",
            &[
                (
                    "requests/login.json",
                    r#"{
                      "method": "POST",
                      "url": "http://x/login",
                      "inputs": {"who": {}, "remember": {"default": false}},
                      "outputs": {
                        "token": {"from": "body", "path": "$.token"},
                        "status": {"from": "status"}
                      }
                    }"#,
                ),
                (
                    "workflows/refresh.json",
                    r#"{
                      "inputs": {"who": {}},
                      "steps": [
                        {"id": "l", "request": "login", "with": {"who": "{{inputs.who}}"}},
                        {"id": "call_main", "workflow": "orders:main"}
                      ],
                      "outputs": {"token": "{{steps.l.token}}"}
                    }"#,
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
        let orders = project(
            root,
            "orders",
            &[
                (
                    "requests/ping.json",
                    r#"{"method":"GET","url":"http://x/ping"}"#,
                ),
                (
                    "requests/create.json",
                    r#"{"method":"POST","url":"http://x/orders","inputs":{"token":{},"sku":{"default":"A1"}}}"#,
                ),
                ("workflows/main.json", r#"{"steps":[]}"#),
                (
                    "globals.json",
                    r#"{"base_url":"http://local","region":"eu"}"#,
                ),
            ],
        );
        write(
            root,
            "auto-post.workspace.json",
            &serde_json::to_string_pretty(&serde_json::json!({
                "version": 1,
                "services": [
                    {"name": "auth", "path": "auth", "hue": 265},
                    {"name": "orders", "path": "orders", "hue": 195},
                    {"name": "legacy", "path": "legacy", "hue": 110, "enabled": false}
                ],
                "globals": {
                    "base_url": "http://workspace",
                    "workspace_only": "secret-ws"
                },
                "overrides": {
                    "orders": {
                        "globals": {
                            "region": "override",
                            "override_only": "secret-override"
                        }
                    }
                }
            }))
            .unwrap(),
        );
        let workspace = fs::canonicalize(root.join("auto-post.workspace.json")).unwrap();
        (tmp, auth, orders, workspace)
    }

    #[test]
    fn reads_workflow_across_a_workspace_with_catalog_and_globals_keys() {
        let (_tmp, auth, orders, workspace) = workspace_fixture();
        let ws = workspace.display().to_string();
        let orders_str = orders.display().to_string();

        let doc = read_workflow(&orders_str, "workflows/main.json", Some(&ws)).unwrap();

        assert_eq!(doc.name, "main");
        assert_eq!(doc.file, "workflows/main.json");
        assert_eq!(doc.service_dir, orders_str);
        assert_eq!(doc.service, "orders");
        assert_eq!(doc.workflow, serde_json::json!({"steps": []}));
        assert_eq!(
            doc.globals,
            ["base_url", "override_only", "region", "workspace_only"]
        );
        let json = serde_json::to_value(&doc).unwrap();
        assert_eq!(json["serviceDir"], orders_str);
        assert_eq!(json["globals"][0], "base_url");
        let serialized = json.to_string();
        assert!(!serialized.contains("http://workspace"));
        assert!(!serialized.contains("secret-ws"));
        assert!(!serialized.contains("secret-override"));

        let targets: Vec<_> = doc
            .catalog
            .iter()
            .map(|t| (t.service.as_str(), t.kind.as_str(), t.name.as_str()))
            .collect();
        assert_eq!(
            targets,
            vec![
                ("auth", "request", "login"),
                ("auth", "workflow", "refresh"),
                ("legacy", "request", "ping"),
                ("legacy", "workflow", "noop"),
                ("orders", "request", "create"),
                ("orders", "request", "ping"),
                ("orders", "workflow", "main"),
            ]
        );
        let login = doc
            .catalog
            .iter()
            .find(|t| t.service == "auth" && t.name == "login")
            .unwrap();
        assert_eq!(login.method.as_deref(), Some("POST"));
        assert_eq!(
            login.inputs,
            vec![
                WorkflowInput {
                    name: "remember".into(),
                    required: false,
                },
                WorkflowInput {
                    name: "who".into(),
                    required: true,
                },
            ]
        );
        assert_eq!(login.outputs, ["status", "token"]);
        let refresh = doc
            .catalog
            .iter()
            .find(|t| t.service == "auth" && t.name == "refresh")
            .unwrap();
        assert_eq!(refresh.method, None);
        assert_eq!(
            refresh.inputs,
            vec![WorkflowInput {
                name: "who".into(),
                required: true,
            }]
        );
        assert_eq!(refresh.outputs, ["token"]);
        let create = doc
            .catalog
            .iter()
            .find(|t| t.service == "orders" && t.name == "create")
            .unwrap();
        assert_eq!(
            create.inputs,
            vec![
                WorkflowInput {
                    name: "sku".into(),
                    required: false,
                },
                WorkflowInput {
                    name: "token".into(),
                    required: true,
                },
            ]
        );
        assert_eq!(create.outputs, Vec::<String>::new());

        // Local mode lists only the service itself with its own globals keys.
        let local = read_workflow(&orders_str, "workflows/main.json", None).unwrap();
        assert_eq!(local.service, "orders");
        assert_eq!(local.globals, ["base_url", "region"]);
        assert_eq!(
            local
                .catalog
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            ["create", "ping", "main"]
        );

        let auth_doc = read_workflow(
            &auth.display().to_string(),
            "workflows/refresh.json",
            Some(&ws),
        )
        .unwrap();
        assert_eq!(auth_doc.service, "auth");
        assert_eq!(auth_doc.workflow["inputs"]["who"], serde_json::json!({}));
        assert_eq!(auth_doc.globals, ["base_url", "workspace_only"]);
    }

    #[test]
    fn read_uses_the_workspace_service_name_and_falls_back_locally_outside_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let backend = project(
            root,
            "backend",
            &[
                (
                    "requests/health.json",
                    r#"{"method":"GET","url":"http://x/health","inputs":{"verbose":{"default":false}}}"#,
                ),
                ("workflows/main.json", r#"{"steps":[]}"#),
                ("globals.json", r#"{"local_key":"local-secret"}"#),
            ],
        );
        write(
            root,
            "auto-post.workspace.json",
            &serde_json::to_string_pretty(&serde_json::json!({
                "version": 1,
                "services": [
                    {"name": "billing-api", "path": "backend", "hue": 10}
                ],
                "globals": {"workspace_key": "hidden"}
            }))
            .unwrap(),
        );
        let workspace = fs::canonicalize(root.join("auto-post.workspace.json")).unwrap();

        let doc = read_workflow(
            &backend.display().to_string(),
            "workflows/main.json",
            Some(&workspace.display().to_string()),
        )
        .unwrap();
        assert_eq!(doc.service, "billing-api");
        assert_eq!(doc.globals, ["local_key", "workspace_key"]);
        assert_eq!(
            doc.catalog
                .iter()
                .map(|t| (t.service.as_str(), t.name.as_str()))
                .collect::<Vec<_>>(),
            [("billing-api", "health"), ("billing-api", "main")]
        );

        let outsider = project(
            root,
            "outsider",
            &[
                (
                    "requests/ping.json",
                    r#"{"method":"GET","url":"http://x/ping"}"#,
                ),
                ("workflows/main.json", r#"{"steps":[]}"#),
                ("globals.json", r#"{"local_key":"yes"}"#),
            ],
        );
        let fallback = read_workflow(
            &outsider.display().to_string(),
            "workflows/main.json",
            Some(&workspace.display().to_string()),
        )
        .unwrap();
        assert_eq!(fallback.service, "outsider");
        assert_eq!(fallback.globals, ["local_key"]);
        assert_eq!(
            fallback
                .catalog
                .iter()
                .map(|t| (t.service.as_str(), t.name.as_str()))
                .collect::<Vec<_>>(),
            [("outsider", "ping"), ("outsider", "main")]
        );
    }

    #[test]
    fn read_rejects_unknown_fields_and_bad_shapes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = project(
            tmp.path(),
            "orders",
            &[
                ("workflows/extra.json", r#"{"steps":[],"surprise":true}"#),
                ("workflows/bad_shape.json", r#"{"steps":[{"id":"a"}]}"#),
                ("workflows/broken.json", "{ nope"),
            ],
        );
        let dir_str = dir.display().to_string();

        let err = read_workflow(&dir_str, "workflows/extra.json", None).unwrap_err();
        assert!(
            err.starts_with("invalid workflow `workflows/extra.json`: "),
            "{err}"
        );
        assert!(err.contains("unknown field"), "{err}");
        let err = read_workflow(&dir_str, "workflows/bad_shape.json", None).unwrap_err();
        assert!(
            err.starts_with("invalid workflow `workflows/bad_shape.json`: "),
            "{err}"
        );
        let err = read_workflow(&dir_str, "workflows/broken.json", None).unwrap_err();
        assert!(
            err.starts_with("invalid workflow `workflows/broken.json`: "),
            "{err}"
        );
    }

    #[test]
    fn validate_reports_cross_service_problems_and_cycles_in_a_workspace() {
        let (_tmp, _auth, orders, workspace) = workspace_fixture();
        let orders_str = orders.display().to_string();
        let ws = workspace.display().to_string();

        let candidate = serde_json::json!({
            "steps": [
                {"id": "ghost_svc", "request": "billing:charge"},
                {"id": "disabled_svc", "request": "legacy:ping"},
                {"id": "ghost_target", "request": "auth:nope"},
                {"id": "ghost_wf", "workflow": "auth:missing_wf"},
                {"id": "missing", "request": "auth:login"},
                {"id": "unknown", "request": "auth:login", "with": {"who": "x", "nope": 1}},
                {"id": "dup", "request": "ping"},
                {"id": "dup", "request": "ping"}
            ]
        });
        let problems =
            validate_workflow(&orders_str, "workflows/main.json", Some(&ws), &candidate).unwrap();
        assert_eq!(
            problems,
            vec![
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("ghost_svc".into()),
                    kind: ProblemKind::Reference,
                    cycle: None,
                    reference: Some("billing:charge".into()),
                    message: r#"unknown service "billing" in reference "billing:charge""#.into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
