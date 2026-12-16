//! End-to-end collection runner tests over a fake transport (no network).

use std::collections::BTreeMap;
use std::sync::Mutex;

use async_trait::async_trait;
use auto_post_collection::environment::Environment;
use auto_post_collection::error::RunError;
use auto_post_collection::model::{
    Assertion, Auth, Body, Collection, Folder, Header, Item, KeyValue, RequestItem, Scripts,
    Variable,
};
use auto_post_collection::runner::{run_collection, RunOptions, RunSelection};
use auto_post_core::http::{
    HttpClient, HttpError, HttpMethod, HttpRequest, HttpResponse, RequestBody,
};
use serde_json::{json, Value};

type Handler = Box<dyn FnMut(&HttpRequest) -> Result<HttpResponse, HttpError> + Send>;

struct FakeHttp {
    handler: Mutex<Handler>,
    requests: Mutex<Vec<HttpRequest>>,
}

impl FakeHttp {
    fn new(
        handler: impl FnMut(&HttpRequest) -> Result<HttpResponse, HttpError> + Send + 'static,
    ) -> Self {
        Self {
            handler: Mutex::new(Box::new(handler)),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn always(status: u16, body: Value) -> Self {
        Self::new(move |_| Ok(HttpResponse::new(status, [], body.to_string())))
    }

    fn requests(&self) -> Vec<HttpRequest> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait]
impl HttpClient for FakeHttp {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        let response = (self.handler.lock().unwrap())(&request);
        self.requests.lock().unwrap().push(request);
        response
    }
}

fn request(name: &str, method: &str, url: &str) -> RequestItem {
    RequestItem {
        name: name.into(),
        description: None,
        method: method.into(),
        url: url.into(),
        headers: Vec::new(),
        body: None,
        auth: None,
        scripts: Scripts::default(),
        assertions: Vec::new(),
    }
}

fn folder(name: &str, items: Vec<Item>) -> Folder {
    Folder {
        name: name.into(),
        description: None,
        items,
        variables: Vec::new(),
        auth: None,
        scripts: Scripts::default(),
    }
}

fn collection(items: Vec<Item>) -> Collection {
    Collection {
        name: "test".into(),
        description: None,
        items,
        variables: Vec::new(),
        auth: None,
        scripts: Scripts::default(),
    }
}

fn variable(key: &str, value: Value, secret: bool, enabled: bool) -> Variable {
    Variable {
        key: key.into(),
        value,
        secret,
        enabled,
    }
}

fn env(pairs: &[(&str, Value)]) -> Environment {
    Environment {
        name: "test".into(),
        values: pairs
            .iter()
            .map(|(key, value)| variable(key, value.clone(), false, true))
            .collect(),
    }
}

fn options(environment: Environment) -> RunOptions {
    RunOptions {
        environment,
        globals: Environment::empty(),
        overrides: BTreeMap::new(),
        selection: RunSelection::default(),
    }
}

fn header(name: &str, value: &str) -> Header {
    Header {
        name: name.into(),
        value: value.into(),
        disabled: false,
    }
}

fn scripts(prerequest: Option<&str>, test: Option<&str>) -> Scripts {
    Scripts {
        prerequest: prerequest.map(str::to_owned),
        test: test.map(str::to_owned),
    }
}

#[tokio::test]
async fn runs_items_in_document_order_with_paths_and_report_shape() {
    let mut login = request("login", "POST", "http://api.test/login");
    login.scripts = scripts(None, None);
    let mut refresh = request("refresh", "POST", "http://api.test/refresh");
    refresh.method = "POST".into();
    let mut nested = folder("Nested", vec![Item::Request(refresh)]);
    nested.name = "Nested".into();
    let auth_folder = folder("Auth", vec![Item::Request(login), Item::Folder(nested)]);
    let profile = request("profile", "GET", "http://api.test/me");
    let collection = collection(vec![Item::Folder(auth_folder), Item::Request(profile)]);
    let http = FakeHttp::new(|_| {
        Ok(HttpResponse::new(
            200,
            [
                ("Set-Cookie", "sid=1"),
                ("Content-Type", "application/json"),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned())),
            "{\"ok\":true}",
        ))
    });

    let report = run_collection(&collection, options(Environment::empty()), &http)
        .await
        .unwrap();
    assert_eq!(report.collection, "test");
    assert_eq!(report.passed, 3);
    assert_eq!(report.failed, 0);
    let names: Vec<&str> = report.items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["login", "refresh", "profile"]);
    assert_eq!(report.items[0].path, ["Auth", "login"]);
    assert_eq!(report.items[1].path, ["Auth", "Nested", "refresh"]);
    assert_eq!(report.items[2].path, ["profile"]);
    assert_eq!(report.items[0].method, "POST");
    assert_eq!(report.items[0].url, "http://api.test/login");
    assert!(report.items.iter().all(|item| item.error.is_none()));
    assert!(report.items.iter().all(|item| item.passed));
    let response = report.items[0].response.as_ref().unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, "{\"ok\":true}");
    let headers: BTreeMap<&str, &str> = response
        .headers
        .iter()
        .map(|h| (h.name.as_str(), h.value.as_str()))
        .collect();
    assert_eq!(headers.get("set-cookie"), Some(&"***"));
    assert_eq!(headers.get("content-type"), Some(&"application/json"));
}

#[tokio::test]
async fn selection_filters_by_folder_or_item_and_reports_unknown_names() {
    let folder = folder(
        "Billing",
        vec![Item::Request(request("pay", "POST", "http://x/pay"))],
    );
    let collection = collection(vec![
        Item::Request(request("health", "GET", "http://x/health")),
        Item::Folder(folder),
    ]);
    let http = FakeHttp::always(200, json!({}));

    let by_folder = run_collection(
        &collection,
        RunOptions {
            selection: RunSelection {
                folders: vec!["Billing".into()],
                items: vec![],
            },
            ..options(Environment::empty())
        },
        &http,
    )
    .await
    .unwrap();
    let names: Vec<&str> = by_folder.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["pay"]);

    let by_item = run_collection(
        &collection,
        RunOptions {
            selection: RunSelection {
                folders: vec![],
                items: vec!["health".into()],
            },
            ..options(Environment::empty())
        },
        &http,
    )
    .await
    .unwrap();
    let names: Vec<&str> = by_item.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["health"]);

    let err = run_collection(
        &collection,
        RunOptions {
            selection: RunSelection {
                folders: vec!["Nope".into()],
                items: vec![],
            },
            ..options(Environment::empty())
        },
        &http,
    )
    .await
    .unwrap_err();
    assert_eq!(
        err,
        RunError::FolderNotFound {
            name: "Nope".into()
        }
    );
    assert_eq!(err.to_string(), "folder \"Nope\" matched no items");

    let err = run_collection(
        &collection,
        RunOptions {
            selection: RunSelection {
                folders: vec![],
                items: vec!["missing".into()],
            },
            ..options(Environment::empty())
        },
        &http,
    )
    .await
    .unwrap_err();
    assert_eq!(err.to_string(), "item \"missing\" matched no items");
}

#[tokio::test]
async fn resolves_templates_and_sets_default_content_types() {
    let mut collection = collection(vec![
        Item::Request({
            let mut req = request("json_body", "POST", "{{base_url}}/{{path}}/{{user}}");
            req.headers = vec![header("X-Test", "{{user}}")];
            req.body = Some(Body::Raw {
                content: "{\"u\":\"{{user}}\"}".into(),
                language: Some("json".into()),
            });
            req
        }),
        Item::Request({
            let mut req = request("form", "POST", "{{base_url}}/form");
            req.headers = vec![header("content-type", "application/x-custom")];
            req.body = Some(Body::UrlEncoded(vec![
                KeyValue {
                    key: "a b".into(),
                    value: "c&d".into(),
                    disabled: false,
                },
                KeyValue {
                    key: "skip".into(),
                    value: "x".into(),
                    disabled: true,
                },
            ]));
            req
        }),
        Item::Request({
            let mut req = request("xml_body", "POST", "{{base_url}}/xml");
            req.body = Some(Body::Raw {
                content: "<a/>".into(),
                language: Some("xml".into()),
            });
            req
        }),
        Item::Request({
            let mut req = request("plain_body", "POST", "{{base_url}}/plain");
            req.body = Some(Body::Raw {
                content: "hi".into(),
                language: None,
            });
            req
        }),
    ]);
    collection.variables = vec![variable("path", json!("users"), false, true)];
    let environment = env(&[
        ("base_url", json!("http://api.test")),
        ("user", json!("ada")),
    ]);
    let http = FakeHttp::always(200, json!({}));
    let report = run_collection(&collection, options(environment), &http)
        .await
        .unwrap();
    assert_eq!(report.failed, 0);
    let requests = http.requests();

    assert_eq!(requests[0].url, "http://api.test/users/ada");
    assert_eq!(requests[0].headers.get("X-Test").unwrap(), "ada");
    assert_eq!(
        requests[0].headers.get("Content-Type").unwrap(),
        "application/json"
    );
    assert_eq!(
        requests[0].body,
        Some(RequestBody::Text("{\"u\":\"ada\"}".into()))
    );

    assert!(requests[1].headers.get("content-type").unwrap() == "application/x-custom");
    assert!(!requests[1].headers.contains_key("Content-Type"));
    assert_eq!(
        requests[1].body,
        Some(RequestBody::Text("a%20b=c%26d".into()))
    );

    assert_eq!(
        requests[2].headers.get("Content-Type").unwrap(),
        "application/xml"
    );
    assert!(!requests[3].headers.contains_key("Content-Type"));
    assert_eq!(requests[3].body, Some(RequestBody::Text("hi".into())));
}
#[tokio::test]
async fn auth_inheritance_and_explicit_header_override_apply_to_sent_requests() {
    let mut collection = collection(vec![
        Item::Request({
            let mut req = request("inherits_bearer", "GET", "http://api.test/me");
            req.headers = vec![header("Authorization", "Basic abc")];
            req
        }),
        Item::Request({
            let mut req = request("noauth_disables", "GET", "http://api.test/anon");
            req.auth = Some(Auth::NoAuth);
            req
        }),
        Item::Folder(folder(
            "Admin",
            vec![Item::Request({
                let mut req = request("apikey_query", "GET", "http://api.test/x?z=1#frag");
                req.auth = Some(Auth::ApiKey {
                    key: "api_key".into(),
                    value: "a b".into(),
                    location: auto_post_collection::model::ApiKeyLocation::Query,
                });
                req
            })],
        )),
    ]);
    collection.auth = Some(Auth::Bearer {
        token: "{{token}}".into(),
    });
    let environment = env(&[("token", json!("tok"))]);
    let http = FakeHttp::always(200, json!({}));
    run_collection(&collection, options(environment), &http)
        .await
        .unwrap();
    let requests = http.requests();
    assert_eq!(
        requests[0].headers.get("Authorization").unwrap(),
        "Basic abc"
    );
    assert!(!requests[1].headers.contains_key("Authorization"));
    assert_eq!(requests[2].url, "http://api.test/x?z=1&api_key=a%20b#frag");
}

#[tokio::test]
async fn scripts_run_in_order_expose_pm_and_mutate_the_outgoing_request() {
    let mut collection = collection(vec![Item::Folder({
        let mut f = folder(
            "Work",
            vec![Item::Request({
                let mut req = request("check", "GET", "http://api.test/me");
                req.auth = Some(Auth::NoAuth);
                req.scripts = scripts(
                    Some(
                        "console.log('pre-item'); pm.variables.set('local_only', 'L'); \
                         pm.request.headers.upsert({key: 'X-Added', value: '{{who}}'});",
                    ),
                    Some(
                        "console.log('post-item'); \
                         pm.test('item status', function() { pm.expect(pm.response.code).to.equal(200); });",
                    ),
                );
                req
            })],
        );
        f.scripts = scripts(
            Some("console.log('pre-folder');"),
            Some(
                "console.log('post-folder'); \
                 pm.test('folder sees response', function() { pm.expect(pm.response.headers.get('X-Trace')).to.equal('t1'); });",
            ),
        );
        f
    })]);
    collection.scripts = scripts(
        Some("console.log('pre-collection'); pm.environment.set('from_pre', 'yes');"),
        Some(
            "console.log('post-collection'); \
             pm.test('collection test', function() { pm.expect(pm.variables.get('from_pre')).to.equal('yes'); });",
        ),
    );
    let environment = env(&[("who", json!("world"))]);
    let http = FakeHttp::new(|_| {
        Ok(HttpResponse::new(
            200,
            [("X-Trace", "t1")]
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value.to_owned())),
            "{\"ok\":true}",
        ))
    });
    let report = run_collection(&collection, options(environment), &http)
        .await
        .unwrap();
    assert_eq!(report.passed, 1);
    let item = &report.items[0];
    assert_eq!(
        item.logs,
        [
            "pre-collection",
            "pre-folder",
            "pre-item",
            "post-item",
            "post-folder",
            "post-collection"
        ]
    );
    let names: Vec<&str> = item.tests.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        ["item status", "folder sees response", "collection test"]
    );
    assert!(item.tests.iter().all(|t| t.passed));
    let sent = &http.requests()[0];
    assert_eq!(sent.headers.get("X-Added").unwrap(), "world");
}

#[tokio::test]
async fn failing_assertions_and_pm_tests_fail_the_item_without_item_error() {
    let mut req = request("missing", "GET", "http://api.test/missing");
    req.assertions = vec![Assertion::StatusEquals { value: 200 }];
    req.scripts = scripts(
        None,
        Some("pm.test('boom', function () { throw new Error('nope'); });"),
    );
    let collection = collection(vec![Item::Request(req)]);
    let http = FakeHttp::always(404, json!({}));
    let report = run_collection(&collection, options(Environment::empty()), &http)
        .await
        .unwrap();
    assert_eq!(report.passed, 0);
    assert_eq!(report.failed, 1);
    let item = &report.items[0];
    assert!(!item.passed);
    assert!(item.error.is_none());
    assert_eq!(item.tests[0].name, "status equals 200");
    assert!(!item.tests[0].passed);
    assert_eq!(
        item.tests[0].error.as_deref(),
        Some("expected status 200, got 404")
    );
    assert_eq!(item.tests[1].name, "boom");
    assert!(!item.tests[1].passed);
    assert!(item.tests[1].error.as_deref().unwrap().contains("nope"));
}

#[tokio::test]
async fn transport_errors_fail_the_item_without_response_or_tests() {
    let mut req = request("unreachable", "GET", "http://api.test/x");
    req.assertions = vec![Assertion::StatusEquals { value: 200 }];
    let collection = collection(vec![Item::Request(req)]);
    let http = FakeHttp::new(|_| {
        Err(HttpError::Transport {
            url: "http://api.test/x".into(),
            message: "connection refused".into(),
        })
    });
    let report = run_collection(&collection, options(Environment::empty()), &http)
        .await
        .unwrap();
    let item = &report.items[0];
    assert!(!item.passed);
    assert!(item.response.is_none());
    assert!(item.tests.is_empty());
    assert!(item
        .error
        .as_deref()
        .unwrap()
        .contains("connection refused"));
}

#[tokio::test]
async fn template_and_script_errors_fail_items_with_exact_prefixes() {
    // Unknown variable in URL: no request is sent.
    {
        let coll = collection(vec![Item::Request(request(
            "bad_url",
            "GET",
            "http://api.test/{{missing}}",
        ))]);
        let http = FakeHttp::always(200, json!({}));
        let report = run_collection(&coll, options(Environment::empty()), &http)
            .await
            .unwrap();
        assert_eq!(
            report.items[0].error.as_deref(),
            Some("unknown variable `missing`")
        );
        assert!(report.items[0].response.is_none());
        assert!(http.requests().is_empty());
    }

    // Pre-request error at request level: no request is sent.
    {
        let mut req = request("R", "GET", "http://api.test/x");
        req.scripts = scripts(Some("throw new Error('bad pre');"), None);
        let coll = collection(vec![Item::Request(req)]);
        let http = FakeHttp::always(200, json!({}));
        let report = run_collection(&coll, options(Environment::empty()), &http)
            .await
            .unwrap();
        let error = report.items[0].error.as_deref().unwrap();
        assert!(
            error.starts_with("pre-request script at request \"R\":"),
            "{error}"
        );
        assert!(error.contains("bad pre"));
        assert!(http.requests().is_empty());
    }

    // Pre-request error at folder level.
    {
        let mut f = folder(
            "F",
            vec![Item::Request(request("inner", "GET", "http://api.test/x"))],
        );
        f.scripts = scripts(Some("throw new Error('folder pre');"), None);
        let coll = collection(vec![Item::Folder(f)]);
        let http = FakeHttp::always(200, json!({}));
        let report = run_collection(&coll, options(Environment::empty()), &http)
            .await
            .unwrap();
        let error = report.items[0].error.as_deref().unwrap();
        assert!(
            error.starts_with("pre-request script at folder \"F\":"),
            "{error}"
        );
    }

    // Test script error: response kept, previous assertion tests kept.
    {
        let mut req = request("R", "GET", "http://api.test/x");
        req.assertions = vec![Assertion::StatusEquals { value: 200 }];
        req.scripts = scripts(None, Some("throw new Error('bad post');"));
        let coll = collection(vec![Item::Request(req)]);
        let http = FakeHttp::always(200, json!({}));
        let report = run_collection(&coll, options(Environment::empty()), &http)
            .await
            .unwrap();
        let item = &report.items[0];
        let error = item.error.as_deref().unwrap();
        assert!(
            error.starts_with("test script at request \"R\":"),
            "{error}"
        );
        assert!(error.contains("bad post"));
        assert!(item.response.is_some());
        assert_eq!(item.tests.len(), 1);
        assert!(item.tests[0].passed);
        assert!(!item.passed);
    }
}

#[tokio::test]
async fn variables_persist_across_items_and_local_scope_is_fresh_per_item() {
    let mut first = request("set", "GET", "http://api.test/set");
    first.scripts = scripts(
        Some(
            "pm.environment.set('token', 'abc'); pm.globals.set('g', 'G'); \
             pm.collectionVariables.set('c', 'C'); pm.variables.set('l', 'L');",
        ),
        None,
    );
    let mut second = request("use", "GET", "http://api.test/{{token}}/{{g}}/{{c}}");
    second.scripts = scripts(
        Some(
            "pm.test('local is fresh', function() { \
               pm.expect(pm.variables.has('l')).to.equal(false); \
               pm.expect(pm.environment.get('token')).to.equal('abc'); \
             });",
        ),
        None,
    );
    let collection = collection(vec![Item::Request(first), Item::Request(second)]);
    let http = FakeHttp::always(200, json!({}));
    let report = run_collection(&collection, options(Environment::empty()), &http)
        .await
        .unwrap();
    assert_eq!(report.failed, 0);
    assert_eq!(http.requests()[1].url, "http://api.test/abc/G/C");
    // The item-level pm.test in a pre-request script is recorded and passes.
    assert_eq!(report.items[1].tests.len(), 1);
    assert!(report.items[1].tests[0].passed);
}

#[tokio::test]
async fn folder_variables_overlay_collection_without_leaking_to_siblings() {
    let mut f = folder(
        "F",
        vec![Item::Request(request("inside", "GET", "{{x}}/{{only}}"))],
    );
    f.variables = vec![
        variable("x", json!("folder"), false, true),
        variable("only", json!("f"), false, true),
    ];
    let collection = collection(vec![
        Item::Folder(f),
        Item::Request(request("outside", "GET", "{{x}}")),
    ]);
    let mut collection = collection;
    collection.variables = vec![variable("x", json!("collection"), false, true)];
    let http = FakeHttp::always(200, json!({}));
    let report = run_collection(&collection, options(Environment::empty()), &http)
        .await
        .unwrap();
    assert_eq!(report.failed, 0);
    let urls: Vec<String> = http.requests().into_iter().map(|r| r.url).collect();
    assert_eq!(urls, ["folder/f", "collection"]);
}

#[tokio::test]
async fn secrets_are_redacted_in_report_urls_and_transport_errors() {
    let environment = Environment {
        name: "secrets".into(),
        values: vec![
            variable("base_url", json!("http://api.test"), false, true),
            variable("token", json!("s3cr3t"), true, true),
        ],
    };
    let mut req = request("me", "GET", "{{base_url}}/me?t={{token}}");
    req.headers = vec![header("Authorization", "Bearer {{token}}")];
    let collection = collection(vec![Item::Request(req)]);
    let http = FakeHttp::new(|_| {
        Err(HttpError::Transport {
            url: "http://api.test/me?t=s3cr3t".into(),
            message: "refused".into(),
        })
    });
    let report = run_collection(&collection, options(environment), &http)
        .await
        .unwrap();
    let item = &report.items[0];
    assert_eq!(item.url, "http://api.test/me?t=***");
    let error = item.error.as_deref().unwrap();
    assert!(!error.contains("s3cr3t"), "{error}");
    // The actual request still carried the real secret.
    assert_eq!(http.requests()[0].url, "http://api.test/me?t=s3cr3t");
}

#[tokio::test]
async fn duplicate_headers_keep_the_last_and_disabled_headers_are_skipped() {
    let mut req = request("h", "GET", "http://api.test/h");
    req.headers = vec![
        header("X-A", "1"),
        header("x-a", "2"),
        Header {
            name: "X-Skip".into(),
            value: "no".into(),
            disabled: true,
        },
    ];
    let collection = collection(vec![Item::Request(req)]);
    let http = FakeHttp::always(200, json!({}));
    run_collection(&collection, options(Environment::empty()), &http)
        .await
        .unwrap();
    let sent = &http.requests()[0];
    assert_eq!(sent.headers.len(), 1);
    assert_eq!(sent.headers.get("x-a").unwrap(), "2");
    assert!(!sent.headers.contains_key("X-Skip"));
    assert_eq!(sent.method, HttpMethod::Get);
    assert!(sent.body.is_none());
}

#[tokio::test]
async fn options_method_body_urlencoded_default_and_overrides() {
    let environment = env(&[("who", json!("ada"))]);
    let mut req = request("opts", "options", "http://api.test/opts");
    req.body = Some(Body::UrlEncoded(vec![KeyValue {
        key: "who".into(),
        value: "{{who}}".into(),
        disabled: false,
    }]));
    let collection = collection(vec![Item::Request(req)]);
    let http = FakeHttp::always(204, json!({}));
    let mut opts = options(environment);
    opts.overrides.insert("who".into(), json!("grace"));
    let report = run_collection(&collection, opts, &http).await.unwrap();
    assert_eq!(report.passed, 1);
    let sent = &http.requests()[0];
    assert_eq!(sent.method, HttpMethod::Options);
    assert_eq!(
        sent.headers.get("Content-Type").unwrap(),
        "application/x-www-form-urlencoded"
    );
    assert_eq!(sent.body, Some(RequestBody::Text("who=grace".into())));
}
