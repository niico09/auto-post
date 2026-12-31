//! Runner tests using a scripted fake [`HttpClient`] (no network).

use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use super::*;
use crate::http::{HttpError, HttpRequest, HttpResponse, RequestBody};

type Handler = Box<dyn FnMut(&HttpRequest) -> HttpResponse + Send>;

/// Fake transport: answers with a closure and records every request.
pub(super) struct FakeHttp {
    handler: Mutex<Handler>,
    requests: Mutex<Vec<HttpRequest>>,
}

impl FakeHttp {
    pub(super) fn new(handler: impl FnMut(&HttpRequest) -> HttpResponse + Send + 'static) -> Self {
        Self {
            handler: Mutex::new(Box::new(handler)),
            requests: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn requests(&self) -> Vec<HttpRequest> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait]
impl HttpClient for FakeHttp {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        let response = (self.handler.lock().unwrap())(&request);
        self.requests.lock().unwrap().push(request);
        Ok(response)
    }
}

pub(super) fn reply(status: u16, body: Value) -> HttpResponse {
    HttpResponse::new(status, [], body.to_string())
}

/// JSON body of a recorded request (workflow requests always send JSON).
pub(super) fn json_of(request: &HttpRequest) -> Value {
    match request.body.clone().unwrap() {
        RequestBody::Json(value) => value,
        RequestBody::Text(text) => Value::String(text),
    }
}

pub(super) fn project(requests: Value, workflows: Value) -> Project {
    Project::from_parts(
        serde_json::from_value(requests).unwrap(),
        serde_json::from_value(workflows).unwrap(),
        Map::new(),
    )
    .unwrap()
}

pub(super) fn object(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn sample_requests() -> Value {
    json!({
        "create_user": {
            "method": "POST", "url": "http://api/users",
            "body": {"name": "{{inputs.name}}"},
            "inputs": {"name": {}},
            "outputs": {"id": {"from": "body", "path": "$.id"}}
        },
        "get_user": {
            "method": "GET", "url": "http://api/users/{{inputs.id}}",
            "inputs": {"id": {}},
            "outputs": {"name": {"from": "body", "path": "$.name"}}
        }
    })
}

fn user_server() -> FakeHttp {
    FakeHttp::new(|request| {
        if request.url.ends_with("/users") {
            reply(201, json!({"id": 42}))
        } else {
            reply(200, json!({"name": "ada"}))
        }
    })
}

#[tokio::test]
async fn chains_steps_through_step_outputs_and_keeps_types() {
    let project = project(
        sample_requests(),
        json!({"main": {
            "inputs": {"name": {}},
            "steps": [
                {"id": "create", "request": "create_user", "with": {"name": "{{inputs.name}}"}},
                {"id": "fetch", "request": "get_user", "with": {"id": "{{steps.create.id}}"}}
            ],
            "outputs": {"user_id": "{{steps.create.id}}", "name": "{{steps.fetch.name}}"}
        }}),
    );
    let http = user_server();
    let outputs = Runner::new(&project, &http)
        .run("main", object(json!({"name": "ada"})), &mut Map::new())
        .await
        .unwrap();

    assert_eq!(outputs, object(json!({"user_id": 42, "name": "ada"})));
    let requests = http.requests();
    assert_eq!(
        requests[0].body,
        Some(RequestBody::Json(json!({"name": "ada"})))
    );
    assert_eq!(requests[1].url, "http://api/users/42");
}

#[tokio::test]
async fn sends_a_single_request_with_defaults_templates_and_any_status() {
    let project = project(
        json!({
            "ping": {
                "method": "POST",
                "url": "http://api/items/{{inputs.id}}?page={{inputs.page}}",
                "headers": {"Authorization": "Bearer {{inputs.token}}"},
                "body": {"id": "{{inputs.id}}"},
                "inputs": {"id": {}, "token": {}, "page": {"default": 1}}
            }
        }),
        json!({}),
    );
    let http = FakeHttp::new(|_request| {
        HttpResponse::new(
            201,
            [("X-Test".to_owned(), "yes".to_owned())],
            "{\"ok\":true}",
        )
    });

    let response = Runner::new(&project, &http)
        .send_request("ping", object(json!({"id": 7, "token": "secret"})))
        .await
        .unwrap();

    assert_eq!(response.status(), 201);
    assert_eq!(response.json_body().unwrap(), json!({"ok": true}));
    let requests = http.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, "http://api/items/7?page=1");
    assert_eq!(requests[0].body, Some(RequestBody::Json(json!({"id": 7}))));
    assert_eq!(
        requests[0].headers.get("Authorization").map(String::as_str),
        Some("Bearer secret")
    );

    let missing = Runner::new(&project, &http)
        .send_request("ping", object(json!({"id": 7})))
        .await
        .unwrap_err();
    assert!(matches!(missing, RunError::MissingInput { input, .. } if input == "token"));

    let unknown = Runner::new(&project, &http)
        .send_request("nope", Map::new())
        .await
        .unwrap_err();
    assert!(matches!(unknown, RunError::UnknownRequest(name) if name == "nope"));

    let unknown_input = Runner::new(&project, &http)
        .send_request(
            "ping",
            object(json!({"id": 7, "token": "t", "extra": true})),
        )
        .await
        .unwrap_err();
    assert!(matches!(unknown_input, RunError::UnknownInput { .. }));
}

#[tokio::test]
async fn single_request_in_workspace_uses_the_entry_service() {
    let (_dir, workspace) = load_fixture(
        &[
            (
                "orders/requests/place.json",
                r#"{"method":"GET","url":"http://orders/{{inputs.id}}","inputs":{"id":{}}}"#,
            ),
            ("orders/workflows/noop.json", r#"{"steps":[]}"#),
            (
                "auth/requests/ping.json",
                r#"{"method":"GET","url":"http://auth/ping"}"#,
            ),
            ("auth/workflows/noop.json", r#"{"steps":[]}"#),
        ],
        two_services(),
    );
    let http = FakeHttp::new(|_| reply(200, json!({"ok": true})));

    Runner::new_workspace(&workspace, "orders", &http)
        .send_request("place", object(json!({"id": 5})))
        .await
        .unwrap();
    let requests = http.requests();
    assert_eq!(requests[0].url, "http://orders/5");

    // Unknown requests are qualified with the entry service in workspace mode.
    let err = Runner::new_workspace(&workspace, "orders", &http)
        .send_request("ghost", Map::new())
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        r#"unknown request "ghost" in service "orders""#
    );
}

#[tokio::test]
async fn locals_globals_and_step_extract_are_available_to_bindings() {
    let project = project(
        json!({"echo": {
            "method": "POST", "url": "http://api/echo",
            "body": {"v": "{{inputs.v}}"},
            "inputs": {"v": {}},
            "outputs": {"echoed": {"from": "body", "path": "$.v"}}
        }}),
        json!({"main": {
            "locals": {"prefix": "{{globals.env}}-x"},
            "steps": [
                {"id": "a", "request": "echo", "with": {"v": "{{locals.prefix}}"},
                 "extract": {"status": {"from": "status"}}},
                {"id": "b", "request": "echo", "with": {"v": "{{steps.a.status}}"}}
            ],
            "outputs": {"first": "{{steps.a.echoed}}", "second": "{{steps.b.echoed}}"}
        }}),
    );
    let http = FakeHttp::new(|request| reply(200, json_of(request)));
    let mut globals = object(json!({"env": "dev"}));
    let outputs = Runner::new(&project, &http)
        .run("main", Map::new(), &mut globals)
        .await
        .unwrap();
    assert_eq!(outputs, object(json!({"first": "dev-x", "second": 200})));
}

#[tokio::test]
async fn requests_cannot_read_globals_directly() {
    let project = project(
        json!({"leaky": {"method": "GET", "url": "http://api/{{globals.secret}}"}}),
        json!({"main": {"steps": [{"id": "s", "request": "leaky"}]}}),
    );
    let http = FakeHttp::new(|_| reply(200, json!({})));
    let err = Runner::new(&project, &http)
        .run("main", Map::new(), &mut object(json!({"secret": "x"})))
        .await
        .unwrap_err();
    assert!(matches!(
        err.root_cause(),
        RunError::Template(crate::template::TemplateError::UnknownScope { .. })
    ));
    assert!(http.requests().is_empty());
}

#[tokio::test]
async fn nested_workflow_gets_explicit_inputs_and_returns_declared_outputs_only() {
    let project = project(
        sample_requests(),
        json!({
            "make_user": {
                "inputs": {"who": {}},
                "steps": [{"id": "c", "request": "create_user", "with": {"name": "{{inputs.who}}"}}],
                "outputs": {"id": "{{steps.c.id}}"}
            },
            "main": {"steps": [
                {"id": "sub", "workflow": "make_user", "with": {"who": "grace"}},
                {"id": "fetch", "request": "get_user", "with": {"id": "{{steps.sub.id}}"}}
            ], "outputs": {"name": "{{steps.fetch.name}}"}}
        }),
    );
    let http = user_server();
    let outputs = Runner::new(&project, &http)
        .run("main", Map::new(), &mut Map::new())
        .await
        .unwrap();
    assert_eq!(outputs, object(json!({"name": "ada"})));
    assert_eq!(
        http.requests()[0].body,
        Some(RequestBody::Json(json!({"name": "grace"})))
    );
}

#[tokio::test]
async fn nested_runs_have_isolated_locals_and_steps_but_share_globals() {
    let project = project(
        sample_requests(),
        json!({
            "child": {
                "locals": {"mine": "child-local"},
                "steps": [
                    {"id": "c", "request": "create_user", "with": {"name": "{{locals.mine}}"},
                     "set_global": {"seen": "{{steps.c.id}}"}}
                ]
            },
            "main": {
                "locals": {"mine": "parent-local"},
                "steps": [
                    {"id": "sub", "workflow": "child"},
                    {"id": "leak", "request": "create_user", "with": {"name": "{{steps.c.id}}"}}
                ]
            }
        }),
    );
    let http = user_server();
    let mut globals = Map::new();
    let err = Runner::new(&project, &http)
        .run("main", Map::new(), &mut globals)
        .await
        .unwrap_err();
    // The child's step `c` is not visible in the parent.
    assert!(matches!(
        err.root_cause(),
        RunError::Template(crate::template::TemplateError::Missing { path }) if path == "steps.c.id"
    ));
    // ...but the global set by the child is shared.
    assert_eq!(globals.get("seen"), Some(&json!(42)));
    assert_eq!(
        http.requests()[0].body,
        Some(RequestBody::Json(json!({"name": "child-local"})))
    );
}

#[tokio::test]
async fn same_request_in_two_workflows_with_different_bindings_stays_independent() {
    let project = project(
        json!({"echo": {
            "method": "POST", "url": "http://api/echo/{{inputs.kind}}",
            "body": {"v": "{{inputs.v}}"},
            "inputs": {"v": {}, "kind": {"default": "plain"}},
            "outputs": {"v": {"from": "body", "path": "$.v"}}
        }}),
        json!({
            "wf_a": {"steps": [{"id": "e", "request": "echo", "with": {"v": "alpha"}}],
                     "outputs": {"out": "{{steps.e.v}}"}},
            "wf_b": {"steps": [{"id": "e", "request": "echo", "with": {"v": 2, "kind": "special"}}],
                     "outputs": {"out": "{{steps.e.v}}"}}
        }),
    );
    let http = FakeHttp::new(|request| reply(200, json_of(request)));
    let runner = Runner::new(&project, &http);
    let out_a = runner
        .run("wf_a", Map::new(), &mut Map::new())
        .await
        .unwrap();
    let out_b = runner
        .run("wf_b", Map::new(), &mut Map::new())
        .await
        .unwrap();
    let out_a_again = runner
        .run("wf_a", Map::new(), &mut Map::new())
        .await
        .unwrap();

    assert_eq!(out_a, object(json!({"out": "alpha"})));
    assert_eq!(out_b, object(json!({"out": 2})));
    assert_eq!(out_a_again, out_a);
    let requests = http.requests();
    assert_eq!(requests[0].url, "http://api/echo/plain");
    assert_eq!(
        requests[0].body,
        Some(RequestBody::Json(json!({"v": "alpha"})))
    );
    assert_eq!(requests[1].url, "http://api/echo/special");
    assert_eq!(requests[1].body, Some(RequestBody::Json(json!({"v": 2}))));
}

#[tokio::test]
async fn top_level_input_contract_is_enforced() {
    let project = project(
        sample_requests(),
        json!({"main": {"inputs": {"name": {}}, "steps": []}}),
    );
    let http = user_server();
    let runner = Runner::new(&project, &http);
    let missing = runner.run("main", Map::new(), &mut Map::new()).await;
    assert!(matches!(missing, Err(RunError::MissingInput { input, .. }) if input == "name"));
    let unknown = runner
        .run(
            "main",
            object(json!({"name": "a", "zzz": 1})),
            &mut Map::new(),
        )
        .await;
    assert!(matches!(unknown, Err(RunError::UnknownInput { input, .. }) if input == "zzz"));
    let ghost = runner.run("ghost", Map::new(), &mut Map::new()).await;
    assert!(matches!(ghost, Err(RunError::UnknownWorkflow(_))));
}

#[tokio::test]
async fn unexpected_status_without_recovery_fails_with_step_context() {
    let project = project(
        sample_requests(),
        json!({"main": {"steps": [{"id": "s", "request": "get_user", "with": {"id": 1}}]}}),
    );
    let http = FakeHttp::new(|_| reply(500, json!({})));
    let err = Runner::new(&project, &http)
        .run("main", Map::new(), &mut Map::new())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("workflow `main`, step `s`"));
    assert!(matches!(
        err.root_cause(),
        RunError::UnexpectedStatus { status: 500, .. }
    ));
}

fn recovery_project(max: u32) -> Project {
    project(
        json!({
            "login": {
                "method": "POST", "url": "http://api/login",
                "outputs": {"token": {"from": "body", "path": "$.token"}}
            },
            "profile": {
                "method": "GET", "url": "http://api/me",
                "headers": {"Authorization": "Bearer {{inputs.token}}"},
                "inputs": {"token": {}},
                "outputs": {"name": {"from": "body", "path": "$.name"}}
            }
        }),
        json!({
            "relogin": {"steps": [
                {"id": "do_login", "request": "login",
                 "set_global": {"token": "{{steps.do_login.token}}"}}
            ]},
            "main": {"steps": [
                {"id": "me", "request": "profile", "with": {"token": "{{globals.token}}"},
                 "on_status": {"401": {"run": "relogin", "then": "retry", "max": max}}},
                {"id": "again", "request": "profile", "with": {"token": "{{globals.token}}"}}
            ], "outputs": {"name": "{{steps.again.name}}"}}
        }),
    )
}

fn auth_server() -> FakeHttp {
    FakeHttp::new(|request| {
        if request.url.ends_with("/login") {
            return reply(200, json!({"token": "fresh"}));
        }
        match request.headers.get("Authorization").map(String::as_str) {
            Some("Bearer fresh") => reply(200, json!({"name": "ada"})),
            _ => reply(401, json!({"error": "expired"})),
        }
    })
}

#[tokio::test]
async fn status_401_runs_login_updates_global_token_and_retries_the_step() {
    let project = recovery_project(1);
    let http = auth_server();
    let mut globals = object(json!({"token": "stale"}));
    let outputs = Runner::new(&project, &http)
        .run("main", Map::new(), &mut globals)
        .await
        .unwrap();

    assert_eq!(outputs, object(json!({"name": "ada"})));
    assert_eq!(globals.get("token"), Some(&json!("fresh")));
    let seen: Vec<_> = http
        .requests()
        .iter()
        .map(|r| {
            (
                r.url.clone(),
                r.headers.get("Authorization").cloned().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            ("http://api/me".to_owned(), "Bearer stale".to_owned()),
            ("http://api/login".to_owned(), String::new()),
            ("http://api/me".to_owned(), "Bearer fresh".to_owned()),
            // The following step continues with the refreshed token, no relogin.
            ("http://api/me".to_owned(), "Bearer fresh".to_owned()),
        ]
    );
}

#[tokio::test]
async fn exceeding_max_recoveries_is_a_clear_error() {
    let project = recovery_project(2);
    let http = FakeHttp::new(|request| {
        if request.url.ends_with("/login") {
            reply(200, json!({"token": "still-bad"}))
        } else {
            reply(401, json!({}))
        }
    });
    let err = Runner::new(&project, &http)
        .run("main", Map::new(), &mut object(json!({"token": "x"})))
        .await
        .unwrap_err();

    assert!(matches!(
        err.root_cause(),
        RunError::RecoveryExhausted { status: 401, max: 2, run, .. } if run == "relogin"
    ));
    let logins = http
        .requests()
        .iter()
        .filter(|r| r.url.ends_with("/login"))
        .count();
    assert_eq!(logins, 2);
    assert!(err.to_string().contains("2 recovery attempt(s)"));
}

#[tokio::test]
async fn failing_recovery_workflow_is_reported_as_recovery_failure() {
    let project = recovery_project(1);
    let http = FakeHttp::new(|request| {
        if request.url.ends_with("/login") {
            reply(500, json!({}))
        } else {
            reply(401, json!({}))
        }
    });
    let err = Runner::new(&project, &http)
        .run("main", Map::new(), &mut object(json!({"token": "x"})))
        .await
        .unwrap_err();
    assert!(matches!(
        err.root_cause(),
        RunError::UnexpectedStatus { status: 500, .. }
    ));
    assert!(err.to_string().contains("recovery workflow `relogin`"));
}

#[tokio::test]
async fn statuses_without_a_policy_are_not_recovered() {
    let project = recovery_project(1);
    let http = FakeHttp::new(|_| reply(403, json!({})));
    let err = Runner::new(&project, &http)
        .run("main", Map::new(), &mut object(json!({"token": "x"})))
        .await
        .unwrap_err();
    assert!(matches!(
        err.root_cause(),
        RunError::UnexpectedStatus { status: 403, .. }
    ));
    assert_eq!(http.requests().len(), 1);
}

/// Builds a workspace on disk from `files` (paths relative to the workspace
/// root) and its `auto-post.workspace.json` value.
fn load_fixture(
    files: &[(&str, &str)],
    workspace: Value,
) -> (tempfile::TempDir, crate::workspace::Workspace) {
    let dir = tempfile::tempdir().unwrap();
    for (relative, content) in files {
        let path = dir.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let file = dir.path().join(crate::workspace::WORKSPACE_FILE_NAME);
    std::fs::write(&file, serde_json::to_string(&workspace).unwrap()).unwrap();
    let loaded = crate::workspace::load_workspace(&file).unwrap();
    (dir, loaded)
}

fn two_services() -> Value {
    json!({
        "version": 1,
        "services": [
            {"name": "auth", "path": "auth", "hue": 0},
            {"name": "orders", "path": "orders", "hue": 1}
        ]
    })
}

#[tokio::test]
async fn cross_service_workflow_steps_share_globals_and_resolve_in_their_own_service() {
    let (_dir, workspace) = load_fixture(
        &[
            (
                "auth/requests/login.json",
                r#"{"method":"GET","url":"http://auth/login",
                    "outputs":{"tok":{"from":"body","path":"$.token"}}}"#,
            ),
            (
                "auth/workflows/refresh.json",
                r#"{"steps":[{"id":"l","request":"login",
                    "set_global":{"token":"{{steps.l.tok}}"}}]}"#,
            ),
            (
                "orders/requests/create.json",
                r#"{"method":"POST","url":"http://orders/create",
                    "body":{"token":"{{inputs.token}}"},"inputs":{"token":{}}}"#,
            ),
            (
                "orders/workflows/main.json",
                r#"{"steps":[
                    {"id":"login","workflow":"auth:refresh"},
                    {"id":"create","request":"create","with":{"token":"{{globals.token}}"}}
                ]}"#,
            ),
        ],
        two_services(),
    );
    let http = FakeHttp::new(|request| {
        if request.url.ends_with("/login") {
            reply(200, json!({"token": "abc"}))
        } else {
            reply(200, json!({"ok": true}))
        }
    });

    let outputs = Runner::new_workspace(&workspace, "orders", &http)
        .run("main", Map::new(), &mut Map::new())
        .await
        .unwrap();
    assert!(outputs.is_empty());
    let requests = http.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].url, "http://auth/login");
    assert_eq!(requests[1].url, "http://orders/create");
    assert_eq!(json_of(&requests[1]), json!({"token": "abc"}));
}

#[tokio::test]
async fn recovery_workflow_can_live_in_another_service() {
    let (_dir, workspace) = load_fixture(
        &[
            (
                "auth/requests/login.json",
                r#"{"method":"GET","url":"http://auth/login"}"#,
            ),
            (
                "auth/workflows/refresh.json",
                r#"{"steps":[{"id":"l","request":"login"}]}"#,
            ),
            (
                "orders/requests/create.json",
                r#"{"method":"GET","url":"http://orders/create"}"#,
            ),
            (
                "orders/workflows/main.json",
                r#"{"steps":[
                    {"id":"c","request":"create","on_status":{"401":{"run":"auth:refresh"}}}
                ]}"#,
            ),
        ],
        two_services(),
    );
    let mut attempts = 0;
    let http = FakeHttp::new(move |request| {
        if request.url.ends_with("/login") {
            reply(200, json!({}))
        } else {
            attempts += 1;
            if attempts == 1 {
                reply(401, json!({}))
            } else {
                reply(200, json!({"ok": true}))
            }
        }
    });

    Runner::new_workspace(&workspace, "orders", &http)
        .run("main", Map::new(), &mut Map::new())
        .await
        .unwrap();
    let requests = http.requests();
    assert_eq!(
        requests.iter().map(|r| r.url.as_str()).collect::<Vec<_>>(),
        vec![
            "http://orders/create",
            "http://auth/login",
            "http://orders/create"
        ]
    );
}

#[tokio::test]
async fn broken_cross_service_references_fail_at_run_time() {
    let (_dir, workspace) = load_fixture(
        &[
            (
                "auth/requests/ping.json",
                r#"{"method":"GET","url":"http://auth/ping"}"#,
            ),
            ("auth/workflows/noop.json", r#"{"steps":[]}"#),
            (
                "legacy/requests/ping.json",
                r#"{"method":"GET","url":"http://legacy/ping"}"#,
            ),
            ("legacy/workflows/noop.json", r#"{"steps":[]}"#),
            (
                "orders/requests/ping.json",
                r#"{"method":"GET","url":"http://orders/ping"}"#,
            ),
            (
                "orders/workflows/disabled.json",
                r#"{"steps":[{"id":"s","request":"legacy:ping"}]}"#,
            ),
            (
                "orders/workflows/ghost_svc.json",
                r#"{"steps":[{"id":"s","request":"billing:charge"}]}"#,
            ),
            (
                "orders/workflows/ghost_target.json",
                r#"{"steps":[{"id":"s","request":"auth:nope"}]}"#,
            ),
            ("orders/workflows/noop.json", r#"{"steps":[]}"#),
        ],
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 0},
                {"name": "legacy", "path": "legacy", "hue": 1, "enabled": false},
                {"name": "orders", "path": "orders", "hue": 2}
            ]
        }),
    );
    let http = FakeHttp::new(|_| reply(200, json!({})));

    let cases = [
        (
            "disabled",
            r#"service "legacy" is disabled (reference "legacy:ping")"#,
        ),
        (
            "ghost_svc",
            r#"unknown service "billing" in reference "billing:charge""#,
        ),
        (
            "ghost_target",
            r#"unknown request "nope" in service "auth""#,
        ),
    ];
    for (workflow, expected) in cases {
        let err = Runner::new_workspace(&workspace, "orders", &http)
            .run(workflow, Map::new(), &mut Map::new())
            .await
            .unwrap_err();
        assert_eq!(err.root_cause().to_string(), expected, "{workflow}");
    }

    let err = Runner::new_workspace(&workspace, "ghost", &http)
        .run("main", Map::new(), &mut Map::new())
        .await
        .unwrap_err();
    assert_eq!(
        err.root_cause().to_string(),
        r#"unknown service "ghost" in reference "main""#
    );

    // A disabled entry service is rejected even when the workflow is
    // qualified to another service.
    let err = Runner::new_workspace(&workspace, "legacy", &http)
        .run("orders:noop", Map::new(), &mut Map::new())
        .await
        .unwrap_err();
    assert_eq!(
        err.root_cause().to_string(),
        r#"service "legacy" is disabled (reference "orders:noop")"#
    );
}

#[tokio::test]
async fn cyclic_workflows_fail_with_a_controlled_error() {
    let (_dir, workspace) = load_fixture(
        &[
            (
                "auth/requests/ping.json",
                r#"{"method":"GET","url":"http://auth/ping"}"#,
            ),
            (
                "auth/workflows/a.json",
                r#"{"steps":[{"id":"to_b","workflow":"b"}]}"#,
            ),
            (
                "auth/workflows/b.json",
                r#"{"steps":[{"id":"to_a","workflow":"a"}]}"#,
            ),
            (
                "auth/workflows/loop.json",
                r#"{"steps":[{"id":"back","workflow":"orders:main"}]}"#,
            ),
            (
                "orders/requests/ping.json",
                r#"{"method":"GET","url":"http://orders/ping"}"#,
            ),
            (
                "orders/workflows/main.json",
                r#"{"steps":[{"id":"to_auth","workflow":"auth:loop"}]}"#,
            ),
        ],
        two_services(),
    );
    let http = FakeHttp::new(|_| reply(200, json!({})));

    let err = Runner::new_workspace(&workspace, "auth", &http)
        .run("a", Map::new(), &mut Map::new())
        .await
        .unwrap_err();
    assert!(matches!(err.root_cause(), RunError::WorkflowCycle { .. }));
    assert_eq!(
        err.root_cause().to_string(),
        "workflow cycle detected: auth:a -> auth:b -> auth:a"
    );

    let err = Runner::new_workspace(&workspace, "orders", &http)
        .run("main", Map::new(), &mut Map::new())
        .await
        .unwrap_err();
    assert!(matches!(err.root_cause(), RunError::WorkflowCycle { .. }));
    assert_eq!(
        err.root_cause().to_string(),
        "workflow cycle detected: orders:main -> auth:loop -> orders:main"
    );
    assert!(http.requests().is_empty());
}

#[tokio::test]
async fn self_qualified_references_resolve_in_the_current_service() {
    let (_dir, workspace) = load_fixture(
        &[
            (
                "auth/requests/ping.json",
                r#"{"method":"GET","url":"http://auth/ping"}"#,
            ),
            ("auth/workflows/noop.json", r#"{"steps":[]}"#),
            (
                "orders/requests/create.json",
                r#"{"method":"GET","url":"http://orders/create"}"#,
            ),
            (
                "orders/workflows/helper.json",
                r#"{"steps":[{"id":"h","request":"orders:create"}]}"#,
            ),
            (
                "orders/workflows/main.json",
                r#"{"steps":[
                    {"id":"local_req","request":"orders:create"},
                    {"id":"local_wf","workflow":"orders:helper"}
                ]}"#,
            ),
        ],
        two_services(),
    );
    assert!(
        workspace.problems().is_empty(),
        "{:?}",
        workspace.problems()
    );

    let http = FakeHttp::new(|_| reply(200, json!({"ok": true})));
    Runner::new_workspace(&workspace, "orders", &http)
        .run("main", Map::new(), &mut Map::new())
        .await
        .unwrap();
    let urls: Vec<String> = http.requests().into_iter().map(|r| r.url).collect();
    assert_eq!(urls, vec!["http://orders/create", "http://orders/create"]);
}

#[tokio::test]
async fn target_service_globals_file_is_not_merged_mid_run() {
    let (_dir, workspace) = load_fixture(
        &[
            (
                "orders/requests/create.json",
                r#"{"method":"GET","url":"http://orders/create"}"#,
            ),
            (
                "orders/workflows/main.json",
                r#"{"steps":[{"id":"call","workflow":"auth:refresh"}]}"#,
            ),
            ("orders/globals.json", r#"{"order_only":"o"}"#),
            (
                "auth/requests/login.json",
                r#"{"method":"GET","url":"http://auth/login"}"#,
            ),
            (
                "auth/workflows/refresh.json",
                r#"{"steps":[{"id":"l","request":"login",
                    "set_global":{"seen_shared":"{{globals.shared}}"}}]}"#,
            ),
            ("auth/globals.json", r#"{"auth_only":"a","shared":"auth"}"#),
        ],
        json!({
            "version": 1,
            "services": [
                {"name": "auth", "path": "auth", "hue": 0},
                {"name": "orders", "path": "orders", "hue": 1}
            ],
            "globals": {"shared": "workspace"}
        }),
    );
    let http = FakeHttp::new(|_| reply(200, json!({})));
    let mut globals = workspace.initial_globals("orders", None).unwrap();
    Runner::new_workspace(&workspace, "orders", &http)
        .run("main", Map::new(), &mut globals)
        .await
        .unwrap();
    assert_eq!(globals.get("shared"), Some(&json!("workspace")));
    assert_eq!(globals.get("seen_shared"), Some(&json!("workspace")));
    assert_eq!(globals.get("order_only"), Some(&json!("o")));
    assert_eq!(globals.get("auth_only"), None);
}
