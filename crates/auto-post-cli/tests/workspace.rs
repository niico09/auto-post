//! Black-box tests of the workspace CLI (`validate --workspace`, workspace `run`).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

mod common;

fn auto_post(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_auto-post"))
        .args(args)
        .output()
        .expect("binary runs")
}

fn write_file(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn write_project(root: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("requests")).unwrap();
    std::fs::create_dir_all(dir.join("workflows")).unwrap();
    for (relative, content) in files {
        write_file(&dir.join(relative), content);
    }
    dir
}

fn write_workspace(root: &Path, value: Value) -> PathBuf {
    let path = root.join("auto-post.workspace.json");
    write_file(&path, &serde_json::to_string_pretty(&value).unwrap());
    path
}

fn write_cross_service_projects(root: &Path) {
    write_project(
        root,
        "auth",
        &[
            (
                "requests/login.json",
                r#"{
                    "method": "GET",
                    "url": "{{inputs.base_url}}/auth/login",
                    "inputs": {"base_url": {}},
                    "outputs": {"token": {"from": "body", "path": "$.token"}}
                }"#,
            ),
            (
                "workflows/refresh.json",
                r#"{
                    "steps": [{
                        "id": "l",
                        "request": "login",
                        "with": {"base_url": "{{globals.base_url}}"},
                        "set_global": {"token": "{{steps.l.token}}"}
                    }]
                }"#,
            ),
        ],
    );
    write_project(
        root,
        "orders",
        &[
            (
                "requests/create.json",
                r#"{
                    "method": "POST",
                    "url": "{{inputs.base_url}}/orders/create",
                    "headers": {"Content-Type": "application/json"},
                    "body": {"token": "{{inputs.token}}"},
                    "inputs": {"base_url": {}, "token": {}},
                    "outputs": {"echo": {"from": "body", "path": "$.echo"}}
                }"#,
            ),
            (
                "workflows/main.json",
                r#"{
                    "steps": [
                        {"id": "login", "workflow": "auth:refresh"},
                        {
                            "id": "create",
                            "request": "create",
                            "with": {
                                "base_url": "{{globals.base_url}}",
                                "token": "{{globals.token}}"
                            }
                        }
                    ],
                    "outputs": {"seen": "{{steps.create.echo}}"}
                }"#,
            ),
        ],
    );
}

fn cross_service_server() -> common::TestServer {
    common::spawn_server(2, |_method, path, body| match path {
        "/auth/login" => (200, json!({"token": "from-auth"}).to_string()),
        "/orders/create" => {
            let request: Value = serde_json::from_str(body).unwrap();
            let token = request["token"].as_str().unwrap_or_default();
            (200, json!({"echo": token}).to_string())
        }
        other => (
            404,
            json!({"error": format!("unexpected path {other}")}).to_string(),
        ),
    })
}

fn assert_cross_service_requests(requests: &[common::RecordedRequest]) {
    assert_eq!(
        requests
            .iter()
            .map(|request| format!("{} {}", request.method, request.path))
            .collect::<Vec<_>>(),
        ["GET /auth/login", "POST /orders/create"]
    );
}

#[test]
fn validate_workspace_prints_ok_for_a_clean_workspace() {
    let dir = tempfile::tempdir().unwrap();
    write_project(
        dir.path(),
        "auth",
        &[
            (
                "requests/ping.json",
                r#"{"method":"GET","url":"http://x/ping"}"#,
            ),
            ("workflows/noop.json", r#"{"steps":[]}"#),
        ],
    );
    let file = write_workspace(
        dir.path(),
        json!({
            "version": 1,
            "services": [{"name": "auth", "path": "auth", "hue": 0}]
        }),
    );
    let output = auto_post(&["validate", "--workspace", file.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "OK: 1 service(s), 0 problem(s)\n"
    );
    assert!(
        output.stderr.is_empty(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn validate_workspace_prints_problems_and_exits_non_zero() {
    let dir = tempfile::tempdir().unwrap();
    write_project(
        dir.path(),
        "orders",
        &[
            (
                "requests/ping.json",
                r#"{"method":"GET","url":"http://x/ping"}"#,
            ),
            (
                "workflows/main.json",
                r#"{"steps":[{"id":"s","request":"billing:charge"}]}"#,
            ),
        ],
    );
    let file = write_workspace(
        dir.path(),
        json!({
            "version": 1,
            "services": [{"name": "orders", "path": "orders", "hue": 0}]
        }),
    );
    let output = auto_post(&["validate", "--workspace", file.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout
            .contains("orders/main/s: unknown service \"billing\" in reference \"billing:charge\""),
        "stdout: {stdout}"
    );
}

#[test]
fn dir_and_workspace_are_mutually_exclusive_for_validate_and_run() {
    for args in [
        vec!["validate", "--dir", "p", "--workspace", "w.json"],
        vec![
            "run",
            "main",
            "--dir",
            "p",
            "--workspace",
            "w.json",
            "--service",
            "orders",
        ],
    ] {
        let output = auto_post(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("--dir") && stderr.contains("--workspace"),
            "{args:?}: {stderr}"
        );
    }
}

#[test]
fn env_and_service_flags_require_workspace_mode() {
    for args in [
        vec!["run", "main", "--env", "dev"],
        vec!["run", "main", "--service", "orders"],
    ] {
        let output = auto_post(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("--workspace"), "{args:?}: {stderr}");
    }

    let output = auto_post(&["run", "main", "--workspace", "w.json"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--service"), "{stderr}");
}

#[test]
fn workspace_run_uses_cross_service_refs_and_selected_environment() {
    let dir = tempfile::tempdir().unwrap();
    let server = cross_service_server();
    write_cross_service_projects(dir.path());
    let workspace_url = server.url.clone();
    let file = write_workspace(
        dir.path(),
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 10},
                {"name": "orders", "path": "orders", "hue": 20}
            ],
            "globals": {"base_url": "http://127.0.0.1:1"},
            "environments": {
                "dev": {"base_url": workspace_url},
                "broken": {"base_url": "http://127.0.0.1:1"}
            },
            "defaultEnvironment": "broken"
        }),
    );
    let output = auto_post(&[
        "run",
        "main",
        "--workspace",
        file.to_str().unwrap(),
        "--service",
        "orders",
        "--env",
        "dev",
    ]);
    let requests = server.finish();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed, json!({"seen": "from-auth"}));
    assert_cross_service_requests(&requests);
}

#[test]
fn workspace_run_global_flag_overrides_the_selected_environment() {
    let dir = tempfile::tempdir().unwrap();
    let server = cross_service_server();
    write_cross_service_projects(dir.path());
    let global_override = format!("base_url={}", server.url);
    let file = write_workspace(
        dir.path(),
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 10},
                {"name": "orders", "path": "orders", "hue": 20}
            ],
            "environments": {
                "dev": {"base_url": "http://127.0.0.1:1"}
            },
            "defaultEnvironment": "dev"
        }),
    );
    let output = auto_post(&[
        "run",
        "main",
        "--workspace",
        file.to_str().unwrap(),
        "--service",
        "orders",
        "--env",
        "dev",
        "--global",
        &global_override,
    ]);
    let requests = server.finish();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed, json!({"seen": "from-auth"}));
    assert_cross_service_requests(&requests);
}

#[test]
fn workspace_run_uses_the_default_environment_without_env_flag() {
    let dir = tempfile::tempdir().unwrap();
    let server = cross_service_server();
    write_cross_service_projects(dir.path());
    let workspace_url = server.url.clone();
    let file = write_workspace(
        dir.path(),
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 10},
                {"name": "orders", "path": "orders", "hue": 20}
            ],
            "globals": {"base_url": "http://127.0.0.1:1"},
            "environments": {
                "dev": {"base_url": workspace_url}
            },
            "defaultEnvironment": "dev"
        }),
    );
    let output = auto_post(&[
        "run",
        "main",
        "--workspace",
        file.to_str().unwrap(),
        "--service",
        "orders",
    ]);
    let requests = server.finish();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed, json!({"seen": "from-auth"}));
    assert_cross_service_requests(&requests);
}

#[test]
fn workspace_run_fails_at_a_broken_cross_service_reference_with_exit_code_1() {
    let dir = tempfile::tempdir().unwrap();
    write_project(
        dir.path(),
        "orders",
        &[
            (
                "requests/ping.json",
                r#"{"method":"GET","url":"http://x/ping"}"#,
            ),
            (
                "workflows/main.json",
                r#"{"steps":[{"id":"s","request":"billing:charge"}]}"#,
            ),
        ],
    );
    let file = write_workspace(
        dir.path(),
        json!({
            "version": 1,
            "services": [{"name": "orders", "path": "orders", "hue": 0}]
        }),
    );
    let output = auto_post(&[
        "run",
        "main",
        "--workspace",
        file.to_str().unwrap(),
        "--service",
        "orders",
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unknown service \"billing\" in reference \"billing:charge\""),
        "stderr: {stderr}"
    );
}

#[test]
fn dir_mode_run_still_works() {
    let dir = tempfile::tempdir().unwrap();
    let server = common::spawn_server(1, |_method, path, _body| {
        if path == "/hello" {
            (200, json!({"msg": "hi"}).to_string())
        } else {
            (404, json!({"error": "unexpected"}).to_string())
        }
    });
    let project = write_project(
        dir.path(),
        "project",
        &[
            (
                "requests/hello.json",
                r#"{
                    "method": "GET",
                    "url": "{{inputs.base_url}}/hello",
                    "inputs": {"base_url": {}},
                    "outputs": {"msg": {"from": "body", "path": "$.msg"}}
                }"#,
            ),
            (
                "workflows/main.json",
                r#"{
                    "steps": [{
                        "id": "hello",
                        "request": "hello",
                        "with": {"base_url": "{{globals.base_url}}"}
                    }],
                    "outputs": {"msg": "{{steps.hello.msg}}"}
                }"#,
            ),
            ("globals.json", &json!({"base_url": server.url}).to_string()),
        ],
    );
    let output = auto_post(&["run", "main", "--dir", project.to_str().unwrap()]);
    let requests = server.finish();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed, json!({"msg": "hi"}));
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].path, "/hello");
}
