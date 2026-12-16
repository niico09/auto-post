//! Postman collection command handlers. Files are loaded at the CLI boundary;
//! HTTP transport and standard output are injected for deterministic tests.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use async_trait::async_trait;
use auto_post_collection::environment::{parse_environment, Environment};
use auto_post_collection::model::Collection;
use auto_post_collection::postman::{export_collection, import_collection};
use auto_post_collection::runner::{run_collection, RunOptions, RunSelection};
use auto_post_collection::variables::{collect_secrets, redact_secrets};
use auto_post_core::http::{HttpClient, HttpError, HttpRequest, HttpResponse};

use crate::args::{CollectionExportArgs, CollectionRunArgs};
use crate::error::CliError;
use crate::logging::LoggingClient;

/// Runs a collection and writes its report as pretty JSON to `out`.
///
/// Returns `false` after printing the report when at least one item failed;
/// fatal import, selection, or output errors are returned instead.
pub async fn run(
    args: &CollectionRunArgs,
    http: &dyn HttpClient,
    out: &mut dyn Write,
) -> Result<bool, CliError> {
    let collection = read_collection(&args.collection)?;
    let environment = read_environment(args.environment.as_deref())?;
    let globals = read_environment(args.globals.as_deref())?;

    let secrets = collect_secrets(&environment, &globals);

    let options = RunOptions {
        environment,
        globals,
        overrides: args
            .vars
            .iter()
            .map(|pair| (pair.key.clone(), pair.value.clone()))
            .collect::<BTreeMap<_, _>>(),
        selection: RunSelection {
            folders: args.folders.clone(),
            items: args.items.clone(),
        },
    };

    if args.verbose {
        let logging = LoggingClient::new(ClientRef(http), move |line: &str| {
            eprintln!("{}", redact_secrets(line, &secrets));
        });
        execute(&collection, options, &logging, out).await
    } else {
        execute(&collection, options, http, out).await
    }
}

async fn execute(
    collection: &Collection,
    options: RunOptions,
    http: &dyn HttpClient,
    out: &mut dyn Write,
) -> Result<bool, CliError> {
    let report = run_collection(collection, options, http).await?;
    let succeeded = report.failed == 0;
    writeln!(out, "{}", serde_json::to_string_pretty(&report)?)?;
    Ok(succeeded)
}

/// Imports a collection and writes canonical v2.1 JSON to `out` or `--output`.
pub fn export(args: &CollectionExportArgs, out: &mut dyn Write) -> Result<(), CliError> {
    let collection = read_collection(&args.collection)?;
    let document = export_collection(&collection)?;
    let json = serde_json::to_string_pretty(&document)?;
    if let Some(path) = &args.output {
        fs::write(path, format!("{json}\n")).map_err(|source| CliError::WriteFile {
            path: path.display().to_string(),
            source,
        })?;
    } else {
        writeln!(out, "{json}")?;
    }
    Ok(())
}

fn read_collection(path: &Path) -> Result<Collection, CliError> {
    let input = read_file(path)?;
    import_collection(&input).map_err(|source| CliError::CollectionImport {
        path: path.display().to_string(),
        source,
    })
}

fn read_environment(path: Option<&Path>) -> Result<Environment, CliError> {
    let Some(path) = path else {
        return Ok(Environment::empty());
    };
    let input = read_file(path)?;
    parse_environment(&input).map_err(|source| CliError::CollectionImport {
        path: path.display().to_string(),
        source,
    })
}

fn read_file(path: &Path) -> Result<String, CliError> {
    fs::read_to_string(path).map_err(|source| CliError::ReadFile {
        path: path.display().to_string(),
        source,
    })
}

/// Lets the verbose decorator borrow the handler's injected transport.
struct ClientRef<'a>(&'a dyn HttpClient);

#[async_trait]
impl HttpClient for ClientRef<'_> {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        self.0.send(request).await
    }
}
