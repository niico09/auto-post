use auto_post_collection::auth::{apply_auth, effective_auth};
use auto_post_collection::error::TemplateError;
use auto_post_collection::model::{ApiKeyLocation, Auth, Collection, Folder, RequestItem};
use auto_post_collection::variables::VariableStore;
use serde_json::json;

fn collection(auth: Option<Auth>) -> Collection {
    Collection {
        auth,
        ..Collection::default()
    }
}

fn folder(name: &str, auth: Option<Auth>) -> Folder {
    Folder {
        name: name.to_owned(),
        auth,
        ..Folder::default()
    }
}

fn request(auth: Option<Auth>) -> RequestItem {
    RequestItem {
        name: "request".to_owned(),
        description: None,
        method: "GET".to_owned(),
        url: "https://example.test".to_owned(),
        headers: Vec::new(),
        body: None,
        auth,
        scripts: Default::default(),
        assertions: Vec::new(),
    }
}

fn bearer(token: &str) -> Auth {
    Auth::Bearer {
        token: token.to_owned(),
    }
}

#[test]
fn nearest_auth_wins_through_collection_folder_and_item_chain() {
    let mut collection = collection(Some(bearer("collection")));
    let mut outer = folder("outer", Some(bearer("outer")));
    let mut inner = folder("inner", Some(bearer("inner")));
    let mut item = request(Some(bearer("item")));
    let folders = [&outer, &inner];

    assert_eq!(
        effective_auth(&collection, &folders, &item),
        Some(&bearer("item"))
    );

    item.auth = None;
    assert_eq!(
        effective_auth(&collection, &folders, &item),
        Some(&bearer("inner"))
    );

    inner.auth = None;
    let folders = [&outer, &inner];
    assert_eq!(
        effective_auth(&collection, &folders, &item),
        Some(&bearer("outer"))
    );

    outer.auth = None;
    let folders = [&outer, &inner];
    assert_eq!(
        effective_auth(&collection, &folders, &item),
        Some(&bearer("collection"))
    );

    collection.auth = None;
    assert_eq!(effective_auth(&collection, &folders, &item), None);
}

#[test]
fn no_auth_disables_inherited_auth_and_changes_nothing() {
    let collection = collection(Some(bearer("collection")));
    let outer = folder("outer", Some(bearer("outer")));
    let inner = folder("inner", Some(Auth::NoAuth));
    let item = request(None);

    let auth = effective_auth(&collection, &[&outer, &inner], &item).unwrap();
    assert_eq!(auth, &Auth::NoAuth);

    let mut headers = vec![("X-Existing".to_owned(), "yes".to_owned())];
    let mut url = "https://example.test/path".to_owned();
    apply_auth(auth, &VariableStore::new(), &mut headers, &mut url).unwrap();
    assert_eq!(headers, vec![("X-Existing".to_owned(), "yes".to_owned())]);
    assert_eq!(url, "https://example.test/path");
}

#[test]
fn bearer_adds_authorization_header() {
    let mut headers = Vec::new();
    let mut url = "https://example.test".to_owned();
    apply_auth(
        &bearer("abc123"),
        &VariableStore::new(),
        &mut headers,
        &mut url,
    )
    .unwrap();

    assert_eq!(
        headers,
        vec![("Authorization".to_owned(), "Bearer abc123".to_owned())]
    );
}

#[test]
fn basic_base64_encodes_utf8_username_and_password() {
    let mut headers = Vec::new();
    let mut url = "https://example.test".to_owned();
    apply_auth(
        &Auth::Basic {
            username: "usér".to_owned(),
            password: "päss".to_owned(),
        },
        &VariableStore::new(),
        &mut headers,
        &mut url,
    )
    .unwrap();

    assert_eq!(
        headers,
        vec![(
            "Authorization".to_owned(),
            "Basic dXPDqXI6cMOkc3M=".to_owned()
        )]
    );
}

#[test]
fn api_key_adds_header_or_query_parameter() {
    let auth = Auth::ApiKey {
        key: "X-API-Key".to_owned(),
        value: "secret".to_owned(),
        location: ApiKeyLocation::Header,
    };
    let mut headers = Vec::new();
    let mut url = "https://example.test/path".to_owned();
    apply_auth(&auth, &VariableStore::new(), &mut headers, &mut url).unwrap();
    assert_eq!(headers, vec![("X-API-Key".to_owned(), "secret".to_owned())]);
    assert_eq!(url, "https://example.test/path");

    let auth = Auth::ApiKey {
        key: "api_key".to_owned(),
        value: "secret".to_owned(),
        location: ApiKeyLocation::Query,
    };
    let mut headers = Vec::new();
    apply_auth(&auth, &VariableStore::new(), &mut headers, &mut url).unwrap();
    assert!(headers.is_empty());
    assert_eq!(url, "https://example.test/path?api_key=secret");
}

#[test]
fn api_key_query_uses_question_mark_or_ampersand_before_fragment() {
    let auth = Auth::ApiKey {
        key: "key".to_owned(),
        value: "value".to_owned(),
        location: ApiKeyLocation::Query,
    };
    let vars = VariableStore::new();

    let mut url = "https://example.test/path#fragment".to_owned();
    apply_auth(&auth, &vars, &mut Vec::new(), &mut url).unwrap();
    assert_eq!(url, "https://example.test/path?key=value#fragment");

    let mut url = "https://example.test/path?existing=1#fragment".to_owned();
    apply_auth(&auth, &vars, &mut Vec::new(), &mut url).unwrap();
    assert_eq!(
        url,
        "https://example.test/path?existing=1&key=value#fragment"
    );
}

#[test]
fn api_key_query_percent_encodes_every_non_unreserved_utf8_byte() {
    let auth = Auth::ApiKey {
        key: "k e/é".to_owned(),
        value: "AZaz09-._~ +b:c?".to_owned(),
        location: ApiKeyLocation::Query,
    };
    let mut url = "https://example.test/path".to_owned();
    apply_auth(&auth, &VariableStore::new(), &mut Vec::new(), &mut url).unwrap();

    assert_eq!(
        url,
        "https://example.test/path?k%20e%2F%C3%A9=AZaz09-._~%20%2Bb%3Ac%3F"
    );
}

#[test]
fn explicit_authorization_and_api_key_headers_win_case_insensitively() {
    let vars = VariableStore::new();
    let mut headers = vec![("authorization".to_owned(), "explicit".to_owned())];
    apply_auth(&bearer("ignored"), &vars, &mut headers, &mut String::new()).unwrap();
    assert_eq!(
        headers,
        vec![("authorization".to_owned(), "explicit".to_owned())]
    );

    let mut headers = vec![("x-api-key".to_owned(), "explicit".to_owned())];
    apply_auth(
        &Auth::ApiKey {
            key: "X-API-Key".to_owned(),
            value: "ignored".to_owned(),
            location: ApiKeyLocation::Header,
        },
        &vars,
        &mut headers,
        &mut String::new(),
    )
    .unwrap();
    assert_eq!(
        headers,
        vec![("x-api-key".to_owned(), "explicit".to_owned())]
    );
}

#[test]
fn empty_api_key_header_name_adds_nothing() {
    let auth = Auth::ApiKey {
        key: String::new(),
        value: "secret".to_owned(),
        location: ApiKeyLocation::Header,
    };
    let mut headers = vec![("X-Existing".to_owned(), "yes".to_owned())];
    let mut url = "https://example.test/path".to_owned();
    apply_auth(&auth, &VariableStore::new(), &mut headers, &mut url).unwrap();

    assert_eq!(headers, vec![("X-Existing".to_owned(), "yes".to_owned())]);
    assert_eq!(url, "https://example.test/path");
}

#[test]
fn templates_are_resolved_in_every_auth_field() {
    let mut vars = VariableStore::new();
    vars.environment
        .insert("token".into(), json!("resolved-token"));
    vars.environment
        .insert("user".into(), json!("resolved-user"));
    vars.environment
        .insert("pass".into(), json!("resolved-pass"));
    vars.environment.insert("key".into(), json!("X-Resolved"));
    vars.environment
        .insert("value".into(), json!("resolved value"));

    let mut headers = Vec::new();
    apply_auth(
        &bearer("{{token}}"),
        &vars,
        &mut headers,
        &mut String::new(),
    )
    .unwrap();
    assert_eq!(headers[0].1, "Bearer resolved-token");

    let mut headers = Vec::new();
    apply_auth(
        &Auth::Basic {
            username: "{{user}}".to_owned(),
            password: "{{pass}}".to_owned(),
        },
        &vars,
        &mut headers,
        &mut String::new(),
    )
    .unwrap();
    assert_eq!(headers[0].1, "Basic cmVzb2x2ZWQtdXNlcjpyZXNvbHZlZC1wYXNz");

    let mut headers = Vec::new();
    apply_auth(
        &Auth::ApiKey {
            key: "{{key}}".to_owned(),
            value: "{{value}}".to_owned(),
            location: ApiKeyLocation::Header,
        },
        &vars,
        &mut headers,
        &mut String::new(),
    )
    .unwrap();
    assert_eq!(
        headers,
        vec![("X-Resolved".to_owned(), "resolved value".to_owned())]
    );

    let mut url = "https://example.test".to_owned();
    apply_auth(
        &Auth::ApiKey {
            key: "{{key}}".to_owned(),
            value: "{{value}}".to_owned(),
            location: ApiKeyLocation::Query,
        },
        &vars,
        &mut Vec::new(),
        &mut url,
    )
    .unwrap();
    assert_eq!(url, "https://example.test?X-Resolved=resolved%20value");
}

#[test]
fn unknown_auth_variable_returns_template_error_without_mutating_request() {
    let mut headers = vec![("X-Existing".to_owned(), "yes".to_owned())];
    let mut url = "https://example.test/path".to_owned();
    let error = apply_auth(
        &bearer("{{missing}}"),
        &VariableStore::new(),
        &mut headers,
        &mut url,
    )
    .unwrap_err();

    assert_eq!(
        error,
        TemplateError::Unknown {
            name: "missing".to_owned()
        }
    );
    assert_eq!(error.to_string(), "unknown variable `missing`");
    assert_eq!(headers, vec![("X-Existing".to_owned(), "yes".to_owned())]);
    assert_eq!(url, "https://example.test/path");
}
