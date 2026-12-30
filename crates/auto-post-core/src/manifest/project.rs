//! A validated collection of requests, workflows and initial globals.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::model::{RequestDef, Workflow};
use super::validation::{validate, validate_with_external_refs, ValidationError};

/// Immutable, validated manifest set. Can only be built through
/// [`Project::from_parts`] (or the loader), so every instance is consistent.
#[derive(Debug, Clone)]
pub struct Project {
    requests: BTreeMap<String, RequestDef>,
    workflows: BTreeMap<String, Workflow>,
    globals: Map<String, Value>,
}

impl Project {
    /// Builds a project, validating cross references and workflow cycles.
    pub fn from_parts(
        requests: BTreeMap<String, RequestDef>,
        workflows: BTreeMap<String, Workflow>,
        globals: Map<String, Value>,
    ) -> Result<Self, ValidationError> {
        validate(&requests, &workflows)?;
        Ok(Self {
            requests,
            workflows,
            globals,
        })
    }

    /// Builds a project whose workflows may reference other services as
    /// `service:name`; only local references are validated here, the workspace
    /// layer resolves the rest.
    pub fn from_parts_with_external_refs(
        requests: BTreeMap<String, RequestDef>,
        workflows: BTreeMap<String, Workflow>,
        globals: Map<String, Value>,
    ) -> Result<Self, ValidationError> {
        validate_with_external_refs(&requests, &workflows)?;
        Ok(Self {
            requests,
            workflows,
            globals,
        })
    }

    pub fn request(&self, name: &str) -> Option<&RequestDef> {
        self.requests.get(name)
    }

    pub fn workflow(&self, name: &str) -> Option<&Workflow> {
        self.workflows.get(name)
    }

    pub fn request_names(&self) -> impl Iterator<Item = &str> {
        self.requests.keys().map(String::as_str)
    }

    pub fn workflow_names(&self) -> impl Iterator<Item = &str> {
        self.workflows.keys().map(String::as_str)
    }

    /// Name and definition of every workflow, in name order.
    pub fn workflows(&self) -> impl Iterator<Item = (&str, &Workflow)> {
        self.workflows
            .iter()
            .map(|(name, workflow)| (name.as_str(), workflow))
    }

    /// A copy of the globals declared in `globals.json`, to seed a run.
    pub fn initial_globals(&self) -> Map<String, Value> {
        self.globals.clone()
    }
}
