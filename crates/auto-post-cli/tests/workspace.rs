//! Black-box tests of the workspace CLI (`validate --workspace`, workspace `run`).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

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
