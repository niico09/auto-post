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
            Ok(_) => {
                HostState::with_mut(host, |host, _, _| {
                    host.push_test(TestResult {
                        name,
                        passed: true,
                        error: None,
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

