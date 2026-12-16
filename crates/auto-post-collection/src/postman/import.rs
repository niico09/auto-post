use auto_post_core::manifest::HttpMethod;
use serde_json::{Map, Value};

use crate::error::ImportError;
use crate::model::{
    ApiKeyLocation, Assertion, Auth, Body, Collection, Folder, Header, Item, KeyValue, RequestItem,
    Scripts, Variable,
};

const EXPECTED_STRING: &str = "expected a string";

/// Parses a Postman Collection v2.1 JSON document into the runtime model.
pub fn import_collection(input: &str) -> Result<Collection, ImportError> {
    let value = serde_json::from_str(input)?;
    import_value(&value)
}

/// Same as [`import_collection`] over an already-parsed JSON value.
pub fn import_value(value: &Value) -> Result<Collection, ImportError> {
    let root = expect_object(value, "$")?;
    let info_value = required_field(root, "info", "")?;
    let info = expect_object(info_value, "info")?;
    let name = required_string(info, "name", "info")?.to_owned();
    let description = parse_description(info, "info")?;
    let items = expect_array(required_field(root, "item", "")?, "item")?
        .iter()
        .enumerate()
        .map(|(index, item)| parse_item(item, &format!("item[{index}]")))
        .collect::<Result<Vec<_>, _>>()?;
    let variables = parse_variables(root, "")?;
    let auth = parse_optional_auth(root, "")?;
    let scripts = parse_scripts(root, "")?;

    Ok(Collection {
        name,
        description,
        items,
        variables,
        auth,
        scripts,
    })
}

fn parse_item(value: &Value, path: &str) -> Result<Item, ImportError> {
    let object = expect_object(value, path)?;
    if object.contains_key("request") {
        parse_request_item(object, path).map(Item::Request)
    } else {
        parse_folder(object, path).map(Item::Folder)
    }
}

fn parse_folder(object: &Map<String, Value>, path: &str) -> Result<Folder, ImportError> {
    let name = required_string(object, "name", path)?.to_owned();
    let description = parse_description(object, path)?;
    let item_path = child_path(path, "item");
    let items = expect_array(required_field(object, "item", path)?, &item_path)?
        .iter()
        .enumerate()
        .map(|(index, item)| parse_item(item, &format!("{item_path}[{index}]")))
        .collect::<Result<Vec<_>, _>>()?;
    let variables = parse_variables(object, path)?;
    let auth = parse_optional_auth(object, path)?;
    let scripts = parse_scripts(object, path)?;

    Ok(Folder {
        name,
        description,
        items,
        variables,
        auth,
        scripts,
    })
}

fn parse_request_item(object: &Map<String, Value>, path: &str) -> Result<RequestItem, ImportError> {
    let name = required_string(object, "name", path)?.to_owned();
    let description = parse_description(object, path)?;
    let request_path = child_path(path, "request");
    let request = expect_object(required_field(object, "request", path)?, &request_path)?;

    let method_path = child_path(&request_path, "method");
    let raw_method = required_string(request, "method", &request_path)?;
    let method = raw_method.to_uppercase();
    if HttpMethod::parse(raw_method).is_none() {
        return Err(ImportError::invalid(
            method_path,
            format!("unsupported method `{method}`"),
        ));
    }

    let url = parse_url(
        required_field(request, "url", &request_path)?,
        &child_path(&request_path, "url"),
    )?;
    let headers = parse_headers(request, &request_path)?;
    let body = parse_optional_body(request, &request_path)?;
    let auth = parse_optional_auth(request, &request_path)?;
    let scripts = parse_scripts(object, path)?;
    let assertions = parse_assertions(object, path)?;

    Ok(RequestItem {
        name,
        description,
        method,
        url,
        headers,
        body,
        auth,
        scripts,
        assertions,
    })
}

fn parse_url(value: &Value, path: &str) -> Result<String, ImportError> {
    if let Some(raw) = value.as_str() {
        return Ok(raw.to_owned());
    }

    let object = expect_object(value, path)?;
    if object.contains_key("raw") {
        return Ok(required_string(object, "raw", path)?.to_owned());
    }

    let protocol = required_string(object, "protocol", path)?;
    let host_path = child_path(path, "host");
    let host = string_array(required_field(object, "host", path)?, &host_path)?.join(".");
    let path_path = child_path(path, "path");
    let path_segments = string_array(required_field(object, "path", path)?, &path_path)?.join("/");
    let mut raw = format!("{protocol}://{host}/{path_segments}");

    let mut query = Vec::new();
    if let Some(value) = object.get("query") {
        let query_path = child_path(path, "query");
        for (index, value) in expect_array(value, &query_path)?.iter().enumerate() {
            let entry_path = format!("{query_path}[{index}]");
            let entry = expect_object(value, &entry_path)?;
            let key = required_string(entry, "key", &entry_path)?;
            let value = required_string(entry, "value", &entry_path)?;
            if !parse_disabled(entry, &entry_path)? {
                query.push(format!("{key}={value}"));
            }
        }
    }
    if !query.is_empty() {
        raw.push('?');
        raw.push_str(&query.join("&"));
    }

    Ok(raw)
}

fn parse_headers(
    request: &Map<String, Value>,
    request_path: &str,
) -> Result<Vec<Header>, ImportError> {
    let Some(value) = request.get("header") else {
        return Ok(Vec::new());
    };
    let headers_path = child_path(request_path, "header");
    expect_array(value, &headers_path)?
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("{headers_path}[{index}]");
            let object = expect_object(value, &path)?;
            Ok(Header {
                name: required_string(object, "key", &path)?.to_owned(),
                value: required_string(object, "value", &path)?.to_owned(),
                disabled: parse_disabled(object, &path)?,
            })
        })
        .collect()
}

fn parse_optional_body(
    request: &Map<String, Value>,
    request_path: &str,
) -> Result<Option<Body>, ImportError> {
    let Some(value) = request.get("body") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }

    let path = child_path(request_path, "body");
    let object = expect_object(value, &path)?;
    let mode_path = child_path(&path, "mode");
    let mode = required_string(object, "mode", &path)?;
    match mode {
        "raw" => {
            let content = required_string(object, "raw", &path)?.to_owned();
            let language = parse_raw_language(object, &path)?;
            Ok(Some(Body::Raw { content, language }))
        }
        "urlencoded" => {
            let values_path = child_path(&path, "urlencoded");
            let values = expect_array(required_field(object, "urlencoded", &path)?, &values_path)?
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    let entry_path = format!("{values_path}[{index}]");
                    let entry = expect_object(value, &entry_path)?;
                    Ok(KeyValue {
                        key: required_string(entry, "key", &entry_path)?.to_owned(),
                        value: required_string(entry, "value", &entry_path)?.to_owned(),
                        disabled: parse_disabled(entry, &entry_path)?,
                    })
                })
                .collect::<Result<Vec<_>, ImportError>>()?;
            Ok(Some(Body::UrlEncoded(values)))
        }
        unsupported => Err(ImportError::invalid(
            mode_path,
            format!("unsupported body mode `{unsupported}`"),
        )),
    }
}

fn parse_raw_language(
    body: &Map<String, Value>,
    body_path: &str,
) -> Result<Option<String>, ImportError> {
    let Some(options_value) = body.get("options") else {
        return Ok(None);
    };
    if options_value.is_null() {
        return Ok(None);
    }
    let options_path = child_path(body_path, "options");
    let options = expect_object(options_value, &options_path)?;
    let Some(raw_value) = options.get("raw") else {
        return Ok(None);
    };
    if raw_value.is_null() {
        return Ok(None);
    }
    let raw_path = child_path(&options_path, "raw");
    let raw = expect_object(raw_value, &raw_path)?;
    match raw.get("language") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(language)) => Ok(Some(language.clone())),
        Some(_) => Err(ImportError::invalid(
            child_path(&raw_path, "language"),
            EXPECTED_STRING,
        )),
    }
}

