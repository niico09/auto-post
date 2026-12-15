//! Errors of the collection runtime. Messages are part of the public contract
//! (see `odd/tasks/postman-core.md`).

use thiserror::Error;

/// Import/validation error for a collection or environment JSON document.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ImportError {
    #[error("invalid JSON: {message}")]
    Json { message: String },
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
}

impl ImportError {
    pub fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Invalid {
            path: path.into(),
            message: message.into(),
        }
    }
}

impl From<serde_json::Error> for ImportError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json {
            message: error.to_string(),
        }
    }
}

/// Export error: the model cannot be represented as Collection v2.1.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{path}: {message}")]
pub struct ExportError {
    pub path: String,
    pub message: String,
}

/// `{{name}}` template resolution error.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum TemplateError {
    #[error("empty variable placeholder")]
    Empty,
    #[error("unknown variable `{name}`")]
    Unknown { name: String },
}

/// A script failed (syntax, runtime error or exceeded execution limit).
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{message}")]
pub struct ScriptError {
    pub message: String,
}

/// Fatal errors of a collection run (item-level failures live in the report).
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RunError {
    #[error("folder \"{name}\" matched no items")]
    FolderNotFound { name: String },
    #[error("item \"{name}\" matched no items")]
    ItemNotFound { name: String },
}
