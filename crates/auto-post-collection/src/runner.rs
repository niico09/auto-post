//! Collection runner: executes request items in document order, runs scripts
//! and assertions and produces a [`RunReport`]. Contract: S9.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Instant;

use auto_post_core::http::{
    mask_header_value, HttpClient, HttpError, HttpRequest, HttpResponse, RequestBody,
};
use auto_post_core::manifest::HttpMethod;
use serde_json::Value;

use crate::assertions::evaluate_assertions;
use crate::auth::{apply_auth, effective_auth};
use crate::environment::Environment;
use crate::error::{RunError, TemplateError};
use crate::model::{Body, Collection, Folder, Item, RequestItem};
use crate::report::{HeaderOut, ItemResult, ResponseSnapshot, RunReport, TestResult};
use crate::script::{run_script, status_phrase, ScriptContext, ScriptRequest, ScriptResponse};
use crate::variables::{
    collect_secrets, percent_encode, redact_secrets, resolve_string, VariableStore,
};

/// Subtree/item selection; empty lists mean "run everything".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunSelection {
    pub folders: Vec<String>,
    pub items: Vec<String>,
}

/// Inputs of one collection run. Mutations made by scripts live only in memory.
#[derive(Debug, Clone, PartialEq)]
pub struct RunOptions {
    pub environment: Environment,
    pub globals: Environment,
    /// `--var` overrides for the environment scope (highest in that scope).
    pub overrides: BTreeMap<String, Value>,
    pub selection: RunSelection,
}

/// Runs the selected request items of `collection` against `http`.
pub async fn run_collection(
    collection: &Collection,
    options: RunOptions,
    http: &dyn HttpClient,
) -> Result<RunReport, RunError> {
    let planned = select(collect_items(collection), &options.selection)?;

    let secrets = collect_secrets(&options.environment, &options.globals);

    let mut environment = scope_map(&options.environment);
    environment.extend(options.overrides.clone());
    let mut collection_vars = BTreeMap::new();
    for variable in collection.variables.iter().filter(|v| v.enabled) {
        collection_vars.insert(variable.key.clone(), variable.value.clone());
    }
    let mut state = RunState {
        collection_vars,
        environment,
        globals: scope_map(&options.globals),
    };

    let mut items = Vec::with_capacity(planned.len());
    let mut passed = 0usize;
    for planned in &planned {
        let result = execute_item(planned, collection, &mut state, &secrets, http).await;
        if result.passed {
            passed += 1;
        }
        items.push(result);
    }
    let failed = items.len() - passed;
    Ok(RunReport {
        collection: collection.name.clone(),
        passed,
        failed,
        items,
    })
}

/// Shared mutable runtime state across the items of one run.
struct RunState {
    collection_vars: BTreeMap<String, Value>,
    environment: BTreeMap<String, Value>,
    globals: BTreeMap<String, Value>,
}

/// One request item with its ancestor folder chain (outer → inner).
struct Planned<'a> {
    item: &'a RequestItem,
    folders: Vec<&'a Folder>,
    folder_names: Vec<String>,
}

fn collect_items<'a>(collection: &'a Collection) -> Vec<Planned<'a>> {
    let mut out = Vec::new();
    let mut chain = Vec::new();
    walk(&collection.items, &mut chain, &mut out);
    out
}

fn walk<'a>(items: &'a [Item], chain: &mut Vec<&'a Folder>, out: &mut Vec<Planned<'a>>) {
    for item in items {
        match item {
            Item::Folder(folder) => {
                chain.push(folder);
                walk(&folder.items, chain, out);
                chain.pop();
            }
            Item::Request(request) => out.push(Planned {
                item: request,
                folders: chain.clone(),
                folder_names: chain.iter().map(|folder| folder.name.clone()).collect(),
            }),
        }
    }
}

fn select<'a>(
    all: Vec<Planned<'a>>,
    selection: &RunSelection,
) -> Result<Vec<Planned<'a>>, RunError> {
    if selection.folders.is_empty() && selection.items.is_empty() {
        return Ok(all);
    }
    for name in &selection.folders {
        if !all.iter().any(|p| p.folder_names.contains(name)) {
            return Err(RunError::FolderNotFound { name: name.clone() });
        }
    }
    for name in &selection.items {
        if !all.iter().any(|p| &p.item.name == name) {
            return Err(RunError::ItemNotFound { name: name.clone() });
        }
    }
    Ok(all
        .into_iter()
        .filter(|p| {
            p.folder_names
                .iter()
                .any(|folder| selection.folders.contains(folder))
                || selection.items.contains(&p.item.name)
        })
        .collect())
}

fn scope_map(environment: &Environment) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    for variable in environment.enabled() {
        map.insert(variable.key.clone(), variable.value.clone());
    }
    map
}

/// Folder variables overlay the collection scope (outer → inner, inner wins).
fn folder_overlay(folders: &[&Folder]) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    for folder in folders {
        for variable in folder.variables.iter().filter(|v| v.enabled) {
            map.insert(variable.key.clone(), variable.value.clone());
        }
    }
    map
}

fn effective_collection_vars(state: &RunState, folders: &[&Folder]) -> BTreeMap<String, Value> {
    let mut map = state.collection_vars.clone();
    map.extend(folder_overlay(folders));
    map
}

/// Writes script mutations back to the run state so they survive to the next
/// item. Folder overlays are static: only values changed by scripts persist
/// as collection variables.
fn sync_state(
    state: &mut RunState,
    store: VariableStore,
    initial_collection: &BTreeMap<String, Value>,
    folder_overlay: &BTreeMap<String, Value>,
) {
    state.environment = store.environment;
    state.globals = store.globals;
    // Variables removed by scripts disappear from the run-wide map.
    for key in initial_collection.keys() {
        if !store.collection.contains_key(key) && !folder_overlay.contains_key(key) {
            state.collection_vars.remove(key);
        }
    }
    // Values changed by scripts persist; untouched folder overlays stay static.
    for (key, value) in store.collection {
        if folder_overlay.get(&key) == Some(&value) {
            continue;
        }
        state.collection_vars.insert(key, value);
    }
}

async fn execute_item(
    planned: &Planned<'_>,
    collection: &Collection,
    state: &mut RunState,
    secrets: &[String],
    http: &dyn HttpClient,
) -> ItemResult {
    let item = planned.item;
    let mut path = planned.folder_names.clone();
    path.push(item.name.clone());

    let initial_collection = effective_collection_vars(state, &planned.folders);
    let overlay = folder_overlay(&planned.folders);
    let mut store = VariableStore {
        local: BTreeMap::new(),
        environment: state.environment.clone(),
        collection: initial_collection.clone(),
        globals: state.globals.clone(),
    };
    let mut script_request = ScriptRequest {
        method: item.method.clone(),
        url: item.url.clone(),
        headers: item
            .headers
            .iter()
            .filter(|header| !header.disabled)
            .map(|header| (header.name.clone(), header.value.clone()))
            .collect(),
    };

    let mut tests = Vec::new();
    let mut logs = Vec::new();
    let mut error = run_scripts(
        collect_scripts(collection, &planned.folders, item, ScriptPhase::Prerequest),
        ScriptPhase::Prerequest,
        &mut store,
        &mut script_request,
        None,
        &mut tests,
        &mut logs,
    );
    let mut response_snapshot = None;
    let mut reported_url = redact_secrets(&item.url, secrets);

    if error.is_none() {
        error = async {
            let prepared =
                prepare_request(item, collection, &planned.folders, &script_request, &store)
                    .map_err(|error| error.to_string())?;
            reported_url = redact_secrets(&prepared.url, secrets);
            let (response, script_response, snapshot, duration_ms) =
                send_and_snapshot(&prepared, http)
                    .await
                    .map_err(|error| redact_secrets(&error.to_string(), secrets))?;
            tests.extend(evaluate_assertions(
                &item.assertions,
                &response,
                duration_ms,
            ));
            response_snapshot = Some(snapshot);

            let post_headers: BTreeMap<String, String> = prepared.headers.iter().cloned().collect();
            let mut post_request = ScriptRequest {
                method: item.method.clone(),
                url: prepared.url.clone(),
                headers: post_headers.into_iter().collect(),
            };
            if let Some(error) = run_scripts(
                collect_scripts(collection, &planned.folders, item, ScriptPhase::Test),
                ScriptPhase::Test,
                &mut store,
                &mut post_request,
                Some(&script_response),
                &mut tests,
                &mut logs,
            ) {
                return Err(error);
            }
            Ok(())
        }
        .await
        .err();
    }

    let passed = error.is_none() && tests.iter().all(|test| test.passed);
    sync_state(state, store, &initial_collection, &overlay);
    ItemResult {
        name: item.name.clone(),
        path,
        method: item.method.to_ascii_uppercase(),
        url: reported_url,
        response: response_snapshot,
        tests,
        logs,
        error,
        passed,
    }
}

#[derive(Clone, Copy)]
enum ScriptPhase {
    Prerequest,
    Test,
}

/// Scripts in execution order: pre-request runs outside-in, tests inside-out.
fn collect_scripts<'a>(
    collection: &'a Collection,
    folders: &[&'a Folder],
    item: &'a RequestItem,
    phase: ScriptPhase,
) -> Vec<(ScriptOrigin<'a>, &'a str)> {
    let mut scripts = Vec::new();
    match phase {
        ScriptPhase::Prerequest => {
            if let Some(source) = collection.scripts.prerequest.as_deref() {
                scripts.push((ScriptOrigin::Collection, source));
            }
            for folder in folders {
                if let Some(source) = folder.scripts.prerequest.as_deref() {
                    scripts.push((ScriptOrigin::Folder(&folder.name), source));
                }
            }
            if let Some(source) = item.scripts.prerequest.as_deref() {
                scripts.push((ScriptOrigin::Request(&item.name), source));
            }
        }
        ScriptPhase::Test => {
            if let Some(source) = item.scripts.test.as_deref() {
                scripts.push((ScriptOrigin::Request(&item.name), source));
            }
            for folder in folders.iter().rev() {
                if let Some(source) = folder.scripts.test.as_deref() {
                    scripts.push((ScriptOrigin::Folder(&folder.name), source));
                }
            }
            if let Some(source) = collection.scripts.test.as_deref() {
                scripts.push((ScriptOrigin::Collection, source));
            }
        }
    }
    scripts
}

fn run_scripts(
    scripts: Vec<(ScriptOrigin<'_>, &str)>,
    phase: ScriptPhase,
    store: &mut VariableStore,
    request: &mut ScriptRequest,
    response: Option<&ScriptResponse>,
    tests: &mut Vec<TestResult>,
    logs: &mut Vec<String>,
) -> Option<String> {
    let prefix = match phase {
        ScriptPhase::Prerequest => "pre-request",
        ScriptPhase::Test => "test",
    };
    for (origin, source) in scripts {
        let context = ScriptContext {
            variables: store,
            request,
            response,
        };
        match run_script(source, context) {
            Ok(outcome) => {
                tests.extend(outcome.tests);
                logs.extend(outcome.logs);
            }
            Err(error) => return Some(format!("{prefix} script at {origin}: {error}")),
        }
    }
    None
}

async fn send_and_snapshot(
    prepared: &Prepared,
    http: &dyn HttpClient,
) -> Result<(HttpResponse, ScriptResponse, ResponseSnapshot, u64), HttpError> {
    let request = HttpRequest {
        method: prepared.method,
        url: prepared.url.clone(),
        headers: prepared.headers.iter().cloned().collect(),
        body: prepared.body.clone().map(RequestBody::Text),
    };
    let started = Instant::now();
    let response = http.send(request).await?;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let script_response = ScriptResponse {
        code: response.status(),
        status: status_phrase(response.status()).to_owned(),
        headers: response
            .headers()
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
        body: response.body_text().to_owned(),
        response_time_ms: duration_ms,
    };
    let snapshot = ResponseSnapshot {
        status: response.status(),
        headers: response
            .headers()
            .iter()
            .map(|(name, value)| HeaderOut {
                name: name.clone(),
                value: mask_header_value(name, value).to_owned(),
            })
            .collect(),
        body: response.body_text().to_owned(),
        duration_ms,
    };
    Ok((response, script_response, snapshot, duration_ms))
}

/// The resolved request ready to send.
struct Prepared {
    method: HttpMethod,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

#[derive(Debug, thiserror::Error)]
enum PrepareError {
    #[error(transparent)]
    Template(#[from] TemplateError),
    #[error("unsupported method `{method}`")]
    UnsupportedMethod { method: String },
}

fn prepare_request(
    item: &RequestItem,
    collection: &Collection,
    folders: &[&Folder],
    script_request: &ScriptRequest,
    store: &VariableStore,
) -> Result<Prepared, PrepareError> {
    let mut url = resolve_string(&script_request.url, store)?;

    // Enabled/mutated headers, resolved; duplicate names (case-insensitive) keep the last.
    let mut headers: Vec<(String, String)> = Vec::new();
    for (name, value) in &script_request.headers {
        let name = resolve_string(name, store)?;
        let value = resolve_string(value, store)?;
        if let Some(existing) = headers
            .iter_mut()
            .find(|(existing, _)| existing.eq_ignore_ascii_case(&name))
        {
            *existing = (name, value);
        } else {
            headers.push((name, value));
        }
    }

    let mut default_content_type: Option<&'static str> = None;
    let body = match &item.body {
        None => None,
        Some(Body::Raw { content, language }) => {
            let text = resolve_string(content, store)?;
            default_content_type = match language.as_deref().map(str::to_ascii_lowercase).as_deref()
            {
                Some("json") => Some("application/json"),
                Some("xml") => Some("application/xml"),
                Some("text") => Some("text/plain"),
                _ => None,
            };
            Some(text)
        }
        Some(Body::UrlEncoded(pairs)) => {
            let mut encoded = Vec::new();
            for pair in pairs.iter().filter(|pair| !pair.disabled) {
                let key = resolve_string(&pair.key, store)?;
                let value = resolve_string(&pair.value, store)?;
                encoded.push(format!(
                    "{}={}",
                    percent_encode(&key),
                    percent_encode(&value)
                ));
            }
            default_content_type = Some("application/x-www-form-urlencoded");
            Some(encoded.join("&"))
        }
    };
    if let Some(default) = default_content_type {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".to_owned(), default.to_owned()));
        }
    }

    if let Some(auth) = effective_auth(collection, folders, item) {
        apply_auth(auth, store, &mut headers, &mut url)?;
    }

    Ok(Prepared {
        method: http_method(&item.method)?,
        url,
        headers,
        body,
    })
}

fn http_method(method: &str) -> Result<HttpMethod, PrepareError> {
    HttpMethod::parse(method).ok_or_else(|| PrepareError::UnsupportedMethod {
        method: method.to_ascii_uppercase(),
    })
}

/// Where a script lives, for error messages.
enum ScriptOrigin<'a> {
    Collection,
    Folder(&'a str),
    Request(&'a str),
}

impl fmt::Display for ScriptOrigin<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScriptOrigin::Collection => write!(f, "collection"),
            ScriptOrigin::Folder(name) => write!(f, "folder \"{name}\""),
            ScriptOrigin::Request(name) => write!(f, "request \"{name}\""),
        }
    }
}
