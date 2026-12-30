//! Command line definition.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use serde_json::Value;

/// Run JSON-manifest HTTP workflows.
#[derive(Debug, Parser)]
#[command(name = "auto-post", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Load a project or workspace and check all manifests; prints OK or the
    /// structured problems.
    Validate(ValidateArgs),
    /// Run a workflow and print its outputs as pretty JSON on stdout.
    Run(RunArgs),
    /// Import, export, or run a Postman Collection v2.1 document.
    Collection(CollectionArgs),
}

#[derive(Debug, Args)]
pub struct CollectionArgs {
    #[command(subcommand)]
    pub command: CollectionCommand,
}

#[derive(Debug, Subcommand)]
pub enum CollectionCommand {
    /// Run a collection and print its report as pretty JSON on stdout.
    Run(CollectionRunArgs),
    /// Export a collection as canonical Postman Collection v2.1 JSON.
    Export(CollectionExportArgs),
}

#[derive(Debug, Args)]
pub struct CollectionRunArgs {
    /// Postman Collection v2.1 JSON file.
    pub collection: PathBuf,
    /// Postman environment JSON file.
    #[arg(long, value_name = "FILE")]
    pub environment: Option<PathBuf>,
    /// Postman globals JSON file.
    #[arg(long, value_name = "FILE")]
    pub globals: Option<PathBuf>,
    /// Run requests below a folder with this name. Repeatable.
    #[arg(long = "folder", value_name = "NAME")]
    pub folders: Vec<String>,
    /// Run requests with this item name. Repeatable.
    #[arg(long = "item", value_name = "NAME")]
    pub items: Vec<String>,
    /// Override an environment value, `KEY=VALUE`. Repeatable. VALUE is parsed
    /// as JSON when valid, otherwise used as a string.
    #[arg(long = "var", value_name = "KEY=VALUE", value_parser = parse_key_value)]
    pub vars: Vec<KeyValue>,
    /// Log each request and its status on stderr (secrets masked).
    #[arg(long)]
    pub verbose: bool,
}

#[derive(Debug, Args)]
pub struct CollectionExportArgs {
    /// Postman Collection v2.1 JSON file.
    pub collection: PathBuf,
    /// Write the canonical JSON to this file instead of stdout.
    #[arg(long, value_name = "FILE")]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct ValidateArgs {
    /// Project directory (contains requests/, workflows/, globals.json).
    /// Defaults to the current directory.
    #[arg(long, value_name = "DIR", conflicts_with = "workspace")]
    pub dir: Option<PathBuf>,
    /// Workspace file (`auto-post.workspace.json`). Prints structured problems
    /// and exits non-zero when there are any.
    #[arg(long, value_name = "FILE")]
    pub workspace: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct RunArgs {
    /// Name of the workflow to run (file stem in workflows/).
    pub workflow: String,
    /// Project directory (contains requests/, workflows/, globals.json).
    /// Defaults to the current directory. Cannot be combined with
    /// `--workspace`.
    #[arg(long, value_name = "DIR", conflicts_with = "workspace")]
    pub dir: Option<PathBuf>,
    /// Workspace file (`auto-post.workspace.json`). Requires `--service`.
    #[arg(long, value_name = "FILE", requires = "service")]
    pub workspace: Option<PathBuf>,
    /// Entry service name in workspace mode. Requires `--workspace`.
    #[arg(long, value_name = "NAME", requires = "workspace")]
    pub service: Option<String>,
    /// Workspace environment name. Requires `--workspace`; defaults to the
    /// workspace's `defaultEnvironment` when set.
    #[arg(long, value_name = "NAME", requires = "workspace")]
    pub env: Option<String>,
    /// Workflow input, `KEY=VALUE`. Repeatable. VALUE is parsed as JSON when
    /// valid, otherwise used as a string.
    #[arg(long = "input", value_name = "KEY=VALUE", value_parser = parse_key_value)]
    pub inputs: Vec<KeyValue>,
    /// Override a value from globals.json, `KEY=VALUE`. Repeatable. VALUE is
    /// parsed as JSON when valid, otherwise used as a string.
    #[arg(long = "global", value_name = "KEY=VALUE", value_parser = parse_key_value)]
    pub globals: Vec<KeyValue>,
    /// Log each request and its status on stderr (secrets masked).
    #[arg(long)]
    pub verbose: bool,
}

/// A `KEY=VALUE` pair with the value already converted to JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyValue {
    pub key: String,
    pub value: Value,
}

/// Parses `KEY=VALUE`. The value is JSON when it parses as such (`42`,
/// `true`, `{"a":1}`), otherwise the raw text as a string.
pub fn parse_key_value(raw: &str) -> Result<KeyValue, String> {
    let (key, value) = raw
        .split_once('=')
        .ok_or_else(|| format!("expected KEY=VALUE, got `{raw}`"))?;
    if key.is_empty() {
        return Err(format!("empty key in `{raw}`"));
    }
    let value = serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.to_owned()));
    Ok(KeyValue {
        key: key.to_owned(),
        value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_json_values_and_falls_back_to_strings() {
        assert_eq!(parse_key_value("n=42").unwrap().value, json!(42));
        assert_eq!(parse_key_value("b=true").unwrap().value, json!(true));
        assert_eq!(
            parse_key_value(r#"o={"a":1}"#).unwrap().value,
            json!({"a": 1})
        );
        assert_eq!(
            parse_key_value("url=https://x.io/a=b").unwrap().value,
            json!("https://x.io/a=b")
        );
        assert_eq!(parse_key_value("empty=").unwrap().value, json!(""));
    }

    #[test]
    fn rejects_missing_separator_and_empty_key() {
        assert!(parse_key_value("novalue").is_err());
        assert!(parse_key_value("=x").is_err());
    }

    #[test]
    fn parses_run_command() {
        let cli = Cli::try_parse_from([
            "auto-post",
            "run",
            "profile",
            "--dir",
            "p",
            "--input",
            "a=1",
            "--global",
            "g=x",
            "--verbose",
        ])
        .unwrap();
        let Command::Run(run) = cli.command else {
            panic!("expected run");
        };
        assert_eq!(run.workflow, "profile");
        assert_eq!(run.dir, Some(PathBuf::from("p")));
        assert_eq!(run.workspace, None);
        assert_eq!(run.service, None);
        assert_eq!(run.inputs.len(), 1);
        assert_eq!(run.globals[0].key, "g");
        assert!(run.verbose);
    }

    #[test]
    fn run_requires_a_workflow_name() {
        assert!(Cli::try_parse_from(["auto-post", "run"]).is_err());
    }

    #[test]
    fn parses_workspace_validate_and_run_commands() {
        let cli = Cli::try_parse_from([
            "auto-post",
            "validate",
            "--workspace",
            "auto-post.workspace.json",
        ])
        .unwrap();
        let Command::Validate(validate) = cli.command else {
            panic!("expected validate");
        };
        assert_eq!(
            validate.workspace,
            Some(PathBuf::from("auto-post.workspace.json"))
        );
        assert_eq!(validate.dir, None);

        let cli = Cli::try_parse_from([
            "auto-post",
            "run",
            "main",
            "--workspace",
            "auto-post.workspace.json",
            "--service",
            "orders",
            "--env",
            "dev",
        ])
        .unwrap();
        let Command::Run(run) = cli.command else {
            panic!("expected run");
        };
        assert_eq!(
            run.workspace,
            Some(PathBuf::from("auto-post.workspace.json"))
        );
        assert_eq!(run.service.as_deref(), Some("orders"));
        assert_eq!(run.env.as_deref(), Some("dev"));
    }

    #[test]
    fn rejects_conflicting_or_incomplete_workspace_flags() {
        assert!(Cli::try_parse_from([
            "auto-post",
            "validate",
            "--dir",
            "p",
            "--workspace",
            "w.json"
        ])
        .is_err());
        assert!(Cli::try_parse_from([
            "auto-post",
            "run",
            "main",
            "--dir",
            "p",
            "--workspace",
            "w.json",
            "--service",
            "orders"
        ])
        .is_err());
        assert!(Cli::try_parse_from(["auto-post", "run", "main", "--env", "dev"]).is_err());
        assert!(Cli::try_parse_from(["auto-post", "run", "main", "--service", "orders"]).is_err());
        assert!(
            Cli::try_parse_from(["auto-post", "run", "main", "--workspace", "w.json"]).is_err()
        );
    }

    #[test]
    fn parses_collection_run_command() {
        let cli = Cli::try_parse_from([
            "auto-post",
            "collection",
            "run",
            "collection.json",
            "--environment",
            "dev.json",
            "--globals",
            "globals.json",
            "--folder",
            "Auth",
            "--folder",
            "Admin",
            "--item",
            "Login",
            "--item",
            "Health",
            "--var",
            "retries=2",
            "--var",
            "mode=fast",
            "--verbose",
        ])
        .unwrap();
        let Command::Collection(collection) = cli.command else {
            panic!("expected collection");
        };
        let CollectionCommand::Run(run) = collection.command else {
            panic!("expected collection run");
        };
        assert_eq!(run.collection, PathBuf::from("collection.json"));
        assert_eq!(run.environment, Some(PathBuf::from("dev.json")));
        assert_eq!(run.globals, Some(PathBuf::from("globals.json")));
        assert_eq!(run.folders, ["Auth", "Admin"]);
        assert_eq!(run.items, ["Login", "Health"]);
        assert_eq!(run.vars.len(), 2);
        assert_eq!(run.vars[0].value, json!(2));
        assert_eq!(run.vars[1].value, json!("fast"));
        assert!(run.verbose);
    }

    #[test]
    fn parses_collection_export_command() {
        let cli = Cli::try_parse_from([
            "auto-post",
            "collection",
            "export",
            "collection.json",
            "--output",
            "canonical.json",
        ])
        .unwrap();
        let Command::Collection(collection) = cli.command else {
            panic!("expected collection");
        };
        let CollectionCommand::Export(export) = collection.command else {
            panic!("expected collection export");
        };
        assert_eq!(export.collection, PathBuf::from("collection.json"));
        assert_eq!(export.output, Some(PathBuf::from("canonical.json")));
    }

    #[test]
    fn collection_commands_require_their_arguments() {
        assert!(Cli::try_parse_from(["auto-post", "collection"]).is_err());
        assert!(Cli::try_parse_from(["auto-post", "collection", "run"]).is_err());
        assert!(Cli::try_parse_from(["auto-post", "collection", "export"]).is_err());
        assert!(Cli::try_parse_from([
            "auto-post",
            "collection",
            "run",
            "collection.json",
            "--var",
            "invalid"
        ])
        .is_err());
    }
}
