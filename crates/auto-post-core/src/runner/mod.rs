//! Workflow execution.
//!
//! Each workflow run owns its `inputs`, `locals` and `steps` scopes (isolated
//! from other runs, including nested ones); `globals` are shared and mutable
//! across the whole execution.

mod error;
mod recovery;
mod request;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use serde_json::{Map, Value};

use crate::extract::extract;
use crate::http::{HttpClient, HttpResponse};
use crate::manifest::{
    split_qualified, Extractor, Project, ReferenceError, RequestDef, Step, StepTarget, Workflow,
};
use crate::template::{resolve_map, Scopes};
use crate::workspace::Workspace;

pub use error::RunError;
use recovery::RecoveryTracker;
use request::{bind_inputs, build_request};

type JsonMap = Map<String, Value>;
type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Where a run starts: a single project or a workspace entry service.
#[derive(Clone, Copy)]
enum Source<'a> {
    Project(&'a Project),
    Workspace {
        workspace: &'a Workspace,
        entry: &'a str,
    },
}

/// Reference resolution context of the workflow currently running. In
/// workspace mode the current service is always known, so no `Option` is
/// threaded through every call.
#[derive(Clone, Copy)]
enum Resolver<'a> {
    Project(&'a Project),
    Workspace {
        workspace: &'a Workspace,
        current: &'a str,
    },
}

impl<'a> Resolver<'a> {
    /// Resolves a workflow reference, returning the resolver for the callee's
    /// body, the qualified reference used in error context and the workflow.
    fn find_workflow(
        self,
        reference: &str,
    ) -> Result<(Resolver<'a>, String, &'a Workflow), RunError> {
        match self {
            Resolver::Project(project) => {
                let workflow = project
                    .workflow(reference)
                    .ok_or_else(|| RunError::UnknownWorkflow(reference.to_owned()))?;
                Ok((self, reference.to_owned(), workflow))
            }
            Resolver::Workspace { workspace, current } => {
                let (target, name) = workspace.resolve_service(current, reference)?;
                let qualified = qualified_reference(current, reference);
                let workflow = target.project().workflow(name).ok_or_else(|| {
                    ReferenceError::UnknownServiceWorkflow {
                        service: target.name().to_owned(),
                        name: name.to_owned(),
                    }
                })?;
                let callee = Resolver::Workspace {
                    workspace,
                    current: target.name(),
                };
                Ok((callee, qualified, workflow))
            }
        }
    }

    fn find_request(self, reference: &str) -> Result<(String, &'a RequestDef), RunError> {
        match self {
            Resolver::Project(project) => {
                let def = project
                    .request(reference)
                    .ok_or_else(|| RunError::UnknownRequest(reference.to_owned()))?;
                Ok((reference.to_owned(), def))
            }
            Resolver::Workspace { workspace, current } => {
                let (target, name) = workspace.resolve_service(current, reference)?;
                let qualified = qualified_reference(current, reference);
                let def = target.project().request(name).ok_or_else(|| {
                    ReferenceError::UnknownServiceRequest {
                        service: target.name().to_owned(),
                        name: name.to_owned(),
                    }
                })?;
                Ok((qualified, def))
            }
        }
    }

    /// The reference as reported in error context: qualified with the current
    /// service in workspace mode, unchanged in a single project.
    fn qualify(self, reference: &str) -> String {
        match self {
            Resolver::Project(_) => reference.to_owned(),
            Resolver::Workspace { current, .. } => qualified_reference(current, reference),
        }
    }
}

/// `reference` qualified with `current` when it is unqualified; a reference
/// that already names a service stays as written.
fn qualified_reference(current: &str, reference: &str) -> String {
    match split_qualified(reference) {
        Some(_) => reference.to_owned(),
        None => format!("{current}:{reference}"),
    }
}

/// Executes workflows through an injected [`HttpClient`].
pub struct Runner<'a> {
    source: Source<'a>,
    http: &'a dyn HttpClient,
}

/// State private to one workflow run.
struct WorkflowRun {
    inputs: JsonMap,
    locals: JsonMap,
    steps: JsonMap,
}

impl WorkflowRun {
    fn scopes<'s>(&'s self, globals: &'s JsonMap) -> Scopes<'s> {
        Scopes::new()
            .with("globals", globals)
            .with("locals", &self.locals)
            .with("steps", &self.steps)
            .with("inputs", &self.inputs)
    }
}

impl<'a> Runner<'a> {
    pub fn new(project: &'a Project, http: &'a dyn HttpClient) -> Self {
        Self {
            source: Source::Project(project),
            http,
        }
    }

    /// Runs within a workspace, starting in `service`; bare names stay in the
    /// service that owns the running workflow, `service:name` crosses services.
    pub fn new_workspace(
        workspace: &'a Workspace,
        service: &'a str,
        http: &'a dyn HttpClient,
    ) -> Self {
        Self {
            source: Source::Workspace {
                workspace,
                entry: service,
            },
            http,
        }
    }

    /// Runs `workflow` with the given inputs. `globals` are read and may be
    /// updated by `set_global` steps; the workflow's declared outputs are
    /// returned.
    pub async fn run(
        &self,
        workflow: &str,
        inputs: JsonMap,
        globals: &mut JsonMap,
    ) -> Result<JsonMap, RunError> {
        let resolver = self.entry_resolver(workflow)?;
        let mut active = Vec::new();
        self.run_workflow(resolver, workflow, inputs, globals, &mut active)
            .await
    }

    /// Sends a single request definition with its declared inputs, without
    /// running a workflow. Useful for interactive "send request" surfaces
    /// (the request editor). Any HTTP status is returned as a response; only
    /// validation and transport failures are errors.
    pub async fn send_request(
        &self,
        reference: &str,
        inputs: JsonMap,
    ) -> Result<HttpResponse, RunError> {
        let resolver = self.entry_resolver(reference)?;
        let (qualified, def) = resolver.find_request(reference)?;
        send_request(&qualified, def, inputs, self.http).await
    }

    /// Resolves the entry service of a workspace once, before any workflow
    /// or single request runs.
    fn entry_resolver(&self, reference: &str) -> Result<Resolver<'a>, RunError> {
        match self.source {
            Source::Project(project) => Ok(Resolver::Project(project)),
            Source::Workspace { workspace, entry } => {
                let service = workspace.enabled_service(entry, reference)?;
                Ok(Resolver::Workspace {
                    workspace,
                    current: service.name(),
                })
            }
        }
    }

    fn run_workflow<'s>(
        &'s self,
        resolver: Resolver<'s>,
        reference: &'s str,
        provided: JsonMap,
        globals: &'s mut JsonMap,
        active: &'s mut Vec<String>,
    ) -> BoxFuture<'s, Result<JsonMap, RunError>> {
        Box::pin(async move {
            let (callee, qualified, workflow) = resolver.find_workflow(reference)?;
            if let Some(position) = active.iter().position(|entry| *entry == qualified) {
                let mut cycle = active[position..].to_vec();
                cycle.push(qualified);
                return Err(RunError::WorkflowCycle { cycle });
            }
            let inputs = bind_inputs(&qualified, &workflow.inputs, provided)?;
            let locals = resolve_map(
                &workflow.locals,
                &Scopes::new()
                    .with("globals", globals)
                    .with("inputs", &inputs),
            )?;
            let mut run = WorkflowRun {
                inputs,
                locals,
                steps: Map::new(),
            };
            active.push(qualified.clone());
            let mut steps_result: Result<(), RunError> = Ok(());
            for step in &workflow.steps {
                match self
                    .execute_step(callee, &mut run, step, globals, active)
                    .await
                {
                    Ok(()) => {}
                    Err(source) => {
                        steps_result = Err(RunError::InStep {
                            workflow: qualified.clone(),
                            step: step.id.clone(),
                            source: Box::new(source),
                        });
                        break;
                    }
                }
            }
            active.pop();
            steps_result?;
            Ok(resolve_map(&workflow.outputs, &run.scopes(globals))?)
        })
    }

    async fn execute_step<'s>(
        &'s self,
        resolver: Resolver<'s>,
        run: &'s mut WorkflowRun,
        step: &'s Step,
        globals: &'s mut JsonMap,
        active: &'s mut Vec<String>,
    ) -> Result<(), RunError> {
        let outputs = match &step.target {
            StepTarget::Request(reference) => {
                self.run_request_step(resolver, run, step, reference, globals, active)
                    .await?
            }
            StepTarget::Workflow(reference) => {
                let with = resolve_map(&step.with, &run.scopes(globals))?;
                self.run_workflow(resolver, reference, with, &mut *globals, &mut *active)
                    .await?
            }
        };
        run.steps.insert(step.id.clone(), Value::Object(outputs));
        let updates = resolve_map(&step.set_global, &run.scopes(globals))?;
        globals.extend(updates);
        Ok(())
    }

    async fn run_request_step<'s>(
        &'s self,
        resolver: Resolver<'s>,
        run: &'s WorkflowRun,
        step: &'s Step,
        reference: &'s str,
        globals: &'s mut JsonMap,
        active: &'s mut Vec<String>,
    ) -> Result<JsonMap, RunError> {
        let (qualified, def) = resolver.find_request(reference)?;
        let mut recovery = RecoveryTracker::default();
        loop {
            // Bindings are re-resolved on every attempt so a retry sees
            // globals changed by recovery.
            let with = resolve_map(&step.with, &run.scopes(globals))?;
            let inputs = bind_inputs(&qualified, &def.inputs, with)?;
            let response = self.http.send(build_request(def, &inputs)?).await?;
            let status = response.status();

            if let Some(policy) = step.on_status.get(&status) {
                recovery.register(&qualified, status, policy)?;
                let recovery_workflow = resolver.qualify(&policy.run);
                // `then: retry` is the only action: loop to re-run this step.
                self.run_workflow(
                    resolver,
                    &policy.run,
                    Map::new(),
                    &mut *globals,
                    &mut *active,
                )
                .await
                .map_err(|source| RunError::RecoveryFailed {
                    run: recovery_workflow,
                    status,
                    source: Box::new(source),
                })?;
                continue;
            }
            if !(200..300).contains(&status) {
                return Err(RunError::UnexpectedStatus {
                    request: qualified,
                    status,
                });
            }
            return extract_outputs(def, step, &response);
        }
    }
}

/// Sends one request definition directly with its declared inputs. Only the
/// request's `inputs` scope is visible, exactly like a request step; declared
/// defaults are applied and unknown inputs rejected. Any received HTTP status
/// is a successful result.
pub async fn send_request(
    owner: &str,
    def: &RequestDef,
    inputs: JsonMap,
    http: &dyn HttpClient,
) -> Result<HttpResponse, RunError> {
    let inputs = bind_inputs(owner, &def.inputs, inputs)?;
    let request = build_request(def, &inputs)?;
    Ok(http.send(request).await?)
}

/// Request-declared outputs, overridden by step-level `extract` entries.
fn extract_outputs(
    def: &RequestDef,
    step: &Step,
    response: &HttpResponse,
) -> Result<JsonMap, RunError> {
    let extractors: BTreeMap<&String, &Extractor> =
        def.outputs.iter().chain(step.extract.iter()).collect();
    let mut outputs = Map::new();
    for (name, extractor) in extractors {
        let value = extract(response, extractor).map_err(|source| RunError::Extract {
            output: name.clone(),
            source,
        })?;
        outputs.insert(name.clone(), value);
    }
    Ok(outputs)
}
