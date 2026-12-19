//! JavaScript sandbox (boa_engine) exposing the `pm.*` API.
//! Contract: S7.

use boa_engine::{
    js_string,
    object::{builtins::JsFunction, JsObject, ObjectInitializer},
    property::Attribute,
    Context, JsArgs, JsError, JsNativeError, JsResult, JsValue, NativeFunction, Source,
};
use serde_json::Value;

use crate::error::ScriptError;
use crate::report::TestResult;
use crate::variables::{resolve_string, Scope, VariableStore};

/// The request as seen and mutated by pre-request scripts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
}

impl ScriptRequest {
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    fn upsert_header(&mut self, key: String, value: String) {
        if let Some(position) = self
            .headers
            .iter()
            .position(|(existing, _)| existing.eq_ignore_ascii_case(&key))
        {
            self.headers[position] = (key, value);
        } else {
            self.headers.push((key, value));
        }
    }

    fn add_header(&mut self, key: String, value: String) {
        self.headers.push((key, value));
    }

    fn remove_header(&mut self, name: &str) {
        self.headers
            .retain(|(key, _)| !key.eq_ignore_ascii_case(name));
    }
}

/// The response visible to post-response scripts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptResponse {
    pub code: u16,
    /// Canonical HTTP reason phrase (see S7).
    pub status: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub response_time_ms: u64,
}

/// Everything a script can read or mutate. Fresh engine per invocation.
pub struct ScriptContext<'a> {
    pub variables: &'a mut VariableStore,
    pub request: &'a mut ScriptRequest,
    pub response: Option<&'a ScriptResponse>,
}

/// What a script produced: `pm.test` results and captured `console.*` lines.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScriptOutcome {
    pub tests: Vec<TestResult>,
    pub logs: Vec<String>,
}

/// Host data shared by the native functions installed in one short-lived context.
///
/// The pointers refer to the caller's stores. They are never exposed to JS and
/// the boa context (and therefore every closure containing this pointer) is
/// dropped before this function returns.
struct HostState {
    variables: *mut VariableStore,
    request: *mut ScriptRequest,
    response: Option<ScriptResponse>,
    tests: Vec<TestResult>,
    logs: Vec<String>,
}

impl HostState {
    fn push_test(&mut self, test: TestResult) {
        self.tests.push(test);
    }

    fn push_log(&mut self, log: String) {
        self.logs.push(log);
    }

    fn response(&self) -> Option<&ScriptResponse> {
        self.response.as_ref()
    }

    fn with<R>(host: *mut Self, f: impl FnOnce(&Self, &VariableStore, &ScriptRequest) -> R) -> R {
        // SAFETY: `run_script` keeps the host and its referents alive while the
        // synchronous boa context can invoke native functions.
        unsafe {
            let host = &*host;
            f(host, &*host.variables, &*host.request)
        }
    }

    fn with_mut<R>(
        host: *mut Self,
        f: impl FnOnce(&mut Self, &mut VariableStore, &mut ScriptRequest) -> R,
    ) -> R {
        // SAFETY: see `with`; boa executes synchronously on this thread, so no
        // other host reference can be active during this exclusive borrow.
        unsafe {
            let variables = (*host).variables;
            let request = (*host).request;
            f(&mut *host, &mut *variables, &mut *request)
        }
    }
}

fn native_fn(
    object: &mut ObjectInitializer<'_>,
    name: &str,
    length: usize,
    function: impl Fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue> + Copy + 'static,
) {
    object.function(
        NativeFunction::from_copy_closure(function),
        js_string!(name),
        length,
    );
}

/// Runs `source` in a fresh boa context wired to `ctx`.
pub fn run_script(source: &str, ctx: ScriptContext<'_>) -> Result<ScriptOutcome, ScriptError> {
    let mut host = HostState {
        variables: ctx.variables,
        request: ctx.request,
        response: ctx.response.cloned(),
        tests: Vec::new(),
        logs: Vec::new(),
    };
    let host_ptr = &mut host as *mut HostState;

    let mut context = Context::default();
    context
        .runtime_limits_mut()
        .set_loop_iteration_limit(1_000_000);

    if let Err(error) = install_pm(&mut context, host_ptr)
        .and_then(|()| context.eval(Source::from_bytes(EXPECT_PRELUDE)))
        .and_then(|_| context.eval(Source::from_bytes(source)))
    {
        return Err(ScriptError {
            message: error_message(&error, &mut context),
        });
    }

    Ok(ScriptOutcome {
        tests: host.tests,
        logs: host.logs,
    })
}

fn install_pm(context: &mut Context, host: *mut HostState) -> JsResult<()> {
    let mut pm = ObjectInitializer::new(context);
    let variables = variables_object(pm.context(), host, None);
    let environment = variables_object(pm.context(), host, Some(Scope::Environment));
    let globals = variables_object(pm.context(), host, Some(Scope::Globals));
    let collection = variables_object(pm.context(), host, Some(Scope::Collection));
    let request = request_object(pm.context(), host);
    let response = response_object(pm.context(), host);

    pm.property(js_string!("variables"), variables, Attribute::all());
    pm.property(js_string!("environment"), environment, Attribute::all());
    pm.property(js_string!("globals"), globals, Attribute::all());
    pm.property(
        js_string!("collectionVariables"),
        collection,
        Attribute::all(),
    );
    pm.property(js_string!("request"), request, Attribute::all());
    pm.property(js_string!("response"), response, Attribute::all());
    native_fn(&mut pm, "test", 2, move |_, args, context| {
        let name = string_arg(args, 0, context)?;
        let callback = args
            .get_or_undefined(1)
            .as_callable()
            .and_then(JsFunction::from_object)
            .ok_or_else(|| type_error("pm.test callback must be a function"))?;

        match callback.call(&JsValue::undefined(), &[], context) {
            Ok(result) => {
                let failure = if result.is_promise() {
                    Some("pm.test callback must be synchronous".to_owned())
                } else {
                    None
                };
                HostState::with_mut(host, |host, _, _| {
                    host.push_test(TestResult {
                        name,
                        passed: failure.is_none(),
                        error: failure,
                    });
                });
                Ok(JsValue::undefined())
            }
            Err(error) if error.as_engine().is_some() => Err(error),
            Err(error) => {
                let message = error_message(&error, context);
                HostState::with_mut(host, |host, _, _| {
                    host.push_test(TestResult {
                        name,
                        passed: false,
                        error: Some(message),
                    });
                });
                Ok(JsValue::undefined())
            }
        }
    });
    let pm = pm.build();
    context.register_global_property(js_string!("pm"), pm, Attribute::all())?;

    let mut console = ObjectInitializer::new(context);
    for name in ["log", "warn", "error"] {
        native_fn(&mut console, name, 0, move |_, args, context| {
            let mut parts = Vec::with_capacity(args.len());
            for value in args {
                parts.push(console_string(value, context)?);
            }
            HostState::with_mut(host, |host, _, _| host.push_log(parts.join(" ")));
            Ok(JsValue::undefined())
        });
    }
    let console = console.build();
    context.register_global_property(js_string!("console"), console, Attribute::all())?;
    Ok(())
}

fn variables_object(context: &mut Context, host: *mut HostState, scope: Option<Scope>) -> JsObject {
    let mut object = ObjectInitializer::new(context);
    native_fn(&mut object, "get", 1, move |_, args, context| {
        let name = string_arg(args, 0, context)?;
        // Clone before entering boa again so no host borrow crosses JS execution.
        let value = HostState::with(host, |_, variables, _| {
            match scope {
                Some(scope) => variables.scope(scope).get(&name),
                None => variables.get(&name),
            }
            .cloned()
        });
        match value {
            Some(value) => JsValue::from_json(&value, context),
            None => Ok(JsValue::undefined()),
        }
    });
    native_fn(&mut object, "set", 2, move |_, args, context| {
        let name = string_arg(args, 0, context)?;
        let value = args
            .get_or_undefined(1)
            .to_json(context)?
            .unwrap_or(Value::Null);
        let scope = scope.unwrap_or(Scope::Local);
        HostState::with_mut(host, |_, variables, _| {
            variables.scope_mut(scope).insert(name, value);
        });
        Ok(JsValue::undefined())
    });
    native_fn(&mut object, "unset", 1, move |_, args, context| {
        let name = string_arg(args, 0, context)?;
        let scope = scope.unwrap_or(Scope::Local);
        HostState::with_mut(host, |_, variables, _| {
            variables.scope_mut(scope).remove(&name);
        });
        Ok(JsValue::undefined())
    });
    native_fn(&mut object, "has", 1, move |_, args, context| {
        let name = string_arg(args, 0, context)?;
        let present = HostState::with(host, |_, variables, _| match scope {
            Some(scope) => variables.scope(scope).contains_key(&name),
            None => variables.has(&name),
        });
        Ok(JsValue::from(present))
    });
    if scope.is_none() {
        native_fn(&mut object, "replaceIn", 1, move |_, args, context| {
            let template = string_arg(args, 0, context)?;
            let resolved = HostState::with(host, |_, variables, _| {
                resolve_string(template.as_str(), variables)
            })
            .map_err(|error| script_js_error(error.to_string()))?;
            Ok(JsValue::from(js_string!(resolved)))
        });
    }
    object.build()
}

fn request_object(context: &mut Context, host: *mut HostState) -> JsObject {
    let (method, url) = HostState::with(host, |_, _, request| {
        (request.method.clone(), request.url.clone())
    });
    let mut headers = ObjectInitializer::new(context);
    native_fn(&mut headers, "get", 1, move |_, args, context| {
        let name = string_arg(args, 0, context)?;
        let value = HostState::with(host, |_, _, request| request.header(&name));
        Ok(nullable_string(value))
    });
    native_fn(&mut headers, "upsert", 1, move |_, args, context| {
        let (key, value) = header_arg(args, context)?;
        HostState::with_mut(host, |_, _, request| request.upsert_header(key, value));
        Ok(JsValue::undefined())
    });
    native_fn(&mut headers, "add", 1, move |_, args, context| {
        let (key, value) = header_arg(args, context)?;
        HostState::with_mut(host, |_, _, request| request.add_header(key, value));
        Ok(JsValue::undefined())
    });
    native_fn(&mut headers, "remove", 1, move |_, args, context| {
        let name = string_arg(args, 0, context)?;
        HostState::with_mut(host, |_, _, request| request.remove_header(&name));
        Ok(JsValue::undefined())
    });
    let headers = headers.build();

    let mut request = ObjectInitializer::new(context);
    request.property(
        js_string!("method"),
        js_string!(method),
        Attribute::READONLY,
    );
    request.property(js_string!("url"), js_string!(url), Attribute::READONLY);
    request.property(js_string!("headers"), headers, Attribute::all());
    request.build()
}

fn response_object(context: &mut Context, host: *mut HostState) -> JsValue {
    let Some(response) = HostState::with(host, |host, _, _| host.response().cloned()) else {
        return JsValue::undefined();
    };

    let mut headers = ObjectInitializer::new(context);
    native_fn(&mut headers, "get", 1, move |_, args, context| {
        let name = string_arg(args, 0, context)?;
        let value = HostState::with(host, |host, _, _| {
            host.response()
                .and_then(|response| {
                    response
                        .headers
                        .iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(&name))
                })
                .map(|(_, value)| value.clone())
        });
        Ok(nullable_string(value))
    });
    let headers = headers.build();

    let code = response.code;
    let status = response.status.clone();
    let response_time = response.response_time_ms;
    let mut object = ObjectInitializer::new(context);
    object.property(js_string!("code"), i32::from(code), Attribute::READONLY);
    object.property(
        js_string!("status"),
        js_string!(status),
        Attribute::READONLY,
    );
    object.property(js_string!("headers"), headers, Attribute::all());
    object.property(
        js_string!("responseTime"),
        response_time as f64,
        Attribute::READONLY,
    );
    native_fn(&mut object, "text", 0, move |_, _, _| {
        let body = HostState::with(host, |host, _, _| {
            host.response()
                .map(|response| response.body.clone())
                .unwrap_or_default()
        });
        Ok(JsValue::from(js_string!(body)))
    });
    native_fn(&mut object, "json", 0, move |_, _, context| {
        let body = HostState::with(host, |host, _, _| {
            host.response()
                .map(|response| response.body.clone())
                .unwrap_or_default()
        });
        let json: Value =
            serde_json::from_str(&body).map_err(|error| script_js_error(error.to_string()))?;
        JsValue::from_json(&json, context)
    });
    object.build().into()
}

fn string_arg(args: &[JsValue], index: usize, context: &mut Context) -> JsResult<String> {
    args.get_or_undefined(index)
        .to_string(context)
        .map(|value| value.to_std_string_escaped())
}

fn header_arg(args: &[JsValue], context: &mut Context) -> JsResult<(String, String)> {
    let object = args
        .get_or_undefined(0)
        .as_object()
        .ok_or_else(|| type_error("header must be an object with key and value"))?;
    let key = object
        .get(js_string!("key"), context)?
        .to_string(context)?
        .to_std_string_escaped();
    let value = object
        .get(js_string!("value"), context)?
        .to_string(context)?
        .to_std_string_escaped();
    Ok((key, value))
}

fn nullable_string(value: Option<String>) -> JsValue {
    match value {
        Some(value) => JsValue::from(js_string!(value)),
        None => JsValue::null(),
    }
}

fn console_string(value: &JsValue, context: &mut Context) -> JsResult<String> {
    if let Some(value) = value.as_string() {
        return Ok(value.to_std_string_escaped());
    }
    match value.to_json(context)? {
        Some(value) => Ok(value.to_string()),
        None => Ok("undefined".into()),
    }
}

fn type_error(message: impl Into<String>) -> JsError {
    JsNativeError::typ().with_message(message.into()).into()
}

fn script_js_error(message: String) -> JsError {
    JsNativeError::error().with_message(message).into()
}

fn error_message(error: &JsError, context: &mut Context) -> String {
    let message = if let Some(native) = error.as_native() {
        native.message().to_owned()
    } else if let Some(value) = error.as_opaque() {
        if let Some(object) = value.as_object() {
            object
                .get(js_string!("message"), context)
                .ok()
                .filter(|message| !message.is_undefined())
                .and_then(|message| message.to_string(context).ok())
                .map(|message| message.to_std_string_escaped())
                .unwrap_or_else(|| error.to_string())
        } else {
            value
                .to_string(context)
                .map(|message| message.to_std_string_escaped())
                .unwrap_or_else(|_| error.to_string())
        }
    } else {
        error.to_string()
    };

    if message.is_empty() {
        let fallback = error.to_string();
        if fallback.is_empty() {
            "script error".into()
        } else {
            fallback
        }
    } else {
        message
    }
}

/// Canonical HTTP reason phrase for `code` (table in S7), `""` when unknown.
pub fn status_phrase(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

const EXPECT_PRELUDE: &str = r#"
pm.expect = function(actual) {
    let negated = false;
    const chain = {};

    const show = function(value) {
        try {
            const rendered = JSON.stringify(value);
            return rendered === undefined ? String(value) : rendered;
        } catch (_) {
            return String(value);
        }
    };
    const deepEqual = function(left, right) {
        if (left === right) return true;
        if (left === null || right === null || typeof left !== "object" || typeof right !== "object") {
            return false;
        }
        if (Array.isArray(left) !== Array.isArray(right)) return false;
        const leftKeys = Object.keys(left);
        const rightKeys = Object.keys(right);
        if (leftKeys.length !== rightKeys.length) return false;
        for (const key of leftKeys) {
            if (!Object.prototype.hasOwnProperty.call(right, key)) return false;
            if (!deepEqual(left[key], right[key])) return false;
        }
        return true;
    };
    const typeOf = function(value) {
        if (Array.isArray(value)) return "array";
        if (value === null) return "null";
        return typeof value;
    };
    const check = function(condition, expectation) {
        const wasNegated = negated;
        negated = false;
        if (wasNegated ? condition : !condition) {
            throw new Error("expected " + show(actual) + (wasNegated ? " not" : "") + " to " + expectation);
        }
        return chain;
    };
    const flag = function(name, condition) {
        Object.defineProperty(chain, name, {
            configurable: true,
            get: function() { return check(condition, "be " + name); }
        });
    };

    Object.defineProperties(chain, {
        to: { get: function() { return chain; } },
        be: { get: function() { return chain; } },
        have: { get: function() { return chain; } },
        not: { get: function() { negated = !negated; return chain; } }
    });
    chain.equal = function(expected) {
        return check(actual === expected, "equal " + show(expected));
    };
    chain.eql = function(expected) {
        return check(deepEqual(actual, expected), "deeply equal " + show(expected));
    };
    chain.above = function(expected) {
        return check(actual > expected, "be above " + show(expected));
    };
    chain.below = function(expected) {
        return check(actual < expected, "be below " + show(expected));
    };
    chain.include = function(expected) {
        const included = (typeof actual === "string" || Array.isArray(actual)) && actual.includes(expected);
        return check(included, "include " + show(expected));
    };
    chain.property = function(name) {
        const present = actual !== null && actual !== undefined && name in Object(actual);
        return check(present, "have property " + show(name));
    };
    const typeAssertion = function(expected) {
        return check(typeOf(actual) === expected, "be a " + show(expected));
    };
    chain.a = typeAssertion;
    chain.an = typeAssertion;
    chain.lengthOf = function(expected) {
        const matches = actual !== null && actual !== undefined && actual.length === expected;
        return check(matches, "have length " + show(expected));
    };
    flag("true", actual === true);
    flag("false", actual === false);
    flag("null", actual === null);
    flag("undefined", actual === undefined);
    flag("ok", Boolean(actual));
    return chain;
};
"#;
