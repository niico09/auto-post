//! Workspace loader, precedence and cross-service validation tests.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::*;

const PING: &str = r#"{"method":"GET","url":"http://x/ping"}"#;

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// Creates `<root>/<name>` with `requests/` and `workflows/` plus the given files.
fn project(root: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(dir.join("requests")).unwrap();
    fs::create_dir_all(dir.join("workflows")).unwrap();
    for (rel, content) in files {
        write(&dir.join(rel), content);
    }
    dir
}

fn workspace_file(root: &Path, value: Value) -> PathBuf {
    let path = root.join(WORKSPACE_FILE_NAME);
    write(&path, &serde_json::to_string_pretty(&value).unwrap());
    path
}

fn messages(ws: &Workspace) -> Vec<String> {
    ws.problems().iter().map(|p| p.message.clone()).collect()
}

fn minimal_service(root: &Path, name: &str) {
    project(
        root,
        name,
        &[
            ("requests/ping.json", PING),
            ("workflows/noop.json", r#"{"steps":[]}"#),
        ],
    );
}

#[test]
fn loads_services_and_reports_broken_cross_service_references() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    project(
        root,
        "auth",
        &[
            ("requests/login.json", PING),
            (
                "workflows/refresh.json",
                r#"{"steps":[{"id":"l","request":"login"}]}"#,
            ),
        ],
    );
    project(
        root,
        "orders",
        &[
            ("requests/place.json", PING),
            (
                "workflows/main.json",
                r#"{"steps":[
                    {"id":"call_auth","request":"auth:login"},
                    {"id":"ghost_svc","request":"billing:charge"},
                    {"id":"disabled_svc","request":"legacy:ping"},
                    {"id":"ghost_target","request":"auth:nope"},
                    {"id":"ghost_wf","workflow":"auth:missing_wf"}
                ]}"#,
            ),
        ],
    );
    project(
        root,
        "legacy",
        &[
            ("requests/ping.json", PING),
            ("workflows/noop.json", r#"{"steps":[]}"#),
        ],
    );
    let file = workspace_file(
        root,
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 265},
                {"name": "orders", "path": "orders", "hue": 195},
                {"name": "legacy", "path": "legacy", "hue": 110, "enabled": false}
            ]
        }),
    );

    let ws = load_workspace(&file).unwrap();
    assert_eq!(
        ws.services().map(Service::name).collect::<Vec<_>>(),
        vec!["auth", "legacy", "orders"]
    );
    let auth = ws.service("auth").unwrap();
    assert_eq!(auth.hue(), 265);
    assert!(auth.enabled());
    assert!(!ws.service("legacy").unwrap().enabled());
    assert_eq!(
        messages(&ws),
        vec![
            r#"unknown service "billing" in reference "billing:charge""#,
            r#"service "legacy" is disabled (reference "legacy:ping")"#,
            r#"unknown request "nope" in service "auth""#,
            r#"unknown workflow "missing_wf" in service "auth""#,
        ]
    );
    let first = &ws.problems()[0];
    assert_eq!(first.service, "orders");
    assert_eq!(first.workflow.as_deref(), Some("main"));
    assert_eq!(first.step.as_deref(), Some("ghost_svc"));
}

#[test]
fn rejects_invalid_workspace_files_with_exact_messages() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    minimal_service(root, "auth");

    let cases: Vec<(Value, &str)> = vec![
        (
            json!({"version": 2, "services": [{"name": "auth", "path": "auth", "hue": 0}]}),
            "unsupported workspace version 2; this build supports version 1",
        ),
        (
            json!({"version": 1, "services": []}),
            "workspace has no services",
        ),
        (
            json!({"version": 1, "services": [
                {"name": "auth", "path": "auth", "hue": 0},
                {"name": "auth", "path": "auth", "hue": 1}
            ]}),
            r#"service "auth" is defined twice"#,
        ),
        (
            json!({"version": 1, "services": [{"name": "a:b", "path": "auth", "hue": 0}]}),
            r#"service name "a:b" is not valid (allowed: letters, digits, '-' and '_', starting with a letter or digit)"#,
        ),
        (
            json!({"version": 1, "services": [{"name": "auth", "path": "/tmp/auth", "hue": 0}]}),
            r#"service "auth": path "/tmp/auth" must be relative to the workspace file"#,
        ),
        (
            json!({"version": 1, "services": [{"name": "auth", "path": "auth", "hue": 400}]}),
            r#"service "auth": hue 400 is out of range (0-359)"#,
        ),
        (
            json!({"version": 1, "services": [{"name": "auth", "path": "auth", "hue": 0}],
                   "overrides": {"ghost": {"globals": {}}}}),
            r#"override for unknown service "ghost""#,
        ),
        (
            json!({"version": 1, "services": [{"name": "auth", "path": "auth", "hue": 0}],
                   "defaultEnvironment": "qa"}),
            r#"unknown environment "qa""#,
        ),
        (
            json!({"version": 1, "services": [{"name": "auth", "path": "auth", "hue": 0}],
                   "overrides": {"auth": {"environments": {"qa": {}}}}}),
            r#"unknown environment "qa""#,
        ),
    ];
    for (value, expected) in cases {
        let file = workspace_file(root, value);
        let err = load_workspace(&file).unwrap_err().to_string();
        assert_eq!(err, expected);
    }

    // Unknown keys are rejected by the parser, naming the file.
    let file = workspace_file(
        root,
        json!({"version": 1, "services": [{"name": "auth", "path": "auth", "hue": 0}], "extra": 1}),
    );
    let err = load_workspace(&file).unwrap_err().to_string();
    assert!(err.starts_with("invalid JSON in"), "{err}");

    // A service directory that cannot be loaded names the service and dir.
    let file = workspace_file(
        root,
        json!({"version": 1, "services": [{"name": "ghost", "path": "missing", "hue": 0}]}),
    );
    let err = load_workspace(&file).unwrap_err().to_string();
    assert!(err.starts_with(r#"service "ghost": cannot load "#), "{err}");
}

#[test]
fn initial_globals_follow_the_documented_precedence() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    project(
        root,
        "orders",
        &[
            ("requests/ping.json", PING),
            ("workflows/noop.json", r#"{"steps":[]}"#),
            ("globals.json", r#"{"a":"service","b":"service"}"#),
        ],
    );
    minimal_service(root, "auth");
    minimal_service(root, "legacy");
    let file = workspace_file(
        root,
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 0},
                {"name": "legacy", "path": "legacy", "hue": 1, "enabled": false},
                {"name": "orders", "path": "orders", "hue": 2}
            ],
            "globals": {
                "a": "workspace", "b": "workspace", "c": "workspace",
                "d": "workspace", "e": "workspace", "f": "workspace"
            },
            "environments": {
                "dev": {"c": "env", "d": "env", "e": "env", "f": "env"},
                "staging": {"c": "staging"}
            },
            "defaultEnvironment": "dev",
            "overrides": {
                "orders": {
                    "globals": {"b": "override", "c": "override"},
                    "environments": {"dev": {"d": "override-env", "e": "override-env"}}
                }
            }
        }),
    );
    let ws = load_workspace(&file).unwrap();

    let orders_dev = ws.initial_globals("orders", Some("dev")).unwrap();
    assert_eq!(
        Value::Object(orders_dev),
        json!({
            "a": "service", "b": "override", "c": "env",
            "d": "override-env", "e": "override-env", "f": "env"
        })
    );
    assert_eq!(
        ws.initial_globals("orders", None).unwrap(),
        ws.initial_globals("orders", Some("dev")).unwrap()
    );

    let auth_staging = ws.initial_globals("auth", Some("staging")).unwrap();
    assert_eq!(
        Value::Object(auth_staging),
        json!({
            "a": "workspace", "b": "workspace", "c": "staging",
            "d": "workspace", "e": "workspace", "f": "workspace"
        })
    );

    assert_eq!(
        ws.initial_globals("orders", Some("qa"))
            .unwrap_err()
            .to_string(),
        r#"unknown environment "qa""#
    );
    assert_eq!(
        ws.initial_globals("ghost", None).unwrap_err().to_string(),
        r#"unknown service "ghost""#
    );
    assert_eq!(
        ws.initial_globals("legacy", None).unwrap_err().to_string(),
        r#"service "legacy" is disabled"#
    );

    assert_eq!(
        ws.resolve_global("orders", None, "a").unwrap(),
        Some(ResolvedGlobal {
            value: json!("service"),
            source: GlobalSource::Service,
        })
    );
    assert_eq!(
        ws.resolve_global("orders", None, "c").unwrap(),
        Some(ResolvedGlobal {
            value: json!("env"),
            source: GlobalSource::Workspace,
        })
    );
    assert_eq!(
        ws.resolve_global("orders", None, "d").unwrap(),
        Some(ResolvedGlobal {
            value: json!("override-env"),
            source: GlobalSource::Service,
        })
    );
    assert_eq!(
        ws.resolve_global("auth", Some("staging"), "c").unwrap(),
        Some(ResolvedGlobal {
            value: json!("staging"),
            source: GlobalSource::Workspace,
        })
    );
    assert_eq!(ws.resolve_global("orders", None, "missing").unwrap(), None);
    assert_eq!(
        ws.resolve_global("orders", Some("qa"), "a")
            .unwrap_err()
            .to_string(),
        r#"unknown environment "qa""#
    );
}

#[test]
fn validates_cross_service_bindings_and_cycles() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    project(
        root,
        "auth",
        &[
            (
                "requests/login.json",
                r#"{"method":"GET","url":"http://a/login","inputs":{"who":{}}}"#,
            ),
            (
                "workflows/refresh.json",
                r#"{"steps":[
                    {"id":"l","request":"login","with":{"who":"x"}},
                    {"id":"back","workflow":"orders:main"}
                ]}"#,
            ),
        ],
    );
    project(
        root,
        "orders",
        &[
            ("requests/ping.json", PING),
            (
                "workflows/main.json",
                r#"{"steps":[
                    {"id":"bad_unknown","request":"auth:login","with":{"nope":1}},
                    {"id":"bad_missing","request":"auth:login"},
                    {"id":"loop","workflow":"auth:refresh"}
                ]}"#,
            ),
        ],
    );
    let file = workspace_file(
        root,
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 0},
                {"name": "orders", "path": "orders", "hue": 1}
            ]
        }),
    );
    let ws = load_workspace(&file).unwrap();
    let messages = messages(&ws);
    let expected = [
        r#"workflow `main`, step `bad_unknown`: `auth:login` declares no input `nope`"#,
        r#"workflow `main`, step `bad_missing`: missing required input `who` of `auth:login`"#,
        "workflow cycle detected: auth:refresh -> orders:main -> auth:refresh",
    ];
    for message in expected {
        assert!(
            messages.iter().any(|m| m == message),
            "missing {message:?} in {messages:?}"
        );
    }
    let cycle = ws
        .problems()
        .iter()
        .find(|p| p.message.starts_with("workflow cycle"))
        .unwrap();
    assert_eq!(cycle.service, "auth");
    assert_eq!(cycle.workflow.as_deref(), Some("refresh"));
    assert_eq!(cycle.step, None);
}

#[test]
fn local_cycles_within_a_service_are_problems_not_load_failures() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    project(
        root,
        "auth",
        &[
            ("requests/ping.json", PING),
            (
                "workflows/a.json",
                r#"{"steps":[{"id":"s","workflow":"b"}]}"#,
            ),
            (
                "workflows/b.json",
                r#"{"steps":[{"id":"s","workflow":"a"}]}"#,
            ),
        ],
    );
    minimal_service(root, "orders");
    let file = workspace_file(
        root,
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 0},
                {"name": "orders", "path": "orders", "hue": 1}
            ]
        }),
    );
    let ws = load_workspace(&file).unwrap();
    let problems = ws.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].service, "auth");
    assert_eq!(problems[0].workflow.as_deref(), Some("a"));
    assert_eq!(problems[0].step, None);
    assert_eq!(
        problems[0].message,
        "workflow cycle detected: auth:a -> auth:b -> auth:a"
    );
}

fn workflow(value: Value) -> Workflow {
    serde_json::from_value(value).unwrap()
}

fn candidate_workspace(root: &Path) -> (Workspace, PathBuf, PathBuf) {
    project(
        root,
        "auth",
        &[
            (
                "requests/login.json",
                r#"{"method":"POST","url":"http://a/login","inputs":{"who":{}}}"#,
            ),
            (
                "workflows/refresh.json",
                r#"{"steps":[
                    {"id":"l","request":"login","with":{"who":"x"}},
                    {"id":"call_main","workflow":"orders:main"}
                ]}"#,
            ),
        ],
    );
    project(
        root,
        "orders",
        &[
            ("requests/ping.json", PING),
            ("workflows/main.json", r#"{"steps":[]}"#),
        ],
    );
    project(
        root,
        "legacy",
        &[
            ("requests/ping.json", PING),
            ("workflows/noop.json", r#"{"steps":[]}"#),
        ],
    );
    let file = workspace_file(
        root,
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 0},
                {"name": "orders", "path": "orders", "hue": 1},
                {"name": "legacy", "path": "legacy", "hue": 2, "enabled": false}
            ]
        }),
    );
    let ws = load_workspace(&file).unwrap();
    assert!(ws.problems().is_empty(), "{:?}", ws.problems());
    (ws, root.join("orders"), root.join("auth"))
}

#[test]
fn candidate_validation_collects_cross_service_and_binding_problems_without_writing() {
    let root = tempfile::tempdir().unwrap();
    let (ws, orders_dir, _) = candidate_workspace(root.path());
    let candidate = workflow(json!({
        "steps": [
            {"id": "ghost_svc", "request": "billing:charge"},
            {"id": "disabled_svc", "request": "legacy:ping"},
            {"id": "ghost_req", "request": "auth:nope"},
            {"id": "ghost_wf", "workflow": "auth:missing_wf"},
            {"id": "missing", "request": "auth:login"},
            {"id": "unknown", "request": "auth:login", "with": {"who": "x", "nope": 1}}
        ]
    }));

    let problems = ws.validate_workflow_candidate("orders", "main", &candidate);
    let summary: Vec<_> = problems
        .iter()
        .map(|p| {
            (
                p.service.as_str(),
                p.workflow.as_deref(),
                p.step.as_deref(),
                p.message.as_str(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "orders",
                Some("main"),
                Some("ghost_svc"),
                r#"unknown service "billing" in reference "billing:charge""#
            ),
            (
                "orders",
                Some("main"),
                Some("disabled_svc"),
                r#"service "legacy" is disabled (reference "legacy:ping")"#
            ),
            (
                "orders",
                Some("main"),
                Some("ghost_req"),
                r#"unknown request "nope" in service "auth""#
            ),
            (
                "orders",
                Some("main"),
                Some("ghost_wf"),
                r#"unknown workflow "missing_wf" in service "auth""#
            ),
            (
                "orders",
                Some("main"),
                Some("missing"),
                "workflow `main`, step `missing`: missing required input `who` of `auth:login`"
            ),
            (
                "orders",
                Some("main"),
                Some("unknown"),
                "workflow `main`, step `unknown`: `auth:login` declares no input `nope`"
            ),
        ]
    );
    assert!(ws.problems().is_empty());
    assert_eq!(
        fs::read_to_string(orders_dir.join("workflows/main.json")).unwrap(),
        r#"{"steps":[]}"#
    );
}

#[test]
fn candidate_validation_checks_sibling_bindings_and_candidate_duplicate_step_ids() {
    let root = tempfile::tempdir().unwrap();
    let (ws, _, _) = candidate_workspace(root.path());
    let candidate = workflow(json!({
        "inputs": {"token": {}},
        "steps": [
            {"id": "dup", "request": "ping"},
            {"id": "dup", "request": "ping"}
        ]
    }));

    let problems = ws.validate_workflow_candidate("orders", "main", &candidate);
    let summary: Vec<_> = problems
        .iter()
        .map(|p| {
            (
                p.service.as_str(),
                p.workflow.as_deref(),
                p.step.as_deref(),
                p.message.as_str(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "auth",
                Some("refresh"),
                Some("call_main"),
                "workflow `refresh`, step `call_main`: missing required input `token` of `orders:main`"
            ),
            (
                "orders",
                Some("main"),
                Some("dup"),
                "workflow `main`: duplicate step id `dup`"
            ),
        ]
    );
    assert_eq!(problems[0].reference.as_deref(), Some("orders:main"));
    assert_eq!(problems[1].reference, None);
}

#[test]
fn candidate_validation_detects_self_and_cross_service_cycles() {
    let root = tempfile::tempdir().unwrap();
    let (ws, _, _) = candidate_workspace(root.path());

    let self_call = workflow(json!({"steps": [{"id": "s", "workflow": "main"}]}));
    let problems = ws.validate_workflow_candidate("orders", "main", &self_call);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].service, "orders");
    assert_eq!(problems[0].workflow.as_deref(), Some("main"));
    assert_eq!(problems[0].step, None);
    assert_eq!(
        problems[0].message,
        "workflow cycle detected: orders:main -> orders:main"
    );

    // `auth:refresh` calls `orders:main`, so calling it back closes a
    // cross-service cycle.
    let cross = workflow(json!({"steps": [{"id": "s", "workflow": "auth:refresh"}]}));
    let problems = ws.validate_workflow_candidate("orders", "main", &cross);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].service, "auth");
    assert_eq!(problems[0].workflow.as_deref(), Some("refresh"));
    assert_eq!(problems[0].step, None);
    assert_eq!(
        problems[0].message,
        "workflow cycle detected: auth:refresh -> orders:main -> auth:refresh"
    );
}

#[test]
fn candidate_validation_replaces_the_on_disk_definition_and_leaves_problems_untouched() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    project(
        root,
        "auth",
        &[
            ("requests/ping.json", PING),
            (
                "workflows/refresh.json",
                r#"{"steps":[{"id":"m","workflow":"orders:main"}]}"#,
            ),
        ],
    );
    project(
        root,
        "orders",
        &[
            ("requests/ping.json", PING),
            (
                "workflows/main.json",
                r#"{"steps":[{"id":"back","workflow":"auth:refresh"}]}"#,
            ),
        ],
    );
    let file = workspace_file(
        root,
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 0},
                {"name": "orders", "path": "orders", "hue": 1}
            ]
        }),
    );
    let ws = load_workspace(&file).unwrap();
    let expected_cycle = "workflow cycle detected: auth:refresh -> orders:main -> auth:refresh";
    assert_eq!(messages(&ws), vec![expected_cycle]);

    let fixed = workflow(json!({"steps": []}));
    assert!(ws
        .validate_workflow_candidate("orders", "main", &fixed)
        .is_empty());
    assert_eq!(messages(&ws), vec![expected_cycle]);
}

#[test]
fn candidate_validation_reports_an_unknown_service() {
    let root = tempfile::tempdir().unwrap();
    let (ws, _, _) = candidate_workspace(root.path());

    let problems = ws.validate_workflow_candidate("ghost", "main", &workflow(json!({"steps": []})));

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].service, "ghost");
    assert_eq!(problems[0].workflow.as_deref(), Some("main"));
    assert_eq!(problems[0].step, None);
    assert_eq!(problems[0].message, r#"unknown service "ghost""#);
}
