use serde_json::{json, Map, Value};

use super::SCHEMA;
use crate::error::ExportError;
use crate::model::{
    ApiKeyLocation, Auth, Body, Collection, Folder, Item, RequestItem, Scripts, Variable,
};

/// Serializes a [`Collection`] as a canonical Postman Collection v2.1 document.
pub fn export_collection(collection: &Collection) -> Result<Value, ExportError> {
    let mut info = Map::new();
    info.insert("name".into(), json!(collection.name));
    info.insert("schema".into(), json!(SCHEMA));
    if let Some(description) = &collection.description {
        info.insert("description".into(), json!(description));
    }

    let items = collection
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| export_item(item, &format!("item[{index}]")))
        .collect::<Result<Vec<_>, _>>()?;

    let mut root = Map::new();
    root.insert("info".into(), Value::Object(info));
    root.insert("item".into(), Value::Array(items));
    if !collection.variables.is_empty() {
        root.insert("variable".into(), export_variables(&collection.variables));
    }
    if let Some(auth) = &collection.auth {
        root.insert("auth".into(), export_auth(auth));
    }
    if let Some(events) = export_events(&collection.scripts) {
        root.insert("event".into(), events);
    }

    Ok(Value::Object(root))
}

fn export_item(item: &Item, path: &str) -> Result<Value, ExportError> {
    match item {
        Item::Folder(folder) => export_folder(folder, path),
        Item::Request(request) => export_request(request, path),
    }
}

fn export_folder(folder: &Folder, path: &str) -> Result<Value, ExportError> {
    let items = folder
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| export_item(item, &format!("{path}.item[{index}]")))
        .collect::<Result<Vec<_>, _>>()?;

    let mut object = Map::new();
    object.insert("name".into(), json!(folder.name));
    if let Some(description) = &folder.description {
        object.insert("description".into(), json!(description));
    }
    object.insert("item".into(), Value::Array(items));
    if !folder.variables.is_empty() {
        object.insert("variable".into(), export_variables(&folder.variables));
    }
    if let Some(auth) = &folder.auth {
        object.insert("auth".into(), export_auth(auth));
    }
    if let Some(events) = export_events(&folder.scripts) {
        object.insert("event".into(), events);
    }
    Ok(Value::Object(object))
}

fn export_request(request: &RequestItem, path: &str) -> Result<Value, ExportError> {
    let headers = request
        .headers
        .iter()
        .map(|header| {
            let mut object = Map::new();
            object.insert("key".into(), json!(header.name));
            object.insert("value".into(), json!(header.value));
            object.insert("type".into(), json!("text"));
            if header.disabled {
                object.insert("disabled".into(), json!(true));
            }
            Value::Object(object)
        })
        .collect();

    let mut request_object = Map::new();
    request_object.insert("method".into(), json!(request.method));
    request_object.insert("header".into(), Value::Array(headers));
    request_object.insert("url".into(), json!(request.url));
    if let Some(body) = &request.body {
        request_object.insert("body".into(), export_body(body));
    }
    if let Some(auth) = &request.auth {
        request_object.insert("auth".into(), export_auth(auth));
    }

    let mut object = Map::new();
    object.insert("name".into(), json!(request.name));
    if let Some(description) = &request.description {
        object.insert("description".into(), json!(description));
    }
    object.insert("request".into(), Value::Object(request_object));
    if let Some(events) = export_events(&request.scripts) {
        object.insert("event".into(), events);
    }
    if !request.assertions.is_empty() {
        let assertions =
            serde_json::to_value(&request.assertions).map_err(|error| ExportError {
                path: child_path(path, "x-auto-post-assertions"),
                message: error.to_string(),
            })?;
        object.insert("x-auto-post-assertions".into(), assertions);
    }
    Ok(Value::Object(object))
}

fn export_body(body: &Body) -> Value {
    match body {
        Body::Raw { content, language } => {
            let mut object = Map::new();
            object.insert("mode".into(), json!("raw"));
            object.insert("raw".into(), json!(content));
            if let Some(language) = language {
                object.insert("options".into(), json!({ "raw": { "language": language } }));
            }
            Value::Object(object)
        }
        Body::UrlEncoded(values) => {
            let values: Vec<Value> = values
                .iter()
                .map(|value| {
                    let mut object = Map::new();
                    object.insert("key".into(), json!(value.key));
                    object.insert("value".into(), json!(value.value));
                    object.insert("type".into(), json!("text"));
                    if value.disabled {
                        object.insert("disabled".into(), json!(true));
                    }
                    Value::Object(object)
                })
                .collect();
            json!({ "mode": "urlencoded", "urlencoded": values })
        }
    }
}

fn export_auth(auth: &Auth) -> Value {
    match auth {
        Auth::NoAuth => json!({ "type": "noauth" }),
        Auth::Bearer { token } => json!({
            "type": "bearer",
            "bearer": [{ "key": "token", "value": token, "type": "string" }]
        }),
        Auth::Basic { username, password } => json!({
            "type": "basic",
            "basic": [
                { "key": "username", "value": username, "type": "string" },
                { "key": "password", "value": password, "type": "string" }
            ]
        }),
        Auth::ApiKey {
            key,
            value,
            location,
        } => json!({
            "type": "apikey",
            "apikey": [
                { "key": "key", "value": key },
                { "key": "value", "value": value },
                {
                    "key": "in",
                    "value": match location {
                        ApiKeyLocation::Header => "header",
                        ApiKeyLocation::Query => "query",
                    }
                }
            ]
        }),
    }
}

fn export_events(scripts: &Scripts) -> Option<Value> {
    let mut events = Vec::new();
    for (listen, source) in [("prerequest", &scripts.prerequest), ("test", &scripts.test)] {
        if let Some(source) = source {
            events.push(json!({
                "listen": listen,
                "script": {
                    "type": "text/javascript",
                    "exec": source.split('\n').collect::<Vec<_>>(),
                }
            }));
        }
    }
    if events.is_empty() {
        None
    } else {
        Some(Value::Array(events))
    }
}

fn export_variables(variables: &[Variable]) -> Value {
    Value::Array(
        variables
            .iter()
            .map(|variable| {
                let value = auto_post_core::template::stringify(&variable.value);
                let mut exported = json!({ "key": variable.key, "value": value });
                if variable.secret {
                    exported["type"] = json!("secret");
                }
                if !variable.enabled {
                    exported["disabled"] = json!(true);
                }
                exported
            })
            .collect(),
    )
}

fn child_path(parent: &str, field: &str) -> String {
    if parent.is_empty() {
        field.to_owned()
    } else {
        format!("{parent}.{field}")
    }
}
