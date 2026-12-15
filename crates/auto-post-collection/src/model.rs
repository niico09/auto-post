//! In-memory model of a Postman Collection (v2.1 subset) used by the runtime.
//!
//! The model is the contract between import/export (`postman`), auth, scripts,
//! assertions and the collection runner. See `odd/tasks/postman-core.md`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A whole collection: metadata, item tree, collection variables, inherited
/// auth and default scripts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Collection {
    pub name: String,
    pub description: Option<String>,
    pub items: Vec<Item>,
    pub variables: Vec<Variable>,
    pub auth: Option<Auth>,
    pub scripts: Scripts,
}

/// An entry of the collection tree: either a folder or a request.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Folder(Folder),
    Request(RequestItem),
}

/// A folder: nests items and may define variables, auth and scripts that
/// requests below it inherit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Folder {
    pub name: String,
    pub description: Option<String>,
    pub items: Vec<Item>,
    pub variables: Vec<Variable>,
    pub auth: Option<Auth>,
    pub scripts: Scripts,
}

/// A single HTTP request with its scripts and declarative assertions.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestItem {
    pub name: String,
    pub description: Option<String>,
    /// Uppercase method: GET, POST, PUT, PATCH, DELETE, HEAD or OPTIONS.
    pub method: String,
    /// Raw URL, may contain `{{var}}` templates.
    pub url: String,
    pub headers: Vec<Header>,
    pub body: Option<Body>,
    pub auth: Option<Auth>,
    pub scripts: Scripts,
    pub assertions: Vec<Assertion>,
}

/// One request header; `disabled` headers are not sent nor exported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub value: String,
    pub disabled: bool,
}

/// Request body variants supported in phase 1.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Raw {
        content: String,
        language: Option<String>,
    },
    UrlEncoded(Vec<KeyValue>),
}

/// A key/value pair (urlencoded bodies, etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyValue {
    pub key: String,
    pub value: String,
    pub disabled: bool,
}

/// Auth helper settings; inheritable collection → folder → item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auth {
    NoAuth,
    Bearer {
        token: String,
    },
    Basic {
        username: String,
        password: String,
    },
    ApiKey {
        key: String,
        value: String,
        location: ApiKeyLocation,
    },
}

/// Where an API key is injected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKeyLocation {
    Header,
    Query,
}

/// Script bodies attached to a collection, folder or request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Scripts {
    pub prerequest: Option<String>,
    pub test: Option<String>,
}

/// A variable definition (collection, folder, environment or globals).
#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    pub key: String,
    pub value: Value,
    pub secret: bool,
    pub enabled: bool,
}

/// Declarative assertion attached to a request (`x-auto-post-assertions`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Assertion {
    StatusEquals { value: u16 },
    StatusIn { values: Vec<u16> },
    JsonExists { path: String },
    JsonEquals { path: String, value: Value },
    BodyContains { value: String },
    HeaderEquals { name: String, value: String },
    HeaderContains { name: String, value: String },
    DurationBelowMs { value: u64 },
}
