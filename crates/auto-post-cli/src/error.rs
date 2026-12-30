//! Errors surfaced by CLI commands (all map to exit code 1).

use auto_post_collection::error::{
    ExportError as CollectionExportError, ImportError, RunError as CollectionRunError,
};
use auto_post_core::manifest::ManifestError;
use auto_post_core::runner::RunError;
use auto_post_core::workspace::WorkspaceError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CliError {
    #[error("{0}")]
    Manifest(#[from] ManifestError),
    #[error("{0}")]
    Run(#[from] RunError),
    #[error("{0}")]
    Workspace(#[from] WorkspaceError),
    #[error("--workspace requires --service")]
    MissingService,
    #[error("cannot read `{path}`: {source}")]
    ReadFile {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot import `{path}`: {source}")]
    CollectionImport {
        path: String,
        #[source]
        source: ImportError,
    },
    #[error("{0}")]
    CollectionExport(#[from] CollectionExportError),
    #[error("{0}")]
    CollectionRun(#[from] CollectionRunError),
    #[error("cannot write `{path}`: {source}")]
    WriteFile {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot write output: {0}")]
    Output(#[from] std::io::Error),
    #[error("cannot serialize output: {0}")]
    Serialize(#[from] serde_json::Error),
}
