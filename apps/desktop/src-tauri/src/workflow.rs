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
