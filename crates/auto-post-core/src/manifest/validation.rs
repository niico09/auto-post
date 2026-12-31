//! Cross-reference validation of requests and workflows.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;
use thiserror::Error;

use super::model::{InputDef, RequestDef, Step, StepTarget, Workflow};

/// A cross-service reference error, shared by workspace validation and the
/// runner so both report the same wording.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ReferenceError {
    #[error("unknown service \"{service}\" in reference \"{reference}\"")]
    UnknownService { service: String, reference: String },
    #[error("service \"{service}\" is disabled (reference \"{reference}\")")]
    DisabledService { service: String, reference: String },
    #[error("unknown request \"{name}\" in service \"{service}\"")]
    UnknownServiceRequest { service: String, name: String },
    #[error("unknown workflow \"{name}\" in service \"{service}\"")]
    UnknownServiceWorkflow { service: String, name: String },
}

/// Structured category of a validation problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProblemKind {
    Reference,
    Binding,
    Duplicate,
    Cycle,
}

impl ProblemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProblemKind::Reference => "reference",
            ProblemKind::Binding => "binding",
            ProblemKind::Duplicate => "duplicate",
            ProblemKind::Cycle => "cycle",
        }
    }
}

/// A manifest inconsistency, always naming the offending workflow/step.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ValidationError {
    #[error("workflow `{workflow}`, step `{step}`: unknown request `{request}`")]
    UnknownRequest {
        workflow: String,
        step: String,
        request: String,
    },
    #[error("workflow `{workflow}`, step `{step}`: unknown workflow `{target}`")]
    UnknownWorkflow {
        workflow: String,
        step: String,
        target: String,
    },
    #[error("workflow `{workflow}`: duplicate step id `{step}`")]
    DuplicateStepId { workflow: String, step: String },
    #[error(
        "workflow `{workflow}`, step `{step}`: missing required input `{input}` of `{target}`"
    )]
    MissingInputBinding {
        workflow: String,
        step: String,
        target: String,
        input: String,
    },
    #[error("workflow `{workflow}`, step `{step}`: `{target}` declares no input `{input}`")]
    UnknownInputBinding {
        workflow: String,
        step: String,
        target: String,
        input: String,
    },
    #[error(
        "workflow `{workflow}`, step `{step}`: recovery workflow `{target}` has required input `{input}` but recovery runs without inputs"
    )]
    RecoveryNeedsInput {
        workflow: String,
        step: String,
        target: String,
        input: String,
    },
    #[error("workflow cycle detected: {}", .cycle.join(" -> "))]
    WorkflowCycle { cycle: Vec<String> },
    #[error(transparent)]
    Reference(#[from] ReferenceError),
}

impl ValidationError {
    pub fn kind(&self) -> ProblemKind {
        match self {
            ValidationError::UnknownRequest { .. }
            | ValidationError::UnknownWorkflow { .. }
            | ValidationError::Reference(_) => ProblemKind::Reference,
            ValidationError::MissingInputBinding { .. }
            | ValidationError::UnknownInputBinding { .. }
            | ValidationError::RecoveryNeedsInput { .. } => ProblemKind::Binding,
            ValidationError::DuplicateStepId { .. } => ProblemKind::Duplicate,
            ValidationError::WorkflowCycle { .. } => ProblemKind::Cycle,
        }
    }
}

/// One manifest validation failure, with the workflow and step that produced
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestProblem {
    pub workflow: Option<String>,
    pub step: Option<String>,
    pub kind: ProblemKind,
    /// Step/recovery reference that produced the problem, when it has one.
    /// Cycle problems carry their members in `cycle` instead.
    pub reference: Option<String>,
    /// Cycle members (unqualified workflow names) for `ProblemKind::Cycle`.
    pub cycle: Option<Vec<String>>,
    pub message: String,
}

/// Collects every validation failure of `requests`/`workflows`. With
/// `external_refs` qualified `service:name` references are left to the
/// workspace layer; otherwise local references and workflow cycles are
/// checked.
pub fn validate_parts(
    requests: &BTreeMap<String, RequestDef>,
    workflows: &BTreeMap<String, Workflow>,
    external_refs: bool,
) -> Vec<ManifestProblem> {
    let scope = if external_refs {
        Scope::Workspace
    } else {
        Scope::Local
    };
    let mut problems: Vec<ManifestProblem> = collect_failures(requests, workflows, scope)
        .into_iter()
        .map(|failure| ManifestProblem {
            workflow: Some(failure.workflow),
            step: failure.step,
            kind: failure.error.kind(),
            reference: failure.reference,
            cycle: None,
            message: failure.error.to_string(),
        })
        .collect();
    if scope == Scope::Local {
        if let Err(error) = detect_cycles(workflows) {
            let (workflow, cycle) = match &error {
                ValidationError::WorkflowCycle { cycle } => {
                    (cycle.first().cloned(), Some(cycle.clone()))
                }
                _ => (None, None),
            };
            problems.push(ManifestProblem {
                workflow,
                step: None,
                kind: ProblemKind::Cycle,
                reference: None,
                cycle,
                message: error.to_string(),
            });
        }
    }
    problems
}

/// One workflow failure with its owner, shared by [`validate_parts`] and
/// [`validate_with`] so both walk the manifest exactly the same way.
struct WorkflowFailure {
    workflow: String,
    step: Option<String>,
    reference: Option<String>,
    error: ValidationError,
}

fn collect_failures(
    requests: &BTreeMap<String, RequestDef>,
    workflows: &BTreeMap<String, Workflow>,
    scope: Scope,
) -> Vec<WorkflowFailure> {
    let resolver = LocalResolver {
        requests,
        workflows,
        scope,
    };
    let mut failures = Vec::new();
    for (name, workflow) in workflows {
        for failure in validate_workflow(name, workflow, &resolver) {
            failures.push(WorkflowFailure {
                workflow: name.clone(),
                step: failure.step,
                reference: failure.reference,
                error: failure.error,
            });
        }
    }
    failures
}

pub(super) fn validate(
    requests: &BTreeMap<String, RequestDef>,
    workflows: &BTreeMap<String, Workflow>,
) -> Result<(), ValidationError> {
    validate_with(requests, workflows, Scope::Local)
}

/// Like [`validate`], but `service:name` references are left to the workspace
/// layer: only local references are checked here, and cycle detection is owned
/// by the workspace call graph validator.
pub(super) fn validate_with_external_refs(
    requests: &BTreeMap<String, RequestDef>,
    workflows: &BTreeMap<String, Workflow>,
) -> Result<(), ValidationError> {
    validate_with(requests, workflows, Scope::Workspace)
}

/// How local validation treats qualified (`service:name`) references.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Single project: every reference must resolve locally.
    Local,
    /// Workspace project: qualified references belong to the workspace layer.
    Workspace,
}

/// Splits a `service:name` reference at its first `:`; `None` for a local name.
pub(crate) fn split_qualified(reference: &str) -> Option<(&str, &str)> {
    reference.split_once(':')
}

/// Whether a step reference names a request or a workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetKind {
    Request,
    Workflow,
}

/// Why a reference could not be resolved while validating a workflow.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ResolveError {
    UnknownRequest(String),
    UnknownWorkflow(String),
    Reference(ReferenceError),
}

impl From<ReferenceError> for ResolveError {
    fn from(error: ReferenceError) -> Self {
        Self::Reference(error)
    }
}

/// Resolves step references during validation; implemented by the local
/// project validator and by the workspace cross-service validator.
pub(crate) trait TargetResolver {
    /// Declared inputs of the target, or `None` when the reference is external
    /// and left to the workspace layer.
    fn resolve(
        &self,
        kind: TargetKind,
        reference: &str,
    ) -> Result<Option<&BTreeMap<String, InputDef>>, ResolveError>;
}

/// One validation failure of a workflow, with the step and reference that
/// produced it.
pub(crate) struct Failure {
    pub step: Option<String>,
    pub reference: Option<String>,
    pub error: ValidationError,
}

/// Walks the steps of `workflow` once, resolving every step target and
/// recovery reference through `resolver`, and collects all failures in step
/// order.
pub(crate) fn validate_workflow(
    workflow_name: &str,
    workflow: &Workflow,
    resolver: &dyn TargetResolver,
) -> Vec<Failure> {
    let mut failures = Vec::new();
    let mut seen = HashSet::new();
    for step in &workflow.steps {
        if !seen.insert(step.id.as_str()) {
            failures.push(Failure {
                step: Some(step.id.clone()),
                reference: None,
                error: ValidationError::DuplicateStepId {
                    workflow: workflow_name.to_owned(),
                    step: step.id.clone(),
                },
            });
            continue;
        }
        let (kind, reference) = match &step.target {
            StepTarget::Request(reference) => (TargetKind::Request, reference.as_str()),
            StepTarget::Workflow(reference) => (TargetKind::Workflow, reference.as_str()),
        };
        check_target(
            workflow_name,
            step,
            resolver,
            kind,
            reference,
            &mut failures,
        );
        for policy in step.on_status.values() {
            check_recovery_target(workflow_name, step, resolver, &policy.run, &mut failures);
        }
    }
    failures
}

fn check_target(
    workflow_name: &str,
    step: &Step,
    resolver: &dyn TargetResolver,
    kind: TargetKind,
    reference: &str,
    failures: &mut Vec<Failure>,
) {
    match resolver.resolve(kind, reference) {
        Ok(Some(declared)) => {
            if let Err(error) =
                check_bindings(workflow_name, &step.id, reference, declared, &step.with)
            {
                failures.push(Failure {
                    step: Some(step.id.clone()),
                    reference: Some(reference.to_owned()),
                    error,
                });
            }
        }
        Ok(None) => {}
        Err(error) => failures.push(Failure {
            step: Some(step.id.clone()),
            reference: Some(reference.to_owned()),
            error: resolve_error(error, workflow_name, &step.id),
        }),
    }
}

fn check_recovery_target(
    workflow_name: &str,
    step: &Step,
    resolver: &dyn TargetResolver,
    target: &str,
    failures: &mut Vec<Failure>,
) {
    match resolver.resolve(TargetKind::Workflow, target) {
        Ok(Some(declared)) => {
            if let Some((input, _)) = declared.iter().find(|(_, def)| def.is_required()) {
                failures.push(Failure {
                    step: Some(step.id.clone()),
                    reference: Some(target.to_owned()),
                    error: ValidationError::RecoveryNeedsInput {
                        workflow: workflow_name.to_owned(),
                        step: step.id.clone(),
                        target: target.to_owned(),
                        input: input.clone(),
                    },
                });
            }
        }
        Ok(None) => {}
        Err(error) => failures.push(Failure {
            step: Some(step.id.clone()),
            reference: Some(target.to_owned()),
            error: resolve_error(error, workflow_name, &step.id),
        }),
    }
}

fn resolve_error(error: ResolveError, workflow: &str, step: &str) -> ValidationError {
    match error {
        ResolveError::UnknownRequest(request) => ValidationError::UnknownRequest {
            workflow: workflow.to_owned(),
            step: step.to_owned(),
            request,
        },
        ResolveError::UnknownWorkflow(target) => ValidationError::UnknownWorkflow {
            workflow: workflow.to_owned(),
            step: step.to_owned(),
            target,
        },
        ResolveError::Reference(error) => ValidationError::Reference(error),
    }
}

fn validate_with(
    requests: &BTreeMap<String, RequestDef>,
    workflows: &BTreeMap<String, Workflow>,
    scope: Scope,
) -> Result<(), ValidationError> {
    if let Some(failure) = collect_failures(requests, workflows, scope)
        .into_iter()
        .next()
    {
        return Err(failure.error);
    }
    if scope == Scope::Local {
        detect_cycles(workflows)?;
    }
    Ok(())
}

struct LocalResolver<'a> {
    requests: &'a BTreeMap<String, RequestDef>,
    workflows: &'a BTreeMap<String, Workflow>,
    scope: Scope,
}

impl TargetResolver for LocalResolver<'_> {
    fn resolve(
        &self,
        kind: TargetKind,
        reference: &str,
    ) -> Result<Option<&BTreeMap<String, InputDef>>, ResolveError> {
        if self.scope == Scope::Workspace && split_qualified(reference).is_some() {
            return Ok(None);
        }
        match kind {
            TargetKind::Request => self
                .requests
                .get(reference)
                .map(|def| Some(&def.inputs))
                .ok_or_else(|| ResolveError::UnknownRequest(reference.to_owned())),
            TargetKind::Workflow => self
                .workflows
                .get(reference)
                .map(|workflow| Some(&workflow.inputs))
                .ok_or_else(|| ResolveError::UnknownWorkflow(reference.to_owned())),
        }
    }
}

/// Checks `with` bindings against the target's declared inputs.
fn check_bindings(
    workflow: &str,
    step: &str,
    target: &str,
    declared: &BTreeMap<String, InputDef>,
    with: &BTreeMap<String, Value>,
) -> Result<(), ValidationError> {
    if let Some(input) = with.keys().find(|key| !declared.contains_key(*key)) {
        return Err(ValidationError::UnknownInputBinding {
            workflow: workflow.to_owned(),
            step: step.to_owned(),
            target: target.to_owned(),
            input: input.clone(),
        });
    }
    let missing = declared
        .iter()
        .find(|(key, def)| def.is_required() && !with.contains_key(*key));
    match missing {
        Some((input, _)) => Err(ValidationError::MissingInputBinding {
            workflow: workflow.to_owned(),
            step: step.to_owned(),
            target: target.to_owned(),
            input: input.clone(),
        }),
        None => Ok(()),
    }
}

fn detect_cycles(workflows: &BTreeMap<String, Workflow>) -> Result<(), ValidationError> {
    let mut done = HashSet::new();
    let mut stack = Vec::new();
    for name in workflows.keys() {
        visit(name, workflows, &mut done, &mut stack)?;
    }
    Ok(())
}

fn visit<'a>(
    name: &'a str,
    workflows: &'a BTreeMap<String, Workflow>,
    done: &mut HashSet<&'a str>,
    stack: &mut Vec<&'a str>,
) -> Result<(), ValidationError> {
    if let Some(position) = stack.iter().position(|visiting| *visiting == name) {
        let mut cycle: Vec<String> = stack[position..].iter().map(|n| (*n).to_owned()).collect();
        cycle.push(name.to_owned());
        return Err(ValidationError::WorkflowCycle { cycle });
    }
    if done.contains(name) {
        return Ok(());
    }
    stack.push(name);
    if let Some(workflow) = workflows.get(name) {
        for dependency in workflow.referenced_workflows() {
            visit(dependency, workflows, done, stack)?;
        }
    }
    stack.pop();
    done.insert(name);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Project;
    use serde_json::{json, Map};

    fn project(requests: Value, workflows: Value) -> Result<Project, ValidationError> {
        Project::from_parts(
            serde_json::from_value(requests).unwrap(),
            serde_json::from_value(workflows).unwrap(),
            Map::new(),
        )
    }

    fn requests() -> Value {
        json!({
            "echo": {"method": "POST", "url": "http://x/echo", "inputs": {"v": {}, "opt": {"default": 1}}},
            "ping": {"method": "GET", "url": "http://x/ping"}
        })
    }

    #[test]
    fn accepts_valid_project() {
        let workflows = json!({
            "main": {"steps": [
                {"id": "a", "request": "echo", "with": {"v": "1"}},
                {"id": "b", "request": "ping"}
            ]}
        });
        assert!(project(requests(), workflows).is_ok());
    }

    #[test]
    fn rejects_unknown_request() {
        let workflows = json!({"main": {"steps": [{"id": "a", "request": "nope"}]}});
        assert_eq!(
            project(requests(), workflows).unwrap_err(),
            ValidationError::UnknownRequest {
                workflow: "main".into(),
                step: "a".into(),
                request: "nope".into()
            }
        );
    }

    #[test]
    fn rejects_unknown_workflow_reference_and_recovery_target() {
        let call = json!({"main": {"steps": [{"id": "a", "workflow": "ghost"}]}});
        assert!(matches!(
            project(requests(), call).unwrap_err(),
            ValidationError::UnknownWorkflow { target, .. } if target == "ghost"
        ));
        let recovery = json!({"main": {"steps": [
            {"id": "a", "request": "ping", "on_status": {"401": {"run": "ghost"}}}
        ]}});
        assert!(matches!(
            project(requests(), recovery).unwrap_err(),
            ValidationError::UnknownWorkflow { target, .. } if target == "ghost"
        ));
    }

    #[test]
    fn rejects_duplicate_step_ids() {
        let workflows = json!({"main": {"steps": [
            {"id": "a", "request": "ping"}, {"id": "a", "request": "ping"}
        ]}});
        assert_eq!(
            project(requests(), workflows).unwrap_err(),
            ValidationError::DuplicateStepId {
                workflow: "main".into(),
                step: "a".into()
            }
        );
    }

    #[test]
    fn rejects_missing_and_unknown_bindings() {
        let missing = json!({"main": {"steps": [{"id": "a", "request": "echo"}]}});
        assert!(matches!(
            project(requests(), missing).unwrap_err(),
            ValidationError::MissingInputBinding { input, .. } if input == "v"
        ));
        let unknown = json!({"main": {"steps": [
            {"id": "a", "request": "echo", "with": {"v": 1, "zzz": 2}}
        ]}});
        assert!(matches!(
            project(requests(), unknown).unwrap_err(),
            ValidationError::UnknownInputBinding { input, .. } if input == "zzz"
        ));
    }

    #[test]
    fn nested_workflow_bindings_are_checked_against_its_inputs() {
        let workflows = json!({
            "child": {"inputs": {"who": {}}, "steps": [{"id": "p", "request": "ping"}]},
            "main": {"steps": [{"id": "c", "workflow": "child"}]}
        });
        assert!(matches!(
            project(requests(), workflows).unwrap_err(),
            ValidationError::MissingInputBinding { target, input, .. }
                if target == "child" && input == "who"
        ));
    }

    #[test]
    fn detects_direct_and_indirect_cycles() {
        let direct = json!({"a": {"steps": [{"id": "s", "workflow": "a"}]}});
        assert_eq!(
            project(requests(), direct).unwrap_err(),
            ValidationError::WorkflowCycle {
                cycle: vec!["a".into(), "a".into()]
            }
        );
        let indirect = json!({
            "a": {"steps": [{"id": "s", "workflow": "b"}]},
            "b": {"steps": [{"id": "s", "request": "ping", "on_status": {"401": {"run": "a"}}}]}
        });
        assert_eq!(
            project(requests(), indirect).unwrap_err(),
            ValidationError::WorkflowCycle {
                cycle: vec!["a".into(), "b".into(), "a".into()]
            }
        );
    }

    #[test]
    fn recovery_workflow_may_not_require_inputs() {
        let workflows = json!({
            "login": {"inputs": {"user": {}}, "steps": [{"id": "s", "request": "ping"}]},
            "main": {"steps": [
                {"id": "a", "request": "ping", "on_status": {"401": {"run": "login"}}}
            ]}
        });
        assert!(matches!(
            project(requests(), workflows).unwrap_err(),
            ValidationError::RecoveryNeedsInput { input, .. } if input == "user"
        ));
    }

    #[test]
    fn single_project_mode_rejects_qualified_references() {
        let workflows = json!({"main": {"steps": [{"id": "a", "request": "auth:login"}]}});
        assert!(matches!(
            project(requests(), workflows).unwrap_err(),
            ValidationError::UnknownRequest { request, .. } if request == "auth:login"
        ));
    }

    #[test]
    fn external_refs_mode_skips_qualified_targets_but_checks_local_ones() {
        let qualified = json!({"main": {"steps": [
            {"id": "a", "request": "auth:login", "with": {"anything": 1}},
            {"id": "b", "workflow": "auth:refresh", "with": {"x": 1}},
            {"id": "c", "request": "ping", "on_status": {"401": {"run": "auth:refresh"}}}
        ]}});
        assert!(Project::from_parts_with_external_refs(
            serde_json::from_value(requests()).unwrap(),
            serde_json::from_value(qualified).unwrap(),
            Map::new(),
        )
        .is_ok());

        let local_unknown = json!({"main": {"steps": [{"id": "a", "request": "nope"}]}});
        assert!(matches!(
            Project::from_parts_with_external_refs(
                serde_json::from_value(requests()).unwrap(),
                serde_json::from_value(local_unknown).unwrap(),
                Map::new(),
            )
            .unwrap_err(),
            ValidationError::UnknownRequest { .. }
        ));
    }

    #[test]
    fn step_shape_is_enforced_at_deserialization() {
        for step in [
            json!({"id": "a"}),
            json!({"id": "a", "request": "x", "workflow": "y"}),
            json!({"id": "a", "workflow": "y", "extract": {"t": {"from": "status"}}}),
        ] {
            assert!(serde_json::from_value::<crate::manifest::Step>(step).is_err());
        }
    }

    #[test]
    fn validate_parts_collects_every_failure_and_cycles_locally() {
        let workflows: BTreeMap<String, Workflow> = serde_json::from_value(json!({
            "a": {"steps": [
                {"id": "dup", "request": "nope"},
                {"id": "dup", "request": "echo", "with": {"v": "1"}},
                {"id": "bind", "request": "echo", "with": {"v": "1", "zzz": 2}},
                {"id": "miss", "request": "echo"}
            ]},
            "b": {"steps": [{"id": "loop", "workflow": "c"}]},
            "c": {"steps": [{"id": "loop", "workflow": "b"}]}
        }))
        .unwrap();
        let requests = serde_json::from_value(requests()).unwrap();
        assert_eq!(
            validate_parts(&requests, &workflows, false),
            vec![
                ManifestProblem {
                    workflow: Some("a".into()),
                    step: Some("dup".into()),
                    kind: ProblemKind::Reference,
                    cycle: None,
                    reference: Some("nope".into()),
                    message: "workflow `a`, step `dup`: unknown request `nope`".into(),
                },
                ManifestProblem {
                    workflow: Some("a".into()),
                    step: Some("dup".into()),
                    kind: ProblemKind::Duplicate,
                    cycle: None,
                    reference: None,
                    message: "workflow `a`: duplicate step id `dup`".into(),
                },
                ManifestProblem {
                    workflow: Some("a".into()),
                    step: Some("bind".into()),
                    kind: ProblemKind::Binding,
                    cycle: None,
                    reference: Some("echo".into()),
                    message: "workflow `a`, step `bind`: `echo` declares no input `zzz`".into(),
                },
                ManifestProblem {
                    workflow: Some("a".into()),
                    step: Some("miss".into()),
                    kind: ProblemKind::Binding,
                    cycle: None,
                    reference: Some("echo".into()),
                    message: "workflow `a`, step `miss`: missing required input `v` of `echo`"
                        .into(),
                },
                ManifestProblem {
                    workflow: Some("b".into()),
                    step: None,
                    kind: ProblemKind::Cycle,
                    cycle: Some(vec!["b".into(), "c".into(), "b".into()]),
                    reference: None,
                    message: "workflow cycle detected: b -> c -> b".into(),
                },
            ]
        );
    }

    #[test]
    fn validate_parts_external_refs_skips_qualified_targets_and_cycles_only() {
        let requests: BTreeMap<String, RequestDef> = serde_json::from_value(requests()).unwrap();
        let workflows: BTreeMap<String, Workflow> = serde_json::from_value(json!({
            "main": {"steps": [
                {"id": "q", "request": "auth:login", "with": {"anything": 1}},
                {"id": "local_bad", "request": "echo", "with": {"v": 1, "zzz": 2}},
                {"id": "loop", "workflow": "main"}
            ]}
        }))
        .unwrap();

        assert_eq!(
            validate_parts(&requests, &workflows, true),
            vec![ManifestProblem {
                workflow: Some("main".into()),
                step: Some("local_bad".into()),
                kind: ProblemKind::Binding,
                cycle: None,
                reference: Some("echo".into()),
                message: "workflow `main`, step `local_bad`: `echo` declares no input `zzz`".into(),
            }]
        );

        assert_eq!(
            validate_parts(&requests, &workflows, false),
            vec![
                ManifestProblem {
                    workflow: Some("main".into()),
                    step: Some("q".into()),
                    kind: ProblemKind::Reference,
                    cycle: None,
                    reference: Some("auth:login".into()),
                    message: "workflow `main`, step `q`: unknown request `auth:login`".into(),
                },
                ManifestProblem {
                    workflow: Some("main".into()),
                    step: Some("local_bad".into()),
                    kind: ProblemKind::Binding,
                    cycle: None,
                    reference: Some("echo".into()),
                    message: "workflow `main`, step `local_bad`: `echo` declares no input `zzz`"
                        .into(),
                },
                ManifestProblem {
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
    fn validate_parts_is_empty_for_a_clean_manifest() {
        let requests: BTreeMap<String, RequestDef> = serde_json::from_value(requests()).unwrap();
        let workflows: BTreeMap<String, Workflow> = serde_json::from_value(json!({
            "main": {"steps": [
                {"id": "a", "request": "echo", "with": {"v": "1"}},
                {"id": "b", "request": "ping"}
            ]}
        }))
        .unwrap();
        assert!(validate_parts(&requests, &workflows, false).is_empty());
        assert!(validate_parts(&requests, &workflows, true).is_empty());
    }
}
