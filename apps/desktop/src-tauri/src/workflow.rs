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

