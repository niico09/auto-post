use auto_post_core::manifest::HttpMethod;
use serde_json::{Map, Value};

use crate::error::ImportError;
use crate::model::{
    ApiKeyLocation, Assertion, Auth, Body, Collection, Folder, Header, Item, KeyValue, RequestItem,
    Scripts, Variable,
};
use crate::variables::percent_encode;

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
    let mut host = string_array(required_field(object, "host", path)?, &host_path)?.join(".");
    if let Some(port) = optional_non_empty_string(object, "port", path)? {
        host.push(':');
        host.push_str(port);
    }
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
                query.push(format!("{}={}", percent_encode(key), percent_encode(value)));
            }
        }
    }
    if !query.is_empty() {
        raw.push('?');
        raw.push_str(&query.join("&"));
    }
    if let Some(hash) = optional_non_empty_string(object, "hash", path)? {
        raw.push('#');
        raw.push_str(hash);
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

fn parse_scripts(object: &Map<String, Value>, parent_path: &str) -> Result<Scripts, ImportError> {
    let Some(value) = object.get("event") else {
        return Ok(Scripts::default());
    };
    if value.is_null() {
        return Ok(Scripts::default());
    }

    let events_path = child_path(parent_path, "event");
    let mut scripts = Scripts::default();
    for (index, value) in expect_array(value, &events_path)?.iter().enumerate() {
        let event_path = format!("{events_path}[{index}]");
        let event = expect_object(value, &event_path)?;
        let listen = required_string(event, "listen", &event_path)?;
        let script_path = child_path(&event_path, "script");
        let script = expect_object(required_field(event, "script", &event_path)?, &script_path)?;
        if script.contains_key("src") {
            return Err(ImportError::invalid(
                child_path(&script_path, "src"),
                "unsupported script source",
            ));
        }
        let exec_path = child_path(&script_path, "exec");
        let source =
            string_array(required_field(script, "exec", &script_path)?, &exec_path)?.join("\n");
        match listen {
            "prerequest" => append_script(&mut scripts.prerequest, source),
            "test" => append_script(&mut scripts.test, source),
            unsupported => {
                return Err(ImportError::invalid(
                    child_path(&event_path, "listen"),
                    format!("unsupported event listen `{unsupported}`"),
                ));
            }
        }
    }
    Ok(scripts)
}

fn append_script(target: &mut Option<String>, source: String) {
    match target {
        Some(existing) => {
            existing.push('\n');
            existing.push_str(&source);
        }
        None => *target = Some(source),
    }
}

fn parse_optional_auth(
    object: &Map<String, Value>,
    parent_path: &str,
) -> Result<Option<Auth>, ImportError> {
    let Some(value) = object.get("auth") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }

    let path = child_path(parent_path, "auth");
    let auth = expect_object(value, &path)?;
    let kind = required_string(auth, "type", &path)?;
    match kind {
        "noauth" => Ok(Some(Auth::NoAuth)),
        "bearer" => Ok(Some(Auth::Bearer {
            token: auth_parameter(auth, "bearer", "token", &path)?,
        })),
        "basic" => Ok(Some(Auth::Basic {
            username: auth_parameter(auth, "basic", "username", &path)?,
            password: auth_parameter(auth, "basic", "password", &path)?,
        })),
        "apikey" => {
            let key = auth_parameter(auth, "apikey", "key", &path)?;
            let value = auth_parameter(auth, "apikey", "value", &path)?;
            let location_value = auth_parameter(auth, "apikey", "in", &path)?;
            let location = match location_value.as_str() {
                "" | "header" => ApiKeyLocation::Header,
                "query" => ApiKeyLocation::Query,
                unsupported => {
                    return Err(ImportError::invalid(
                        child_path(&path, "apikey"),
                        format!("unsupported api key location `{unsupported}`"),
                    ));
                }
            };
            Ok(Some(Auth::ApiKey {
                key,
                value,
                location,
            }))
        }
        unsupported => Err(ImportError::invalid(
            child_path(&path, "type"),
            format!("unsupported auth type `{unsupported}`"),
        )),
    }
}

fn auth_parameter(
    auth: &Map<String, Value>,
    kind: &str,
    parameter: &str,
    auth_path: &str,
) -> Result<String, ImportError> {
    let Some(value) = auth.get(kind) else {
        return Ok(String::new());
    };
    if value.is_null() {
        return Ok(String::new());
    }
    let parameters_path = child_path(auth_path, kind);
    for (index, value) in expect_array(value, &parameters_path)?.iter().enumerate() {
        let entry_path = format!("{parameters_path}[{index}]");
        let entry = expect_object(value, &entry_path)?;
        let Some(key) = entry.get("key") else {
            continue;
        };
        let key = key
            .as_str()
            .ok_or_else(|| ImportError::invalid(child_path(&entry_path, "key"), EXPECTED_STRING))?;
        if key != parameter {
            continue;
        }
        return match entry.get("value") {
            None | Some(Value::Null) => Ok(String::new()),
            Some(Value::String(value)) => Ok(value.clone()),
            Some(_) => Err(ImportError::invalid(
                child_path(&entry_path, "value"),
                EXPECTED_STRING,
            )),
        };
    }
    Ok(String::new())
}

fn parse_variables(
    object: &Map<String, Value>,
    parent_path: &str,
) -> Result<Vec<Variable>, ImportError> {
    let Some(value) = object.get("variable") else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let variables_path = child_path(parent_path, "variable");
    expect_array(value, &variables_path)?
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("{variables_path}[{index}]");
            let object = expect_object(value, &path)?;
            let secret = match object.get("type") {
                None | Some(Value::Null) => false,
                Some(kind) => {
                    kind.as_str().ok_or_else(|| {
                        ImportError::invalid(child_path(&path, "type"), EXPECTED_STRING)
                    })? == "secret"
                }
            };
            Ok(Variable {
                key: required_string(object, "key", &path)?.to_owned(),
                value: required_field(object, "value", &path)?.clone(),
                secret,
                enabled: !parse_disabled(object, &path)?,
            })
        })
        .collect()
}

fn parse_assertions(
    object: &Map<String, Value>,
    parent_path: &str,
) -> Result<Vec<Assertion>, ImportError> {
    let Some(value) = object.get("x-auto-post-assertions") else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let assertions_path = child_path(parent_path, "x-auto-post-assertions");
    expect_array(value, &assertions_path)?
        .iter()
        .enumerate()
        .map(|(index, value)| {
            serde_json::from_value(value.clone()).map_err(|error| {
                ImportError::invalid(format!("{assertions_path}[{index}]"), error.to_string())
            })
        })
        .collect()
}

fn parse_description(
    object: &Map<String, Value>,
    parent_path: &str,
) -> Result<Option<String>, ImportError> {
    let Some(value) = object.get("description") else {
        return Ok(None);
    };
    match value {
        Value::Null => Ok(None),
        Value::String(description) => Ok(Some(description.clone())),
        Value::Object(description) => {
            let path = child_path(parent_path, "description");
            Ok(Some(
                required_string(description, "content", &path)?.to_owned(),
            ))
        }
        _ => Err(ImportError::invalid(
            child_path(parent_path, "description"),
            EXPECTED_STRING,
        )),
    }
}

fn optional_non_empty_string<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    parent_path: &str,
) -> Result<Option<&'a str>, ImportError> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.is_empty() => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.as_str())),
        Some(_) => Err(ImportError::invalid(
            child_path(parent_path, field),
            EXPECTED_STRING,
        )),
    }
}

fn parse_disabled(object: &Map<String, Value>, parent_path: &str) -> Result<bool, ImportError> {
    match object.get("disabled") {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(disabled)) => Ok(*disabled),
        Some(_) => Err(ImportError::invalid(
            child_path(parent_path, "disabled"),
            "expected a boolean",
        )),
    }
}

fn required_string<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    parent_path: &str,
) -> Result<&'a str, ImportError> {
    let value = required_field(object, field, parent_path)?;
    value
        .as_str()
        .ok_or_else(|| ImportError::invalid(child_path(parent_path, field), EXPECTED_STRING))
}

fn required_field<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    parent_path: &str,
) -> Result<&'a Value, ImportError> {
    object
        .get(field)
        .ok_or_else(|| ImportError::invalid(child_path(parent_path, field), "missing field"))
}

fn expect_object<'a>(value: &'a Value, path: &str) -> Result<&'a Map<String, Value>, ImportError> {
    value
        .as_object()
        .ok_or_else(|| ImportError::invalid(path, "expected an object"))
}

fn expect_array<'a>(value: &'a Value, path: &str) -> Result<&'a Vec<Value>, ImportError> {
    value
        .as_array()
        .ok_or_else(|| ImportError::invalid(path, "expected an array"))
}

fn string_array(value: &Value, path: &str) -> Result<Vec<String>, ImportError> {
    expect_array(value, path)?
        .iter()
        .enumerate()
        .map(|(index, value)| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| ImportError::invalid(format!("{path}[{index}]"), EXPECTED_STRING))
        })
        .collect()
}

fn child_path(parent: &str, field: &str) -> String {
    if parent.is_empty() {
        field.to_owned()
    } else {
        format!("{parent}.{field}")
    }
}
