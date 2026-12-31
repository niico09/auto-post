//! Multi-service workspaces: `auto-post.workspace.json` groups several
//! auto-post project directories under service names with shared globals,
//! environments and per-service overrides.
//!
//! A workspace never fails to load because of a broken cross-service
//! reference: those are reported as [`WorkspaceProblem`]s (the desktop shows
//! them, `workspace validate` exits non-zero) and fail only when a run reaches
//! the offending step.

#[cfg(test)]
mod tests;
mod validate;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::manifest::{
    load_project_with_external_refs, split_qualified, ManifestError, Project, ReferenceError,
    Workflow,
};

pub use validate::WorkspaceProblem;

pub const WORKSPACE_FILE_NAME: &str = "auto-post.workspace.json";

const SUPPORTED_VERSION: u32 = 1;
const MAX_HUE: u16 = 359;

/// Failure while reading, loading or resolving a workspace.
#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error("cannot read `{}`: {source}", .path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid JSON in `{}`: {source}", .path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "unsupported workspace version {found}; this build supports version {SUPPORTED_VERSION}"
    )]
    UnsupportedVersion { found: u32 },
    #[error("workspace has no services")]
    NoServices,
    #[error("service \"{service}\" is defined twice")]
    DuplicateService { service: String },
    #[error(
        "service name \"{value}\" is not valid (allowed: letters, digits, '-' and '_', starting with a letter or digit)"
    )]
    InvalidServiceName { value: String },
    #[error("service \"{service}\": path \"{path}\" must be relative to the workspace file")]
    AbsolutePath { service: String, path: String },
    #[error("service \"{service}\": hue {hue} is out of range (0-359)")]
    InvalidHue { service: String, hue: u16 },
    #[error("override for unknown service \"{service}\"")]
    UnknownOverride { service: String },
    #[error("unknown environment \"{env}\"")]
    UnknownEnvironment { env: String },
    #[error("unknown service \"{service}\"")]
    UnknownService { service: String },
    #[error("service \"{service}\" is disabled")]
    DisabledService { service: String },
    #[error("service \"{service}\": cannot load `{}`: {source}", .dir.display())]
    Service {
        service: String,
        dir: PathBuf,
        #[source]
        source: Box<ManifestError>,
    },
}

/// Which scope provided a resolved global value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GlobalSource {
    Workspace,
    Service,
}

/// One resolved global value and the scope that provided it.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedGlobal {
    pub value: Value,
    pub source: GlobalSource,
}

type GlobalLayer = (Map<String, Value>, GlobalSource);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWorkspace {
    version: u32,
    services: Vec<RawService>,
    #[serde(default)]
    globals: Map<String, Value>,
    #[serde(default)]
    environments: BTreeMap<String, Map<String, Value>>,
    #[serde(default, rename = "defaultEnvironment")]
    default_environment: Option<String>,
    #[serde(default)]
    overrides: BTreeMap<String, RawOverride>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawService {
    name: String,
    path: String,
    hue: u16,
    #[serde(default = "enabled_by_default")]
    enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOverride {
    #[serde(default)]
    globals: Map<String, Value>,
    #[serde(default)]
    environments: BTreeMap<String, Map<String, Value>>,
}

/// One service of a workspace: an auto-post project directory with its
/// identity (`name`, `hue`) and its per-service override layer.
#[derive(Debug, Clone)]
pub struct Service {
    name: String,
    dir: PathBuf,
    hue: u16,
    enabled: bool,
    project: Project,
    overrides: RawOverride,
}

impl Service {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn hue(&self) -> u16 {
        self.hue
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn project(&self) -> &Project {
        &self.project
    }
}

/// A loaded workspace: its services (each a validated [`Project`]) and the
/// shared globals/environments layers.
#[derive(Debug, Clone)]
pub struct Workspace {
    path: PathBuf,
    services: BTreeMap<String, Service>,
    globals: Map<String, Value>,
    environments: BTreeMap<String, Map<String, Value>>,
    default_environment: Option<String>,
    problems: Vec<WorkspaceProblem>,
}

impl Workspace {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn services(&self) -> impl Iterator<Item = &Service> {
        self.services.values()
    }

    pub fn service(&self, name: &str) -> Option<&Service> {
        self.services.get(name)
    }

    pub fn environments(&self) -> impl Iterator<Item = &str> {
        self.environments.keys().map(String::as_str)
    }

    pub fn default_environment(&self) -> Option<&str> {
        self.default_environment.as_deref()
    }

    /// Broken cross-service references, workflow cycles across services and
    /// similar inconsistencies. They do not block loading.
    pub fn problems(&self) -> &[WorkspaceProblem] {
        &self.problems
    }

    /// Validates a candidate workflow as if it replaced `workflow_name` in
    /// `service`, without writing to disk. Runs the same cross-service,
    /// binding and cycle checks as [`Workspace::problems`] with the candidate
    /// substituted for the on-disk definition.
    pub fn validate_workflow_candidate(
        &self,
        service: &str,
        workflow_name: &str,
        workflow: &Workflow,
    ) -> Vec<WorkspaceProblem> {
        validate::validate_candidate(self, service, workflow_name, workflow)
    }

    /// Seeds the globals of a run of `service`, layering (low -> high):
    /// workspace `globals`, the service's `globals.json`,
    /// `overrides.<service>.globals`, the selected environment (`env`, else
    /// `defaultEnvironment`), `overrides.<service>.environments.<env>`.
    pub fn initial_globals(
        &self,
        service: &str,
        env: Option<&str>,
    ) -> Result<Map<String, Value>, WorkspaceError> {
        let mut globals = Map::new();
        for (layer, _) in self.global_layers(service, env)? {
            globals.extend(layer);
        }
        Ok(globals)
    }

    /// Resolves one global with the same low-to-high precedence as
    /// [`Workspace::initial_globals`], also reporting whether the winning
    /// layer belongs to the service (its own globals or an override) or to the
    /// workspace.
    pub fn resolve_global(
        &self,
        service: &str,
        env: Option<&str>,
        name: &str,
    ) -> Result<Option<ResolvedGlobal>, WorkspaceError> {
        let mut resolved = None;
        for (layer, source) in self.global_layers(service, env)? {
            if let Some(value) = layer.get(name) {
                resolved = Some(ResolvedGlobal {
                    value: value.clone(),
                    source,
                });
            }
        }
        Ok(resolved)
    }

    /// The globals layers of `service` in low-to-high precedence order,
    /// tagged with the scope that owns each layer. Both `initial_globals` and
    /// `resolve_global` read this single ordering.
    fn global_layers(
        &self,
        service: &str,
        env: Option<&str>,
    ) -> Result<Vec<GlobalLayer>, WorkspaceError> {
        let target = self.globals_service(service)?;
        let env_name = match env.or(self.default_environment.as_deref()) {
            Some(name) if !self.environments.contains_key(name) => {
                return Err(WorkspaceError::UnknownEnvironment {
                    env: name.to_owned(),
                });
            }
            other => other,
        };
        let mut layers = vec![
            (self.globals.clone(), GlobalSource::Workspace),
            (target.project.initial_globals(), GlobalSource::Service),
            (target.overrides.globals.clone(), GlobalSource::Service),
        ];
        if let Some(env_name) = env_name {
            layers.push((self.environments[env_name].clone(), GlobalSource::Workspace));
            if let Some(values) = target.overrides.environments.get(env_name) {
                layers.push((values.clone(), GlobalSource::Service));
            }
        }
        Ok(layers)
    }

    fn globals_service(&self, service: &str) -> Result<&Service, WorkspaceError> {
        self.enabled_service(service, service)
            .map_err(|error| match error {
                ReferenceError::DisabledService { service, .. } => {
                    WorkspaceError::DisabledService { service }
                }
                _ => WorkspaceError::UnknownService {
                    service: service.to_owned(),
                },
            })
    }

    /// Looks up an enabled service by name, naming `reference` in the error.
    pub(crate) fn enabled_service<'w>(
        &'w self,
        service_name: &str,
        reference: &str,
    ) -> Result<&'w Service, ReferenceError> {
        let service = self
            .service(service_name)
            .ok_or_else(|| ReferenceError::UnknownService {
                service: service_name.to_owned(),
                reference: reference.to_owned(),
            })?;
        if !service.enabled() {
            return Err(ReferenceError::DisabledService {
                service: service_name.to_owned(),
                reference: reference.to_owned(),
            });
        }
        Ok(service)
    }

    /// Resolves `reference` issued from `current` to its enabled target
    /// service and local name.
    pub(crate) fn resolve_service<'w, 'r>(
        &'w self,
        current: &str,
        reference: &'r str,
    ) -> Result<(&'w Service, &'r str), ReferenceError> {
        let qualified = split_qualified(reference);
        let service_name = match qualified {
            Some((service, _)) => service,
            None => current,
        };
        let name = match qualified {
            Some((_, name)) => name,
            None => reference,
        };
        Ok((self.enabled_service(service_name, reference)?, name))
    }
}

/// Loads and validates the workspace file at `path`, loading every service
/// project. Broken cross-service references are collected as problems.
pub fn load_workspace(path: &Path) -> Result<Workspace, WorkspaceError> {
    let raw = parse_file(path)?;
    if raw.version != SUPPORTED_VERSION {
        return Err(WorkspaceError::UnsupportedVersion { found: raw.version });
    }
    if raw.services.is_empty() {
        return Err(WorkspaceError::NoServices);
    }
    let root = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut services = BTreeMap::new();
    for raw_service in raw.services {
        let name = raw_service.name;
        if !is_valid_service_name(&name) {
            return Err(WorkspaceError::InvalidServiceName { value: name });
        }
        if services.contains_key(&name) {
            return Err(WorkspaceError::DuplicateService { service: name });
        }
        if raw_service.hue > MAX_HUE {
            return Err(WorkspaceError::InvalidHue {
                service: name,
                hue: raw_service.hue,
            });
        }
        let relative = Path::new(&raw_service.path);
        if relative.is_absolute() {
            return Err(WorkspaceError::AbsolutePath {
                service: name,
                path: raw_service.path,
            });
        }
        let dir = root.join(relative);
        let project =
            load_project_with_external_refs(&dir).map_err(|source| WorkspaceError::Service {
                service: name.clone(),
                dir: dir.clone(),
                source: Box::new(source),
            })?;
        let overrides = raw.overrides.get(&name).cloned().unwrap_or_default();
        services.insert(
            name.clone(),
            Service {
                name,
                dir,
                hue: raw_service.hue,
                enabled: raw_service.enabled,
                project,
                overrides,
            },
        );
    }
    if let Some(key) = raw
        .overrides
        .keys()
        .find(|key| !services.contains_key(*key))
    {
        return Err(WorkspaceError::UnknownOverride {
            service: key.clone(),
        });
    }
    if let Some(env) = &raw.default_environment {
        if !raw.environments.contains_key(env) {
            return Err(WorkspaceError::UnknownEnvironment { env: env.clone() });
        }
    }
    for service in services.values() {
        if let Some(env) = service
            .overrides
            .environments
            .keys()
            .find(|env| !raw.environments.contains_key(*env))
        {
            return Err(WorkspaceError::UnknownEnvironment { env: env.clone() });
        }
    }
    let mut workspace = Workspace {
        path: path.to_path_buf(),
        services,
        globals: raw.globals,
        environments: raw.environments,
        default_environment: raw.default_environment,
        problems: Vec::new(),
    };
    let problems = validate::validate(&workspace);
    workspace.problems = problems;
    Ok(workspace)
}

fn parse_file(path: &Path) -> Result<RawWorkspace, WorkspaceError> {
    let text = fs::read_to_string(path).map_err(|source| WorkspaceError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_str(&text).map_err(|source| WorkspaceError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

/// A service name starts with a letter or digit and continues with letters,
/// digits, `-` or `_`; `:` is reserved for references.
fn is_valid_service_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}
