use auto_post_collection::error::ImportError;
use auto_post_collection::model::{
    ApiKeyLocation, Assertion, Auth, Body, Folder, Item, RequestItem,
};
use auto_post_collection::postman::{export_collection, import_collection, import_value};
use serde_json::{json, Value};

fn rich_document() -> Value {
    json!({
        "info": {
            "name": "Rich collection",
            "description": { "content": "collection description", "extra": "ignored" },
            "future_info_field": true
        },
        "future_root_field": { "anything": true },
        "variable": [{ "key": "host", "value": "example.test" }],
        "auth": {
            "type": "bearer",
            "bearer": [{ "key": "token", "value": "collection-token" }]
        },
        "event": [
            {
                "listen": "prerequest",
                "script": { "type": "text/javascript", "exec": ["collection.pre();"] }
            },
            {
                "listen": "test",
                "script": { "type": "text/javascript", "exec": ["collection.test();"] }
            }
        ],
        "item": [
            {
                "name": "Folder",
                "description": "folder description",
                "variable": [{ "key": "folder-var", "value": "folder-value" }],
                "auth": {
                    "type": "basic",
                    "basic": [
                        { "key": "username", "value": "user" },
                        { "key": "password", "value": "pass" }
                    ]
                },
                "event": [
                    {
                        "listen": "prerequest",
                        "script": { "exec": ["folder.one();"] }
                    },
                    {
                        "listen": "prerequest",
                        "script": { "exec": ["folder.two();"] }
                    }
                ],
                "item": [
                    {
                        "name": "Raw request",
                        "description": { "content": "raw request description" },
                        "future_item_field": "ignored",
                        "request": {
                            "method": "post",
                            "header": [
                                { "key": "X-On", "value": "yes", "future_header_field": 1 },
                                { "key": "X-Off", "value": "no", "disabled": true, "type": "text" }
                            ],
                            "url": {
                                "raw": "https://example.test/raw?from=raw",
                                "protocol": "ignored",
                                "host": ["ignored"]
                            },
                            "body": {
                                "mode": "raw",
                                "raw": "{\"ok\":true}",
                                "options": { "raw": { "language": "json" } },
                                "future_body_field": false
                            },
                            "auth": {
                                "type": "apikey",
                                "apikey": [
                                    { "key": "key", "value": "X-API-Key" },
                                    { "key": "value", "value": "secret" },
                                    { "key": "in", "value": "query" }
                                ]
                            },
                            "future_request_field": null
                        },
                        "event": [
                            {
                                "listen": "test",
                                "script": { "exec": ["first();", "second();"] }
                            },
                            {
                                "listen": "test",
                                "script": { "exec": ["third();"] }
                            }
                        ],
                        "x-auto-post-assertions": [
                            { "type": "status_equals", "value": 200 },
                            { "type": "json_equals", "path": "$.ok", "value": true }
                        ]
                    },
                    {
                        "name": "Nested folder",
                        "item": [
                            {
                                "name": "Form request",
                                "request": {
                                    "method": "PUT",
                                    "header": [],
                                    "url": {
                                        "protocol": "https",
                                        "host": ["api", "example", "test"],
                                        "path": ["v1", "items"],
                                        "query": [
                                            { "key": "q", "value": "a b" },
                                            { "key": "skip", "value": "yes", "disabled": true }
                                        ]
                                    },
                                    "body": {
                                        "mode": "urlencoded",
                                        "urlencoded": [
                                            { "key": "enabled", "value": "yes" },
                                            { "key": "disabled", "value": "no", "disabled": true }
                                        ]
                                    },
                                    "auth": { "type": "noauth" }
                                }
                            },
                            {
                                "name": "Plain request",
                                "request": {
                                    "method": "GET",
                                    "header": [],
                                    "url": "https://example.test/plain",
                                    "body": { "mode": "raw", "raw": "plain text" },
                                    "auth": null
                                }
                            }
                        ]
                    }
                ]
            }
        ]
    })
}

fn folder(item: &Item) -> &Folder {
    match item {
        Item::Folder(folder) => folder,
        Item::Request(request) => panic!("expected folder, got request {}", request.name),
    }
}

fn request(item: &Item) -> &RequestItem {
    match item {
        Item::Request(request) => request,
        Item::Folder(folder) => panic!("expected request, got folder {}", folder.name),
    }
}

fn minimal_document(items: Vec<Value>) -> Value {
    json!({ "info": { "name": "Test" }, "item": items })
}

fn request_document(request: Value) -> Value {
    minimal_document(vec![json!({ "name": "Request", "request": request })])
}

#[test]
fn imports_nested_items_descriptions_urls_headers_and_bodies() {
    let collection = import_value(&rich_document()).unwrap();
    assert_eq!(collection.name, "Rich collection");
    assert_eq!(
        collection.description.as_deref(),
        Some("collection description")
    );

    let outer = folder(&collection.items[0]);
    assert_eq!(outer.name, "Folder");
    assert_eq!(outer.description.as_deref(), Some("folder description"));

    let raw = request(&outer.items[0]);
    assert_eq!(raw.name, "Raw request");
    assert_eq!(raw.description.as_deref(), Some("raw request description"));
    assert_eq!(raw.method, "POST");
    assert_eq!(raw.url, "https://example.test/raw?from=raw");
    assert_eq!(raw.headers.len(), 2);
    assert_eq!(raw.headers[0].name, "X-On");
    assert!(!raw.headers[0].disabled);
    assert_eq!(raw.headers[1].name, "X-Off");
    assert!(raw.headers[1].disabled);
    assert_eq!(
        raw.body,
        Some(Body::Raw {
            content: "{\"ok\":true}".into(),
            language: Some("json".into()),
        })
    );

    let nested = folder(&outer.items[1]);
    let form = request(&nested.items[0]);
    assert_eq!(form.url, "https://api.example.test/v1/items?q=a b");
    assert_eq!(
        form.body,
        Some(Body::UrlEncoded(vec![
            auto_post_collection::model::KeyValue {
                key: "enabled".into(),
                value: "yes".into(),
                disabled: false,
            },
            auto_post_collection::model::KeyValue {
                key: "disabled".into(),
                value: "no".into(),
                disabled: true,
            },
        ]))
    );

    let plain = request(&nested.items[1]);
    assert_eq!(plain.url, "https://example.test/plain");
    assert_eq!(
        plain.body,
        Some(Body::Raw {
            content: "plain text".into(),
            language: None,
        })
    );
}

#[test]
fn joins_events_and_imports_collection_folder_and_request_auth() {
    let collection = import_value(&rich_document()).unwrap();
    assert_eq!(
        collection.scripts.prerequest.as_deref(),
        Some("collection.pre();")
    );
    assert_eq!(
        collection.scripts.test.as_deref(),
        Some("collection.test();")
    );
    assert_eq!(
        collection.auth,
        Some(Auth::Bearer {
            token: "collection-token".into(),
        })
    );

    let outer = folder(&collection.items[0]);
    assert_eq!(
        outer.scripts.prerequest.as_deref(),
        Some("folder.one();\nfolder.two();")
    );
    assert_eq!(
        outer.auth,
        Some(Auth::Basic {
            username: "user".into(),
            password: "pass".into(),
        })
    );

    let raw = request(&outer.items[0]);
    assert_eq!(
        raw.scripts.test.as_deref(),
        Some("first();\nsecond();\nthird();")
    );
    assert_eq!(
        raw.auth,
        Some(Auth::ApiKey {
            key: "X-API-Key".into(),
            value: "secret".into(),
            location: ApiKeyLocation::Query,
        })
    );

    let nested = folder(&outer.items[1]);
    assert_eq!(request(&nested.items[0]).auth, Some(Auth::NoAuth));
    assert_eq!(request(&nested.items[1]).auth, None);
}

#[test]
fn imports_variables_assertions_and_ignores_unknown_fields() {
    let collection = import_value(&rich_document()).unwrap();
    assert_eq!(collection.variables.len(), 1);
    assert_eq!(collection.variables[0].key, "host");
    assert_eq!(collection.variables[0].value, json!("example.test"));
    assert!(collection.variables[0].enabled);
    assert!(!collection.variables[0].secret);

    let outer = folder(&collection.items[0]);
    assert_eq!(outer.variables[0].key, "folder-var");
    assert_eq!(outer.variables[0].value, json!("folder-value"));

    let raw = request(&outer.items[0]);
    assert_eq!(
        raw.assertions,
        vec![
            Assertion::StatusEquals { value: 200 },
            Assertion::JsonEquals {
                path: "$.ok".into(),
                value: json!(true),
            },
        ]
    );
}

#[test]
fn imports_apikey_header_default_and_missing_auth_fields_as_empty_strings() {
    let document = minimal_document(vec![
        json!({
            "name": "Bearer",
            "request": {
                "method": "GET", "url": "https://example.test", "auth": { "type": "bearer" }
            }
        }),
        json!({
            "name": "Basic",
            "request": {
                "method": "GET", "url": "https://example.test",
                "auth": { "type": "basic", "basic": [{ "key": "username", "value": "user" }] }
            }
        }),
        json!({
            "name": "API key",
            "request": {
                "method": "GET", "url": "https://example.test",
                "auth": { "type": "apikey", "apikey": [{ "key": "key", "value": "X-Key" }] }
            }
        }),
        json!({
            "name": "No auth",
            "request": {
                "method": "GET", "url": "https://example.test", "auth": { "type": "noauth" }
            }
        }),
        json!({
            "name": "Null auth",
            "request": { "method": "GET", "url": "https://example.test", "auth": null }
        }),
    ]);

    let collection = import_value(&document).unwrap();
    assert_eq!(
        request(&collection.items[0]).auth,
        Some(Auth::Bearer {
            token: String::new()
        })
    );
    assert_eq!(
        request(&collection.items[1]).auth,
        Some(Auth::Basic {
            username: "user".into(),
            password: String::new(),
        })
    );
    assert_eq!(
        request(&collection.items[2]).auth,
        Some(Auth::ApiKey {
            key: "X-Key".into(),
            value: String::new(),
            location: ApiKeyLocation::Header,
        })
    );
    assert_eq!(request(&collection.items[3]).auth, Some(Auth::NoAuth));
    assert_eq!(request(&collection.items[4]).auth, None);
}

