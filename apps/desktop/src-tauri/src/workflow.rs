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
                    workflow: Some("main".into()),
                    step: Some("disabled_svc".into()),
                    kind: ProblemKind::Reference,
                    cycle: None,
                    reference: Some("legacy:ping".into()),
                    message: r#"service "legacy" is disabled (reference "legacy:ping")"#.into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("ghost_target".into()),
                    kind: ProblemKind::Reference,
                    cycle: None,
                    reference: Some("auth:nope".into()),
                    message: r#"unknown request "nope" in service "auth""#.into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("ghost_wf".into()),
                    kind: ProblemKind::Reference,
                    cycle: None,
                    reference: Some("auth:missing_wf".into()),
                    message: r#"unknown workflow "missing_wf" in service "auth""#.into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("missing".into()),
                    kind: ProblemKind::Binding,
                    cycle: None,
                    reference: Some("auth:login".into()),
                    message:
                        "workflow `main`, step `missing`: missing required input `who` of `auth:login`"
                            .into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("unknown".into()),
                    kind: ProblemKind::Binding,
                    cycle: None,
                    reference: Some("auth:login".into()),
                    message:
                        "workflow `main`, step `unknown`: `auth:login` declares no input `nope`"
                            .into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("dup".into()),
                    kind: ProblemKind::Duplicate,
                    cycle: None,
                    reference: None,
                    message: "workflow `main`: duplicate step id `dup`".into(),
                },
            ]
        );

        let self_call = serde_json::json!({"steps": [{"id": "self", "workflow": "main"}]});
        assert_eq!(
            validate_workflow(&orders_str, "workflows/main.json", Some(&ws), &self_call).unwrap(),
            vec![WorkflowProblem {
                service: "orders".into(),
                workflow: Some("main".into()),
                step: None,
                kind: ProblemKind::Cycle,
                cycle: Some(vec!["orders:main".into(), "orders:main".into()]),
                reference: None,
                message: "workflow cycle detected: orders:main -> orders:main".into(),
            }]
        );

        let cross = serde_json::json!({"steps": [{"id": "call", "workflow": "auth:refresh"}]});
        assert_eq!(
            validate_workflow(&orders_str, "workflows/main.json", Some(&ws), &cross).unwrap(),
            vec![
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("call".into()),
                    kind: ProblemKind::Binding,
                    cycle: None,
                    reference: Some("auth:refresh".into()),
                    message: "workflow `main`, step `call`: missing required input `who` of `auth:refresh`"
                        .into(),
                },
                WorkflowProblem {
                    service: "auth".into(),
                    workflow: Some("refresh".into()),
                    step: None,
                    kind: ProblemKind::Cycle,
                    cycle: Some(vec!["auth:refresh".into(), "orders:main".into(), "auth:refresh".into()]),
                    reference: None,
                    message: "workflow cycle detected: auth:refresh -> orders:main -> auth:refresh"
                        .into(),
                },
            ]
        );

        let input_change = serde_json::json!({"inputs": {"token": {}}, "steps": []});
        assert_eq!(
            validate_workflow(
                &orders_str,
                "workflows/main.json",
                Some(&ws),
                &input_change
            )
            .unwrap(),
            vec![WorkflowProblem {
                service: "auth".into(),
                workflow: Some("refresh".into()),
                step: Some("call_main".into()),
                kind: ProblemKind::Binding,
                cycle: None,
                reference: Some("orders:main".into()),
                message:
                    "workflow `refresh`, step `call_main`: missing required input `token` of `orders:main`"
                        .into(),
            }]
        );

        let err = validate_workflow(
            &orders_str,
            "workflows/main.json",
            Some(&ws),
            &serde_json::json!({"steps": [], "surprise": true}),
        )
        .unwrap_err();
        assert!(
            err.starts_with("invalid workflow `workflows/main.json`: "),
            "{err}"
        );
        assert!(err.contains("unknown field"), "{err}");
    }

    #[test]
    fn validate_reports_local_standalone_problems_through_the_core() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = project(
            tmp.path(),
            "orders",
            &[
                (
                    "requests/create.json",
                    r#"{"method":"POST","url":"http://x","inputs":{"token":{}}}"#,
                ),
                ("workflows/main.json", r#"{"steps":[]}"#),
            ],
        );
        let dir_str = dir.display().to_string();

        let valid = serde_json::json!({"steps": [{"id": "c", "request": "create", "with": {"token": "t"}}]});
        assert_eq!(
            validate_workflow(&dir_str, "workflows/main.json", None, &valid).unwrap(),
            Vec::<WorkflowProblem>::new()
        );

        let invalid = serde_json::json!({"steps": [
            {"id": "missing", "request": "create"},
            {"id": "ghost", "request": "nope"},
            {"id": "bind", "request": "create", "with": {"token": "t", "nope": 1}},
            {"id": "dup", "request": "create", "with": {"token": "t"}},
            {"id": "dup", "request": "create", "with": {"token": "t"}},
            {"id": "self", "workflow": "main"}
        ]});
        let problems = validate_workflow(&dir_str, "workflows/main.json", None, &invalid).unwrap();
        assert_eq!(
            problems,
            vec![
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("missing".into()),
                    kind: ProblemKind::Binding,
                    cycle: None,
                    reference: Some("create".into()),
                    message:
                        "workflow `main`, step `missing`: missing required input `token` of `create`"
                            .into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("ghost".into()),
                    kind: ProblemKind::Reference,
                    cycle: None,
                    reference: Some("nope".into()),
                    message: "workflow `main`, step `ghost`: unknown request `nope`".into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("bind".into()),
                    kind: ProblemKind::Binding,
                    cycle: None,
                    reference: Some("create".into()),
                    message:
                        "workflow `main`, step `bind`: `create` declares no input `nope`".into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: Some("dup".into()),
                    kind: ProblemKind::Duplicate,
                    cycle: None,
                    reference: None,
                    message: "workflow `main`: duplicate step id `dup`".into(),
                },
                WorkflowProblem {
                    service: "orders".into(),
                    workflow: Some("main".into()),
                    step: None,
                    kind: ProblemKind::Cycle,
                    cycle: Some(vec!["main".into(), "main".into()]),
                    reference: None,
                    message: "workflow cycle detected: main -> main".into(),
                },
            ]
        );
    }

    #[test]
    fn validate_rejects_a_service_that_is_not_part_of_the_workspace() {
        let (_tmp, _auth, _orders, workspace) = workspace_fixture();
        let tmp = tempfile::tempdir().unwrap();
        let outsider = project(
            tmp.path(),
            "outsider",
            &[
                (
                    "requests/ping.json",
                    r#"{"method":"GET","url":"http://x/ping"}"#,
                ),
                ("workflows/main.json", r#"{"steps":[]}"#),
            ],
        );
        let err = validate_workflow(
            &outsider.display().to_string(),
            "workflows/main.json",
            Some(&workspace.display().to_string()),
            &serde_json::json!({"steps": []}),
        )
        .unwrap_err();
        assert!(err.contains("is not part of workspace"), "{err}");
    }

    #[test]
    fn save_writes_pretty_workflow_and_roundtrips() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = project(
            tmp.path(),
            "orders",
            &[
                (
                    "requests/ping.json",
                    r#"{"method":"GET","url":"http://x/ping"}"#,
                ),
                ("workflows/main.json", r#"{"steps":[]}"#),
            ],
        );
        let dir_str = dir.display().to_string();
        let candidate = serde_json::json!({
            "inputs": {"when": {"default": "now"}},
            "steps": [{"id": "p", "request": "ping"}],
            "outputs": {"ok": "yes"}
        });

        let doc = save_workflow(&dir_str, "workflows/main.json", None, &candidate).unwrap();

        assert_eq!(doc.name, "main");
        assert_eq!(doc.service, "orders");
        assert_eq!(doc.workflow, candidate);
        let text = fs::read_to_string(dir.join("workflows/main.json")).unwrap();
        assert_eq!(
            text,
            serde_json::to_string_pretty(&candidate).unwrap() + "\n"
        );
        assert!(text.ends_with('\n'));
        let reread = read_workflow(&dir_str, "workflows/main.json", None).unwrap();
        assert_eq!(reread.workflow, candidate);
        let saved_target = doc
            .catalog
            .iter()
            .find(|t| t.kind == "workflow" && t.name == "main")
            .unwrap();
        assert_eq!(
            saved_target.inputs,
            vec![WorkflowInput {
                name: "when".into(),
                required: false,
            }]
        );
        assert_eq!(saved_target.outputs, ["ok"]);
        assert_eq!(doc.catalog, reread.catalog);
    }

    #[test]
    fn save_rejects_invalid_candidates_and_leaves_original_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = project(
            tmp.path(),
            "orders",
            &[
                (
                    "requests/create.json",
                    r#"{"method":"POST","url":"http://x/orders","inputs":{"token":{}}}"#,
                ),
                (
                    "requests/ping.json",
                    r#"{"method":"GET","url":"http://x/ping"}"#,
                ),
                ("workflows/main.json", r#"{"steps":[]}"#),
            ],
        );
        let dir_str = dir.display().to_string();
        let original = fs::read_to_string(dir.join("workflows/main.json")).unwrap();
        let cases = [
            (
                "unknown fields",
                serde_json::json!({"steps": [], "surprise": true}),
                "unknown field",
            ),
            (
                "unknown local request",
                serde_json::json!({"steps": [{"id": "c", "request": "ghost"}]}),
                "unknown request `ghost`",
            ),
            (
                "missing input",
                serde_json::json!({"steps": [{"id": "c", "request": "create"}]}),
                "missing required input `token`",
            ),
            (
                "unknown binding",
                serde_json::json!({"steps": [
                    {"id": "c", "request": "create", "with": {"token": "x", "nope": 1}}
                ]}),
                "declares no input `nope`",
            ),
            (
                "duplicate step id",
                serde_json::json!({"steps": [
                    {"id": "dup", "request": "ping"},
                    {"id": "dup", "request": "ping"}
                ]}),
                "duplicate step id `dup`",
            ),
            (
                "unknown local workflow",
                serde_json::json!({"steps": [{"id": "c", "workflow": "ghost_wf"}]}),
                "unknown workflow `ghost_wf`",
            ),
            (
                "local cycle",
                serde_json::json!({"steps": [{"id": "self", "workflow": "main"}]}),
                "workflow cycle detected: main -> main",
            ),
        ];
        for (name, value, expected) in cases {
            let err = save_workflow(&dir_str, "workflows/main.json", None, &value).unwrap_err();
            assert!(err.contains(expected), "{name}: {err}");
            assert_eq!(
                fs::read_to_string(dir.join("workflows/main.json")).unwrap(),
                original,
                "{name}"
            );
        }

        for bad in [
            "../escape.json",
            "/etc/passwd",
            "requests/ping.json",
            "workflows/../main.json",
            "workflows/main.txt",
        ] {
            let err =
                save_workflow(&dir_str, bad, None, &serde_json::json!({"steps": []})).unwrap_err();
            assert!(err.contains("invalid workflow file"), "{bad}: {err}");
        }
        assert!(!tmp.path().join("escape.json").exists());
        assert_eq!(
            fs::read_to_string(dir.join("workflows/main.json")).unwrap(),
            original
        );
    }

    #[test]
    fn save_rejects_malformed_siblings_and_missing_workspace_without_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = project(
            tmp.path(),
            "orders",
            &[
                ("workflows/main.json", r#"{"steps":[]}"#),
                ("workflows/broken.json", "{ nope"),
            ],
        );
        let dir_str = dir.display().to_string();
        let original = fs::read_to_string(dir.join("workflows/main.json")).unwrap();
        let valid = serde_json::json!({"steps": []});

        let err = save_workflow(&dir_str, "workflows/main.json", None, &valid).unwrap_err();
        assert!(err.contains("broken.json"), "{err}");
        assert_eq!(
            fs::read_to_string(dir.join("workflows/main.json")).unwrap(),
            original
        );

        let clean_root = tempfile::tempdir().unwrap();
        let clean = project(
            clean_root.path(),
            "orders",
            &[("workflows/main.json", r#"{"steps":[]}"#)],
        );
        let clean_original = fs::read_to_string(clean.join("workflows/main.json")).unwrap();
        let missing_workspace = clean_root.path().join("missing.workspace.json");
        let err = save_workflow(
            &clean.display().to_string(),
            "workflows/main.json",
            Some(&missing_workspace.display().to_string()),
            &valid,
        )
        .unwrap_err();
        assert!(err.contains("cannot resolve"), "{err}");
        assert_eq!(
            fs::read_to_string(clean.join("workflows/main.json")).unwrap(),
            clean_original
        );
    }

    #[test]
    fn save_rejects_local_and_cross_service_cycles_in_a_workspace() {
        let (_tmp, _auth, orders, workspace) = workspace_fixture();
        let orders_str = orders.display().to_string();
        let ws = workspace.display().to_string();
        let original = fs::read_to_string(orders.join("workflows/main.json")).unwrap();

        for (name, candidate) in [
            (
                "self cycle",
                serde_json::json!({"steps": [{"id": "s", "workflow": "main"}]}),
            ),
            (
                "cross-service cycle",
                serde_json::json!({"steps": [{"id": "s", "workflow": "auth:refresh"}]}),
            ),
        ] {
            let err = save_workflow(&orders_str, "workflows/main.json", Some(&ws), &candidate)
                .unwrap_err();
            assert!(err.contains("workflow cycle detected"), "{name}: {err}");
            assert_eq!(
                fs::read_to_string(orders.join("workflows/main.json")).unwrap(),
                original,
                "{name}"
            );
        }

        // A service outside the workspace is saved in local mode, so qualified
        // cross-service references are rejected like standalone projects.
        let outsider_root = tempfile::tempdir().unwrap();
        let outsider = project(
            outsider_root.path(),
            "outsider",
            &[("workflows/main.json", r#"{"steps":[]}"#)],
        );
        let outsider_original = fs::read_to_string(outsider.join("workflows/main.json")).unwrap();
        let candidate = serde_json::json!({"steps": [{"id": "s", "request": "auth:login"}]});
        let err = save_workflow(
            &outsider.display().to_string(),
            "workflows/main.json",
            Some(&ws),
            &candidate,
        )
        .unwrap_err();
        assert!(err.contains("unknown request `auth:login`"), "{err}");
        assert_eq!(
            fs::read_to_string(outsider.join("workflows/main.json")).unwrap(),
            outsider_original
        );
    }

    #[test]
    fn save_allows_qualified_cross_service_refs_and_validate_reports_real_problems() {
        let (_tmp, _auth, orders, workspace) = workspace_fixture();
        let orders_str = orders.display().to_string();
        let ws = workspace.display().to_string();

        let candidate =
            serde_json::json!({"steps": [{"id": "call_auth", "request": "auth:login"}]});
        let saved =
            save_workflow(&orders_str, "workflows/main.json", Some(&ws), &candidate).unwrap();
        assert_eq!(saved.workflow, candidate);
        assert_eq!(
            fs::read_to_string(orders.join("workflows/main.json")).unwrap(),
            serde_json::to_string_pretty(&candidate).unwrap() + "\n"
        );

        assert_eq!(
            validate_workflow(&orders_str, "workflows/main.json", Some(&ws), &candidate).unwrap(),
            vec![WorkflowProblem {
                service: "orders".into(),
                workflow: Some("main".into()),
                step: Some("call_auth".into()),
                kind: ProblemKind::Binding,
                cycle: None,
                reference: Some("auth:login".into()),
                message:
                    "workflow `main`, step `call_auth`: missing required input `who` of `auth:login`"
                        .into(),
            }]
        );

        let unknown = serde_json::json!({"steps": [{"id": "gone", "request": "auth:ghost"}]});
        save_workflow(&orders_str, "workflows/main.json", Some(&ws), &unknown).unwrap();
        assert_eq!(
            validate_workflow(&orders_str, "workflows/main.json", Some(&ws), &unknown).unwrap(),
            vec![WorkflowProblem {
                service: "orders".into(),
                workflow: Some("main".into()),
                step: Some("gone".into()),
                kind: ProblemKind::Reference,
                cycle: None,
                reference: Some("auth:ghost".into()),
                message: r#"unknown request "ghost" in service "auth""#.into(),
            }]
        );
    }

    #[test]
    fn rejects_workflow_names_containing_a_colon() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = project(
            tmp.path(),
            "orders",
            &[("workflows/a:b.json", r#"{"steps":[]}"#)],
        );
        let dir_str = dir.display().to_string();

        let err = read_workflow(&dir_str, "workflows/a:b.json", None).unwrap_err();
        assert!(err.contains("must not contain `:`"), "{err}");
        let err = validate_workflow(
            &dir_str,
            "workflows/a:b.json",
            None,
            &serde_json::json!({"steps": []}),
        )
        .unwrap_err();
        assert!(err.contains("must not contain `:`"), "{err}");
        let err = save_workflow(
            &dir_str,
            "workflows/a:b.json",
            None,
            &serde_json::json!({"steps": []}),
        )
        .unwrap_err();
        assert!(err.contains("must not contain `:`"), "{err}");
    }

    #[test]
    fn validate_local_cycle_exposes_members_including_the_edited_workflow() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = project(
            tmp.path(),
            "orders",
            &[
                (
                    "workflows/a.json",
                    r#"{"steps":[{"id":"to_main","workflow":"main"}]}"#,
                ),
                ("workflows/main.json", r#"{"steps":[]}"#),
            ],
        );
        let candidate = serde_json::json!({"steps": [{"id": "to_a", "workflow": "a"}]});
        let problems = validate_workflow(
            &dir.display().to_string(),
            "workflows/main.json",
            None,
            &candidate,
        )
        .unwrap();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].kind, ProblemKind::Cycle);
        assert_eq!(problems[0].reference, None);
        assert_eq!(
            problems[0].cycle,
            Some(vec!["a".into(), "main".into(), "a".into()])
        );
        assert!(
            problems[0]
                .cycle
                .as_ref()
                .unwrap()
                .iter()
                .any(|m| m == "main")
        );
    }

    #[test]
    fn rejects_bad_paths_and_symlinks_for_workflow_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = project(
            tmp.path(),
            "orders",
            &[
                (
                    "requests/ping.json",
                    r#"{"method":"GET","url":"http://x/ping"}"#,
                ),
                ("workflows/main.json", r#"{"steps":[]}"#),
                ("workflows/other.json", r#"{"steps":[]}"#),
            ],
        );
        let dir_str = dir.display().to_string();
        let candidate = serde_json::json!({"steps": []});

        for bad in [
            "../secret.json",
            "/etc/passwd",
            "requests/ping.json",
            "workflows/../main.json",
            "main.json",
            "workflows/main.txt",
            "workflows/sub/main.json",
        ] {
            for (command, err) in [
                ("read", read_workflow(&dir_str, bad, None).unwrap_err()),
                (
                    "save",
                    save_workflow(&dir_str, bad, None, &candidate).unwrap_err(),
                ),
                (
                    "validate",
                    validate_workflow(&dir_str, bad, None, &candidate).unwrap_err(),
                ),
            ] {
                assert!(
                    err.contains("invalid workflow file"),
                    "{command} {bad}: {err}"
                );
            }
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            let other_path = dir.join("workflows/other.json");
            let other_before = fs::read_to_string(&other_path).unwrap();
            symlink("other.json", dir.join("workflows/alias.json")).unwrap();
            for (command, err) in [
                (
                    "read",
                    read_workflow(&dir_str, "workflows/alias.json", None).unwrap_err(),
                ),
                (
                    "save",
                    save_workflow(&dir_str, "workflows/alias.json", None, &candidate).unwrap_err(),
                ),
                (
                    "validate",
                    validate_workflow(&dir_str, "workflows/alias.json", None, &candidate)
                        .unwrap_err(),
                ),
            ] {
                assert!(
                    err.contains("invalid workflow file"),
                    "{command} alias: {err}"
                );
            }
            assert_eq!(fs::read_to_string(&other_path).unwrap(), other_before);

            write(tmp.path(), "outside.json", r#"{"steps":[]}"#);
            let outside = tmp.path().join("outside.json");
            let outside_before = fs::read_to_string(&outside).unwrap();
            symlink(&outside, dir.join("workflows/escape.json")).unwrap();
            for (command, err) in [
                (
                    "read",
                    read_workflow(&dir_str, "workflows/escape.json", None).unwrap_err(),
                ),
                (
                    "save",
                    save_workflow(&dir_str, "workflows/escape.json", None, &candidate).unwrap_err(),
                ),
                (
                    "validate",
                    validate_workflow(&dir_str, "workflows/escape.json", None, &candidate)
                        .unwrap_err(),
                ),
            ] {
                assert!(
                    err.contains("invalid workflow file"),
                    "{command} escape: {err}"
                );
            }
            assert_eq!(fs::read_to_string(&outside).unwrap(), outside_before);

            let alias_service = tmp.path().join("alias-service");
            fs::create_dir_all(&alias_service).unwrap();
            symlink(dir.join("workflows"), alias_service.join("workflows")).unwrap();
            let alias_service_str = alias_service.display().to_string();
            for (command, err) in [
                (
                    "read",
                    read_workflow(&alias_service_str, "workflows/main.json", None).unwrap_err(),
                ),
                (
                    "save",
                    save_workflow(&alias_service_str, "workflows/main.json", None, &candidate)
                        .unwrap_err(),
                ),
                (
                    "validate",
                    validate_workflow(&alias_service_str, "workflows/main.json", None, &candidate)
                        .unwrap_err(),
                ),
            ] {
                assert!(
                    err.contains("invalid workflow file"),
                    "{command} alias service: {err}"
                );
            }
        }
    }
}
