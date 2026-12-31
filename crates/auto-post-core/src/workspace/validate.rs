//! Cross-service reference validation of a workspace, including the call
//! graph cycles that cross service boundaries.

use std::collections::{BTreeMap, HashSet};

use crate::manifest::{
    validate_workflow, InputDef, ManifestProblem, ProblemKind, ReferenceError, ResolveError,
    TargetKind, TargetResolver, Workflow,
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
    pub kind: ProblemKind,
    /// Step/recovery reference that produced the problem, when it has one.
    /// Cycle problems carry their members in `cycle` instead.
    pub reference: Option<String>,
    /// Cycle members (qualified `service:workflow`) for `ProblemKind::Cycle`.
    pub cycle: Option<Vec<String>>,
    pub message: String,
}

impl WorkspaceProblem {
    /// Converts a single-service manifest problem into a workspace problem.
    pub fn from_manifest(service: impl Into<String>, problem: ManifestProblem) -> Self {
        Self {
            service: service.into(),
            workflow: problem.workflow,
            step: problem.step,
            kind: problem.kind,
            reference: problem.reference,
            cycle: problem.cycle,
            message: problem.message,
        }
    }
}

pub(super) fn validate(workspace: &Workspace) -> Vec<WorkspaceProblem> {
    validate_context(&ValidationContext {
        workspace,
        overlay: None,
    })
}

pub(super) fn validate_candidate(
    workspace: &Workspace,
    service: &str,
    workflow_name: &str,
    workflow: &Workflow,
) -> Vec<WorkspaceProblem> {
    if workspace.service(service).is_none() {
        return vec![WorkspaceProblem {
            service: service.to_owned(),
            workflow: Some(workflow_name.to_owned()),
            step: None,
            kind: ProblemKind::Reference,
            reference: None,
            cycle: None,
            message: format!("unknown service \"{service}\""),
        }];
    }
    validate_context(&ValidationContext {
        workspace,
        overlay: Some(Overlay {
            service,
            name: workflow_name,
            workflow,
        }),
    })
}

/// A candidate workflow that replaces (or adds) one workflow of a service
/// without touching the loaded workspace.
struct Overlay<'a> {
    service: &'a str,
    name: &'a str,
    workflow: &'a Workflow,
}

struct ValidationContext<'a> {
    workspace: &'a Workspace,
    overlay: Option<Overlay<'a>>,
}

impl<'a> ValidationContext<'a> {
    fn is_overlay(&self, service: &Service, name: &str) -> bool {
        self.overlay
            .as_ref()
            .is_some_and(|overlay| overlay.service == service.name() && overlay.name == name)
    }

    fn workflow(&self, service: &'a Service, name: &str) -> Option<&'a Workflow> {
        if let Some(overlay) = &self.overlay {
            if overlay.service == service.name() && overlay.name == name {
                return Some(overlay.workflow);
            }
        }
        service.project().workflow(name)
    }

    /// The workflows of `service` in name order, with the overlay substituted
    /// for its on-disk definition.
    fn workflows(&self, service: &'a Service) -> BTreeMap<&'a str, &'a Workflow> {
        let mut workflows = service
            .project()
            .workflows()
            .filter(|(name, _)| !self.is_overlay(service, name))
            .collect::<BTreeMap<_, _>>();
        if let Some(overlay) = &self.overlay {
            if overlay.service == service.name() {
                workflows.insert(overlay.name, overlay.workflow);
            }
        }
        workflows
    }
}

fn validate_context<'a>(context: &ValidationContext<'a>) -> Vec<WorkspaceProblem> {
    let mut problems = Vec::new();
    let workspace: &'a Workspace = context.workspace;
    for service in workspace.services() {
        check_service(service, context, &mut problems);
    }
    detect_cycles(context, &mut problems);
    problems
}

/// Resolves references from one service of the workspace to their target
/// service and target definition.
struct WorkspaceResolver<'a> {
    context: &'a ValidationContext<'a>,
    current: &'a str,
}

impl TargetResolver for WorkspaceResolver<'_> {
    fn resolve(
        &self,
        kind: TargetKind,
        reference: &str,
    ) -> Result<Option<&BTreeMap<String, InputDef>>, ResolveError> {
        resolve_target(self.context, self.current, reference, kind).map(Some)
    }
}

fn check_service<'a>(
    service: &'a Service,
    context: &ValidationContext<'a>,
    problems: &mut Vec<WorkspaceProblem>,
) {
    let name = service.name();
    let resolver = WorkspaceResolver {
        context,
        current: name,
    };
    for (workflow_name, workflow) in context.workflows(service) {
        for failure in validate_workflow(workflow_name, workflow, &resolver) {
            problems.push(WorkspaceProblem {
                service: name.to_owned(),
                workflow: Some(workflow_name.to_owned()),
                step: failure.step,
                kind: failure.error.kind(),
                reference: failure.reference,
                cycle: None,
                message: failure.error.to_string(),
            });
        }
    }
}

/// Resolves `reference` from `current` and returns the target's declared
/// inputs.
fn resolve_target<'a>(
    context: &ValidationContext<'a>,
    current: &str,
    reference: &str,
    kind: TargetKind,
) -> Result<&'a BTreeMap<String, InputDef>, ResolveError> {
    let workspace: &'a Workspace = context.workspace;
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
        TargetKind::Workflow => context
            .workflow(service, local)
            .map(|workflow| &workflow.inputs)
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

fn detect_cycles<'a>(context: &ValidationContext<'a>, problems: &mut Vec<WorkspaceProblem>) {
    let mut done: HashSet<(&'a str, &'a str)> = HashSet::new();
    let mut stack: Vec<Node<'a>> = Vec::new();
    let workspace: &'a Workspace = context.workspace;
    for service in workspace.services() {
        let workflows = context.workflows(service);
        for (workflow_name, workflow) in workflows {
            visit(
                &(service.name(), workflow_name, workflow),
                context,
                &mut done,
                &mut stack,
                problems,
            );
        }
    }
}

fn visit<'a>(
    node: &Node<'a>,
    context: &ValidationContext<'a>,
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
        let message = format!("workflow cycle detected: {}", cycle.join(" -> "));
        problems.push(WorkspaceProblem {
            service: node.0.to_owned(),
            workflow: Some(node.1.to_owned()),
            step: None,
            kind: ProblemKind::Cycle,
            reference: None,
            cycle: Some(cycle),
            message,
        });
        return;
    }
    if done.contains(&key) {
        return;
    }
    stack.push((node.0, node.1, node.2));
    for dependency in node.2.referenced_workflows() {
        let workspace: &'a Workspace = context.workspace;
        let Ok((target, name)) = workspace.resolve_service(node.0, dependency) else {
            continue;
        };
        let Some(workflow) = context.workflow(target, name) else {
            continue;
        };
        visit(
            &(target.name(), name, workflow),
            context,
            done,
            stack,
            problems,
        );
    }
    stack.pop();
    done.insert(key);
}
