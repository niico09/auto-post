//! Black-box tests of `auto-post collection run/export` (local TCP server, no
//! external network).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread;

use serde_json::Value;

fn example_collection() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/postman/demo.postman_collection.json")
}

fn auto_post(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_auto-post"))
        .args(args)
        .output()
        .expect("binary runs")
}

fn read_http_request(stream: &mut std::net::TcpStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).unwrap();
        if n == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buffer).into_owned();
        if let Some(head_end) = text.find("\r\n\r\n") {
            let length = text[..head_end]
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            if buffer.len() >= head_end + 4 + length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

/// Local server answering `count` HTTP/1.1 requests with `body`, closing each
/// connection so every request opens a fresh one.
fn serve(
    count: usize,
    status: u16,
    body: &'static str,
) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut received = Vec::new();
        for _ in 0..count {
            let (mut stream, _) = listener.accept().unwrap();
            received.push(read_http_request(&mut stream));
            let response = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
        }
        received
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn export_writes_canonical_v21_json_to_stdout_and_output_file() {
    let collection = example_collection();
    let path = collection.to_str().unwrap();
    let output = auto_post(&["collection", "export", path]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let exported: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        exported["info"]["schema"],
        "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
    );
    assert_eq!(exported["info"]["name"], "auto-post Postman demo");
    assert_eq!(exported["item"][0]["name"], "Demo API");
    assert!(!exported["item"].as_array().unwrap().is_empty());

    let dir = tempfile::tempdir().unwrap();
    let out_path = dir.path().join("exported.json");
    let output = auto_post(&[
        "collection",
        "export",
        path,
        "--output",
        out_path.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
    let from_file: Value =
        serde_json::from_str(&std::fs::read_to_string(&out_path).unwrap()).unwrap();
    assert_eq!(from_file, exported);
}

#[test]
fn export_reports_invalid_collections_with_exit_code_1() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.json");
    std::fs::write(&bad, r#"{"info":{}}"#).unwrap();
    let output = auto_post(&["collection", "export", bad.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("error:"), "stderr: {stderr}");
    assert!(
        stderr.contains("info.name: missing field"),
        "stderr: {stderr}"
    );
}

#[test]
fn run_reports_tests_variables_and_redacts_secrets_end_to_end() {
    let (base_url, server) = serve(2, 200, r#"{"token":"abc","name":"demo"}"#);
    let dir = tempfile::tempdir().unwrap();
    let collection = dir.path().join("collection.json");
    std::fs::write(
        &collection,
        serde_json::json!({
            "info": {"name": "cli-demo", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
            "item": [
                {
                    "name": "Auth",
                    "item": [{
                        "name": "login",
                        "event": [{
                            "listen": "test",
                            "script": {"type": "text/javascript", "exec": [
                                "pm.test('login ok', function () {",
                                "  pm.expect(pm.response.json().token).to.equal('abc');",
                                "  pm.environment.set('token', pm.response.json().token);",
                                "});"
                            ]}
                        }],
                        "x-auto-post-assertions": [{"type": "status_equals", "value": 200}],
                        "request": {
                            "method": "POST",
                            "header": [{"key": "Content-Type", "value": "application/json"}],
                            "body": {"mode": "raw", "raw": "{\"user\":\"{{user}}\"}", "options": {"raw": {"language": "json"}}},
                            "url": "{{base_url}}/login"
                        }
                    }]
                },
                {
                    "name": "profile",
                    "request": {
                        "method": "GET",
                        "url": "{{base_url}}/profile?token={{token}}&k={{api_secret}}"
                    },
                    "x-auto-post-assertions": [
                        {"type": "status_equals", "value": 200},
                        {"type": "json_exists", "path": "$.name"}
                    ]
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let environment = dir.path().join("dev.json");
    std::fs::write(
        &environment,
        serde_json::json!({
            "name": "dev",
            "values": [
                {"key": "base_url", "value": base_url, "type": "default", "enabled": true},
                {"key": "user", "value": "ada", "type": "default", "enabled": true},
                {"key": "token", "value": "stale", "type": "default", "enabled": true},
                {"key": "api_secret", "value": "s3cr3t", "type": "secret", "enabled": true}
            ],
            "_postman_variable_scope": "environment"
        })
        .to_string(),
    )
    .unwrap();

    let output = auto_post(&[
        "collection",
        "run",
        collection.to_str().unwrap(),
        "--environment",
        environment.to_str().unwrap(),
        "--verbose",
    ]);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "stderr: {stderr}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["collection"], "cli-demo");
    assert_eq!(report["passed"], 2);
    assert_eq!(report["failed"], 0);
    assert_eq!(report["items"][0]["name"], "login");
    assert_eq!(
        report["items"][0]["path"],
        serde_json::json!(["Auth", "login"])
    );
    assert_eq!(report["items"][0]["passed"], true);
    let login_tests = report["items"][0]["tests"].as_array().unwrap();
    let names: Vec<&str> = login_tests
        .iter()
        .map(|test| test["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["status equals 200", "login ok"]);
    assert!(login_tests.iter().all(|test| test["passed"] == true));
    assert_eq!(report["items"][1]["passed"], true);
    assert_eq!(report["items"][1]["response"]["status"], 200);

    // The secret is redacted in the report URL and in verbose logs.
    let second_url = report["items"][1]["url"].as_str().unwrap();
    assert_eq!(
        second_url,
        format!("{base_url}/profile?token=abc&k=***"),
        "url: {second_url}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("s3cr3t"));
    assert!(stderr.contains("-> POST "), "stderr: {stderr}");
    assert!(stderr.contains("token=abc&k=***"), "stderr: {stderr}");
    assert!(!stderr.contains("s3cr3t"), "stderr: {stderr}");

    // The real requests sent by the binary carried the real values.
    let received = server.join().unwrap();
    assert!(received[0].starts_with("POST /login "), "{}", received[0]);
    assert!(received[0].contains(r#"{"user":"ada"}"#), "{}", received[0]);
    assert!(
        received[1].starts_with("GET /profile?token=abc&k=s3cr3t "),
        "{}",
        received[1]
    );
}

#[test]
fn run_exits_1_and_still_prints_report_when_items_fail() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let dir = tempfile::tempdir().unwrap();
    let collection = dir.path().join("collection.json");
    std::fs::write(
        &collection,
        serde_json::json!({
            "info": {"name": "fail", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
            "item": [{
                "name": "dead",
                "request": {"method": "GET", "url": format!("http://{addr}/nope")},
                "x-auto-post-assertions": [{"type": "status_equals", "value": 200}]
            }]
        })
        .to_string(),
    )
    .unwrap();
    let output = auto_post(&["collection", "run", collection.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).trim().is_empty(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["passed"], 0);
    assert_eq!(report["failed"], 1);
    let item = &report["items"][0];
    assert_eq!(item["passed"], false);
    assert!(item["error"].as_str().unwrap().contains("failed"), "{item}");
    assert_eq!(item["response"], Value::Null);
    assert!(item["tests"].as_array().unwrap().is_empty());
}

