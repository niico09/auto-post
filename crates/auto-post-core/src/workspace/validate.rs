//! Cross-service reference validation of a workspace, including the call
//! graph cycles that cross service boundaries.

use std::collections::{BTreeMap, HashSet};

use crate::manifest::{
    validate_workflow, InputDef, ReferenceError, ResolveError, TargetKind, TargetResolver, Workflow,
};

use super::{Service, Workspace};

/// A cross-service reference problem. It does not stop the workspace from
/// loading; running the offending step fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceProblem {
    /// Service that owns the offending workflow.
    pub service: String,
    /// Workflow holding the problem; `None` for workspace-level problems.
    pub workflow: Option<String>,
    /// Step holding the problem; `None` for workflow-wide problems (cycles).
    pub step: Option<String>,
    pub message: String,
}

pub(super) fn validate(workspace: &Workspace) -> Vec<WorkspaceProblem> {
    let mut problems = Vec::new();
    for service in workspace.services() {
        check_service(service, workspace, &mut problems);
    }
    detect_cycles(workspace, &mut problems);
    problems
}

/// Resolves references from one service of the workspace to their target
/// service and target definition.
struct WorkspaceResolver<'a> {
    workspace: &'a Workspace,
    current: &'a str,
}

impl TargetResolver for WorkspaceResolver<'_> {
    fn resolve(
        &self,
        kind: TargetKind,
        reference: &str,
    ) -> Result<Option<&BTreeMap<String, InputDef>>, ResolveError> {
        resolve_target(self.workspace, self.current, reference, kind).map(Some)
    }
}

fn check_service(service: &Service, workspace: &Workspace, problems: &mut Vec<WorkspaceProblem>) {
    let name = service.name();
    let resolver = WorkspaceResolver {
        workspace,
        current: name,
    };
    for (workflow_name, workflow) in service.project().workflows() {
        for failure in validate_workflow(workflow_name, workflow, &resolver) {
            problems.push(WorkspaceProblem {
                service: name.to_owned(),
                workflow: Some(workflow_name.to_owned()),
                step: failure.step,
                message: failure.error.to_string(),
            });
        }
    }
}

/// Resolves `reference` from `current` and returns the target's declared
/// inputs.
fn resolve_target<'a>(
    workspace: &'a Workspace,
    current: &str,
    reference: &str,
    kind: TargetKind,
) -> Result<&'a BTreeMap<String, InputDef>, ResolveError> {
    let (service, local) = workspace.resolve_service(current, reference)?;
    match kind {
        TargetKind::Request => service
            .project()
            .request(local)
            .map(|def| &def.inputs)
            .ok_or_else(|| {
                ReferenceError::UnknownServiceRequest {
                    service: service.name().to_owned(),
                    name: local.to_owned(),
                }
                .into()
            }),
        TargetKind::Workflow => service
            .project()
            .workflow(local)
            .map(|def| &def.inputs)
            .ok_or_else(|| {
                ReferenceError::UnknownServiceWorkflow {
                    service: service.name().to_owned(),
                    name: local.to_owned(),
                }
                .into()
            }),
    }
}

/// A service and workflow in the workspace call graph.
type Node<'a> = (&'a str, &'a str, &'a Workflow);

fn detect_cycles(workspace: &Workspace, problems: &mut Vec<WorkspaceProblem>) {
    let mut done: HashSet<(&str, &str)> = HashSet::new();
    let mut stack: Vec<Node> = Vec::new();
    for service in workspace.services() {
        for (workflow_name, workflow) in service.project().workflows() {
            visit(
                &(service.name(), workflow_name, workflow),
                workspace,
                &mut done,
                &mut stack,
                problems,
            );
        }
    }
}

fn visit<'a>(
    node: &Node<'a>,
    workspace: &'a Workspace,
    done: &mut HashSet<(&'a str, &'a str)>,
    stack: &mut Vec<Node<'a>>,
    problems: &mut Vec<WorkspaceProblem>,
) {
    let key = (node.0, node.1);
    if let Some(position) = stack
        .iter()
        .position(|visiting| (visiting.0, visiting.1) == key)
    {
        let mut cycle: Vec<String> = stack[position..]
            .iter()
            .map(|(service, workflow, _)| format!("{service}:{workflow}"))
            .collect();
        cycle.push(format!("{}:{}", node.0, node.1));
        problems.push(WorkspaceProblem {
            service: node.0.to_owned(),
            workflow: Some(node.1.to_owned()),
            step: None,
            message: format!("workflow cycle detected: {}", cycle.join(" -> ")),
        });
        return;
    }
    if done.contains(&key) {
        return;
    }
    stack.push((node.0, node.1, node.2));
    for dependency in node.2.referenced_workflows() {
        let Ok((target, name)) = workspace.resolve_service(node.0, dependency) else {
            continue;
        };
        let Some(workflow) = target.project().workflow(name) else {
            continue;
        };
        visit(
            &(target.name(), name, workflow),
            workspace,
            done,
            stack,
            problems,
        );
    }
    stack.pop();
    done.insert(key);
}
