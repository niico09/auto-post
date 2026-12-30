//! Command handlers. Output and HTTP transport are injected so they can be
//! tested without a process or a network.

use std::io::Write;
use std::path::Path;

use auto_post_core::http::HttpClient;
use auto_post_core::manifest::{load_project, Project};
use auto_post_core::runner::Runner;
use auto_post_core::workspace::{load_workspace, WorkspaceProblem};
use serde_json::{Map, Value};

use crate::args::{KeyValue, RunArgs, ValidateArgs};
use crate::error::CliError;

/// Loads the project or workspace and writes a report on `out`. Returns
/// whether validation passed (a workspace with problems returns `false`).
pub fn validate(args: &ValidateArgs, out: &mut dyn Write) -> Result<bool, CliError> {
    if let Some(path) = &args.workspace {
        let workspace = load_workspace(path)?;
        let problems = workspace.problems();
        if problems.is_empty() {
            writeln!(
                out,
                "OK: {} service(s), 0 problem(s)",
                workspace.services().count()
            )?;
            return Ok(true);
        }
        for problem in problems {
            writeln!(out, "{}", format_problem(problem))?;
        }
        return Ok(false);
    }
    let project = load_project(project_dir(args.dir.as_deref()))?;
    writeln!(
        out,
        "OK: {} request(s), {} workflow(s)",
        project.request_names().count(),
        project.workflow_names().count()
    )?;
    Ok(true)
}

/// One structured workspace problem per line:
/// `service[/workflow[/step]]: message`.
fn format_problem(problem: &WorkspaceProblem) -> String {
    let mut scope = problem.service.clone();
    if let Some(workflow) = &problem.workflow {
        scope.push('/');
        scope.push_str(workflow);
    }
    if let Some(step) = &problem.step {
        scope.push('/');
        scope.push_str(step);
    }
    format!("{scope}: {}", problem.message)
}

/// Runs a workflow and writes its outputs as pretty JSON to `out`.
pub async fn run(
    args: &RunArgs,
    http: &dyn HttpClient,
    out: &mut dyn Write,
) -> Result<(), CliError> {
    let outputs = if let Some(path) = &args.workspace {
        let workspace = load_workspace(path)?;
        let service = args.service.as_deref().ok_or(CliError::MissingService)?;
        let mut globals = workspace.initial_globals(service, args.env.as_deref())?;
        globals.extend(to_map(&args.globals));
        Runner::new_workspace(&workspace, service, http)
            .run(&args.workflow, to_map(&args.inputs), &mut globals)
            .await?
    } else {
        let project = load_project(project_dir(args.dir.as_deref()))?;
        execute(&project, args, http).await?
    };
    writeln!(out, "{}", serde_json::to_string_pretty(&outputs)?)?;
    Ok(())
}

/// `--dir` defaults to the current directory.
fn project_dir(dir: Option<&Path>) -> &Path {
    dir.unwrap_or(Path::new("."))
}

async fn execute(
    project: &Project,
    args: &RunArgs,
    http: &dyn HttpClient,
) -> Result<Map<String, Value>, CliError> {
    let mut globals = project.initial_globals();
    globals.extend(to_map(&args.globals));
    let outputs = Runner::new(project, http)
        .run(&args.workflow, to_map(&args.inputs), &mut globals)
        .await?;
    Ok(outputs)
}

/// Later occurrences of a key win.
fn to_map(pairs: &[KeyValue]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|pair| (pair.key.clone(), pair.value.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn pair(key: &str, value: Value) -> KeyValue {
        KeyValue {
            key: key.into(),
            value,
        }
    }

    #[test]
    fn later_pairs_override_earlier_ones() {
        let map = to_map(&[
            pair("a", json!(1)),
            pair("a", json!(2)),
            pair("b", json!("x")),
        ]);
        assert_eq!(Value::Object(map), json!({"a": 2, "b": "x"}));
    }
}
