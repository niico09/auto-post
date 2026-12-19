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
    assert_eq!(form.url, "https://api.example.test/v1/items?q=a%20b");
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

#[test]
fn reports_exact_import_errors() {
    let cases = vec![
        (
            request_document(json!({ "method": "FOO", "url": "https://example.test" })),
            "item[0].request.method: unsupported method `FOO`",
        ),
        (
            request_document(json!({
                "method": "POST",
                "url": "https://example.test",
                "body": { "mode": "formdata", "formdata": [] }
            })),
            "item[0].request.body.mode: unsupported body mode `formdata`",
        ),
        (
            request_document(json!({
                "method": "GET",
                "url": "https://example.test",
                "auth": { "type": "oauth2", "oauth2": [] }
            })),
            "item[0].request.auth.type: unsupported auth type `oauth2`",
        ),
        (
            minimal_document(vec![json!({
                "name": "Request",
                "request": { "method": "GET", "url": "https://example.test" },
                "event": [{ "listen": "test", "script": { "src": "https://example.test/script.js" } }]
            })]),
            "item[0].event[0].script.src: unsupported script source",
        ),
        (
            json!({ "info": {}, "item": [] }),
            "info.name: missing field",
        ),
        (
            json!({ "info": { "name": 42 }, "item": [] }),
            "info.name: expected a string",
        ),
        (
            json!({ "info": { "name": "Test" }, "item": {} }),
            "item: expected an array",
        ),
    ];

    for (document, expected) in cases {
        let error = import_value(&document).unwrap_err();
        assert_eq!(error.to_string(), expected);
    }

    let error = import_collection("{").unwrap_err();
    assert!(matches!(error, ImportError::Json { .. }));
    assert_eq!(
        error.to_string(),
        "invalid JSON: EOF while parsing an object at line 1 column 1"
    );
}

#[test]
fn rejects_unknown_assertion_fields() {
    let document = minimal_document(vec![json!({
        "name": "Request",
        "request": { "method": "GET", "url": "https://example.test" },
        "x-auto-post-assertions": [
            { "type": "status_equals", "value": 200, "unknown": true }
        ]
    })]);

    let error = import_value(&document).unwrap_err();
    assert_eq!(
        error,
        ImportError::Invalid {
            path: "item[0].x-auto-post-assertions[0]".into(),
            message: "unknown field `unknown`, expected `value`".into(),
        }
    );
}

#[test]
fn exports_canonical_request_url_header_and_body_shapes() {
    let collection = import_value(&rich_document()).unwrap();
    let exported = export_collection(&collection).unwrap();

    assert_eq!(
        exported["info"]["schema"],
        "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
    );
    assert_eq!(exported["info"]["name"], "Rich collection");
    assert_eq!(exported["info"]["description"], "collection description");

    let raw = &exported["item"][0]["item"][0];
    assert_eq!(raw["description"], "raw request description");
    assert_eq!(raw["request"]["method"], "POST");
    assert_eq!(raw["request"]["url"], "https://example.test/raw?from=raw");
    assert!(raw["request"]["url"].is_string());
    assert_eq!(raw["request"]["header"][0]["type"], "text");
    assert!(raw["request"]["header"][0].get("disabled").is_none());
    assert_eq!(raw["request"]["header"][1]["disabled"], true);
    assert_eq!(
        raw["request"]["body"],
        json!({
            "mode": "raw",
            "raw": "{\"ok\":true}",
            "options": { "raw": { "language": "json" } }
        })
    );
    assert_eq!(raw["x-auto-post-assertions"].as_array().unwrap().len(), 2);

    let nested = &exported["item"][0]["item"][1];
    let form = &nested["item"][0];
    assert_eq!(
        form["request"]["url"],
        "https://api.example.test/v1/items?q=a%20b"
    );
    assert_eq!(form["request"]["body"]["urlencoded"][0]["type"], "text");
    assert!(form["request"]["body"]["urlencoded"][0]
        .get("disabled")
        .is_none());
    assert_eq!(form["request"]["body"]["urlencoded"][1]["disabled"], true);

    let plain = &nested["item"][1];
    assert_eq!(
        plain["request"]["body"],
        json!({ "mode": "raw", "raw": "plain text" })
    );
    assert!(plain.get("x-auto-post-assertions").is_none());
    assert!(plain.get("event").is_none());
}

#[test]
fn exports_canonical_auth_events_and_collection_variables() {
    let collection = import_value(&rich_document()).unwrap();
    let exported = export_collection(&collection).unwrap();

    assert_eq!(
        exported["variable"],
        json!([{ "key": "host", "value": "example.test" }])
    );
    assert_eq!(
        exported["auth"],
        json!({
            "type": "bearer",
            "bearer": [{ "key": "token", "value": "collection-token", "type": "string" }]
        })
    );
    assert_eq!(exported["event"][0]["listen"], "prerequest");
    assert_eq!(exported["event"][0]["script"]["type"], "text/javascript");
    assert_eq!(
        exported["event"][0]["script"]["exec"],
        json!(["collection.pre();"])
    );

    let outer = &exported["item"][0];
    assert_eq!(
        outer["auth"],
        json!({
            "type": "basic",
            "basic": [
                { "key": "username", "value": "user", "type": "string" },
                { "key": "password", "value": "pass", "type": "string" }
            ]
        })
    );
    assert_eq!(outer["event"].as_array().unwrap().len(), 1);
    assert_eq!(
        outer["event"][0]["script"]["exec"],
        json!(["folder.one();", "folder.two();"])
    );

    let raw = &outer["item"][0];
    assert_eq!(
        raw["request"]["auth"],
        json!({
            "type": "apikey",
            "apikey": [
                { "key": "key", "value": "X-API-Key" },
                { "key": "value", "value": "secret" },
                { "key": "in", "value": "query" }
            ]
        })
    );
    assert_eq!(
        raw["event"][0]["script"]["exec"],
        json!(["first();", "second();", "third();"])
    );

    let nested = &outer["item"][1];
    assert_eq!(
        nested["item"][0]["request"]["auth"],
        json!({ "type": "noauth" })
    );
    assert!(nested["item"][1]["request"].get("auth").is_none());
}

#[test]
fn exports_non_string_variables_as_compact_json_strings() {
    let document = json!({
        "info": { "name": "Variables" },
        "variable": [
            { "key": "number", "value": 42 },
            { "key": "object", "value": { "b": true, "a": null } }
        ],
        "item": []
    });
    let collection = import_value(&document).unwrap();
    assert_eq!(collection.variables[0].value, json!(42));

    let exported = export_collection(&collection).unwrap();
    assert_eq!(exported["variable"][0]["value"], "42");
    assert_eq!(exported["variable"][1]["value"], "{\"a\":null,\"b\":true}");
}

#[test]
fn round_trips_a_rich_imported_collection() {
    let imported = import_value(&rich_document()).unwrap();
    let exported = export_collection(&imported).unwrap();
    let reimported = import_value(&exported).unwrap();
    assert_eq!(reimported, imported);

    let text = serde_json::to_string(&exported).unwrap();
    let reparsed = import_collection(&text).unwrap();
    assert_eq!(reparsed, imported);
}

#[test]
fn reconstructs_url_objects_with_port_hash_and_encoded_query() {
    let document = json!({
        "info": { "name": "URL objects" },
        "item": [{
            "name": "pinned",
            "request": {
                "method": "GET",
                "url": {
                    "protocol": "http",
                    "host": ["localhost"],
                    "port": "8080",
                    "path": ["v1", "ping"],
                    "query": [{ "key": "q", "value": "a b&c" }],
                    "hash": "section"
                }
            }
        }]
    });
    let collection = import_value(&document).unwrap();
    let item = request(&collection.items[0]);
    assert_eq!(
        item.url,
        "http://localhost:8080/v1/ping?q=a%20b%26c#section"
    );
}

#[test]
fn imports_disabled_and_secret_collection_variables() {
    let document = json!({
        "info": { "name": "Variables" },
        "variable": [
            { "key": "off", "value": "no", "disabled": true },
            { "key": "token", "value": "t", "type": "secret" },
            { "key": "plain", "value": "yes" }
        ],
        "item": []
    });
    let collection = import_value(&document).unwrap();
    assert_eq!(collection.variables.len(), 3);
    assert!(!collection.variables[0].enabled);
    assert!(!collection.variables[0].secret);
    assert!(collection.variables[1].enabled);
    assert!(collection.variables[1].secret);
    assert!(collection.variables[2].enabled);
    assert!(!collection.variables[2].secret);
}

#[test]
fn round_trips_disabled_and_secret_collection_variables() {
    let document = json!({
        "info": { "name": "Variables" },
        "variable": [
            { "key": "off", "value": "no", "disabled": true },
            { "key": "token", "value": "t", "type": "secret" }
        ],
        "item": []
    });
    let imported = import_value(&document).unwrap();
    let exported = export_collection(&imported).unwrap();
    assert_eq!(exported["variable"][0]["disabled"], true);
    assert_eq!(exported["variable"][1]["type"], "secret");
    let reimported = import_value(&exported).unwrap();
    assert_eq!(reimported, imported);
}
