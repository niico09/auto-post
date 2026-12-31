//! Manifest model, loading and validation.

mod loader;
mod model;
mod project;
mod validation;

pub use loader::{load_project, load_project_with_external_refs, ManifestError};
pub use model::{
    ExtractSource, Extractor, HttpMethod, InputDef, RecoveryAction, RecoveryPolicy, RequestDef,
    Step, StepShapeError, StepTarget, Workflow,
};
pub use project::Project;
pub(crate) use validation::{
    split_qualified, validate_workflow, ResolveError, TargetKind, TargetResolver,
};
pub use validation::{
    validate_parts, ManifestProblem, ProblemKind, ReferenceError, ValidationError,
};
