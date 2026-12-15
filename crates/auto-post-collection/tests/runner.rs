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

