//! Multi-service workspaces: `auto-post.workspace.json` groups several
//! auto-post project directories under service names with shared globals,
//! environments and per-service overrides.
//!
//! A workspace never fails to load because of a broken cross-service
//! reference: those are reported as [`WorkspaceProblem`]s (the desktop shows
//! them, `workspace validate` exits non-zero) and fail only when a run reaches
//! the offending step.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value};
use thiserror::Error;

use crate::manifest::{ManifestError, Project};

pub const WORKSPACE_FILE_NAME: &str = "auto-post.workspace.json";

const SUPPORTED_VERSION: u32 = 1;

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
