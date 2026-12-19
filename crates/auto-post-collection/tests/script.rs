use auto_post_collection::script::{
    run_script, status_phrase, ScriptContext, ScriptOutcome, ScriptRequest, ScriptResponse,
};
use auto_post_collection::variables::VariableStore;
use serde_json::{json, Value};

fn run_pre(source: &str) -> (ScriptOutcome, VariableStore, ScriptRequest) {
    let mut variables = VariableStore::new();
    let mut request = ScriptRequest {
        method: "GET".into(),
        url: "https://example.test".into(),
        headers: Vec::new(),
    };
    let outcome = run_script(
        source,
        ScriptContext {
            variables: &mut variables,
            request: &mut request,
            response: None,
        },
    )
    .unwrap();
    (outcome, variables, request)
}

fn run_post(source: &str, response: &ScriptResponse) -> ScriptOutcome {
    let mut variables = VariableStore::new();
    let mut request = ScriptRequest::default();
    run_script(
        source,
        ScriptContext {
            variables: &mut variables,
            request: &mut request,
            response: Some(response),
        },
    )
    .unwrap()
}

fn assert_all_passed(outcome: &ScriptOutcome) {
    assert!(
        outcome.tests.iter().all(|test| test.passed),
        "failed tests: {:#?}",
        outcome.tests
    );
}

#[test]
fn variables_support_each_scope_unset_has_and_precedence() {
    let mut variables = VariableStore::new();
    variables.globals.insert("shared".into(), json!("global"));
    variables
        .collection
        .insert("shared".into(), json!("collection"));
    variables
        .environment
        .insert("shared".into(), json!("environment"));
    variables.local.insert("shared".into(), json!("local"));
    variables.globals.insert("globalOnly".into(), json!(1));
    let mut request = ScriptRequest::default();

    let outcome = run_script(
        r#"
        pm.test("initial precedence and scoped reads", () => {
            pm.expect(pm.variables.get("shared")).to.equal("local");
            pm.expect(pm.environment.get("shared")).to.equal("environment");
            pm.expect(pm.collectionVariables.get("shared")).to.equal("collection");
            pm.expect(pm.globals.get("shared")).to.equal("global");
            pm.expect(pm.variables.get("missing")).to.be.undefined;
            pm.expect(pm.variables.has("globalOnly")).to.be.true;
            pm.expect(pm.environment.has("globalOnly")).to.be.false;
        });
        pm.variables.unset("shared");
        pm.test("local unset reveals environment", () => {
            pm.expect(pm.variables.get("shared")).to.equal("environment");
        });
        pm.environment.unset("shared");
        pm.test("environment unset reveals collection", () => {
            pm.expect(pm.variables.get("shared")).to.equal("collection");
        });
        pm.collectionVariables.unset("shared");
        pm.test("collection unset reveals globals", () => {
            pm.expect(pm.variables.get("shared")).to.equal("global");
        });
        pm.variables.set("shared", "new local");
        pm.environment.set("environmentOnly", { answer: 42 });
        pm.collectionVariables.set("collectionOnly", true);
        pm.globals.set("globalOnly", null);
        pm.test("sets and scoped has", () => {
            pm.expect(pm.variables.get("shared")).to.equal("new local");
            pm.expect(pm.variables.has("environmentOnly")).to.be.true;
            pm.expect(pm.environment.has("environmentOnly")).to.be.true;
            pm.expect(pm.collectionVariables.has("environmentOnly")).to.be.false;
            pm.expect(pm.globals.has("globalOnly")).to.be.true;
        });
        "#,
        ScriptContext {
            variables: &mut variables,
            request: &mut request,
            response: None,
        },
    )
    .unwrap();

    assert_all_passed(&outcome);
    assert_eq!(variables.local.get("shared"), Some(&json!("new local")));
    assert_eq!(variables.environment.get("shared"), None);
    assert_eq!(variables.collection.get("shared"), None);
    assert_eq!(
        variables.environment.get("environmentOnly"),
        Some(&json!({ "answer": 42 }))
    );
    assert_eq!(
        variables.collection.get("collectionOnly"),
        Some(&json!(true))
    );
    assert_eq!(variables.globals.get("globalOnly"), Some(&Value::Null));
}

#[test]
fn replace_in_uses_precedence_and_reports_template_errors() {
    let mut variables = VariableStore::new();
    variables
        .globals
        .insert("host".into(), json!("global.test"));
    variables
        .environment
        .insert("host".into(), json!("env.test"));
    variables.local.insert("host".into(), json!("local.test"));
    variables.environment.insert("port".into(), json!(8080));
    let mut request = ScriptRequest::default();

    let outcome = run_script(
        r#"
        console.log(pm.variables.replaceIn("https://{{ host }}:{{port}}/{{missingClose"));
        pm.test("unknown replacement", () => {
            pm.variables.replaceIn("{{unknown}}");
        });
        "#,
        ScriptContext {
            variables: &mut variables,
            request: &mut request,
            response: None,
        },
    )
    .unwrap();

    assert_eq!(outcome.logs, ["https://local.test:8080/{{missingClose"]);
    assert_eq!(outcome.tests.len(), 1);
    assert!(!outcome.tests[0].passed);
    assert!(outcome.tests[0]
        .error
        .as_deref()
        .unwrap()
        .contains("unknown variable `unknown`"));
}

#[test]
fn request_headers_are_case_insensitive_and_method_url_are_read_only() {
    let (outcome, _, request) = run_pre(
        r#"
        pm.request.method = "POST";
        pm.request.url = "https://changed.test";
        pm.request.headers.add({ key: "X-Token", value: "one" });
        pm.request.headers.add({ key: "Accept", value: "application/json" });
        console.log(pm.request.headers.get("x-token"), pm.request.headers.get("X-TOKEN"));
        pm.request.headers.upsert({ key: "x-token", value: "two" });
        pm.request.headers.upsert({ key: "X-New", value: "new" });
        pm.request.headers.add({ key: "ACCEPT", value: "text/plain" });
        console.log(pm.request.headers.get("accept"), pm.request.headers.get("missing"));
        pm.request.headers.remove("x-ToKeN");
        pm.request.headers.remove("accept");
        console.log(pm.request.headers.get("X-Token"), pm.request.method, pm.request.url);
        "#,
    );

    assert!(outcome.tests.is_empty());
    assert_eq!(
        outcome.logs,
        [
            "one one",
            "application/json null",
            "null GET https://example.test",
        ]
    );
    assert_eq!(request.method, "GET");
    assert_eq!(request.url, "https://example.test");
    assert_eq!(request.headers, [("X-New".into(), "new".into())]);
}

#[test]
fn pm_test_records_passes_and_thrown_messages() {
    let (outcome, _, _) = run_pre(
        r#"
        pm.test("passes", () => { const x = 1 + 1; });
        pm.test("error object", () => { throw new Error("boom"); });
        pm.test("string throw", () => { throw "plain failure"; });
        "#,
    );

    assert_eq!(outcome.tests.len(), 3);
    assert!(outcome.tests[0].passed);
    assert_eq!(outcome.tests[0].error, None);
    assert!(!outcome.tests[1].passed);
    assert!(outcome.tests[1].error.as_deref().unwrap().contains("boom"));
    assert!(!outcome.tests[2].passed);
    assert!(outcome.tests[2]
        .error
        .as_deref()
        .unwrap()
        .contains("plain failure"));
}

#[test]
fn async_pm_test_callbacks_fail_instead_of_passing() {
    let (outcome, _, _) = run_pre(
        r#"
        pm.test("async assertion", async () => { pm.expect(1).to.equal(2); });
        pm.test("promise chain", () => Promise.resolve().then(() => { pm.expect(1).to.equal(2); }));
        "#,
    );

    assert_eq!(outcome.tests.len(), 2);
    for test in &outcome.tests {
        assert!(!test.passed, "{}", test.name);
        assert!(test
            .error
            .as_deref()
            .unwrap()
            .contains("must be synchronous"));
    }
}

#[test]
fn expect_supports_every_assertion_chain_and_flag() {
    let (outcome, _, _) = run_pre(
        r#"
        pm.test("all positive assertions", () => {
            const object = { a: 1, nested: [2, 3] };
            pm.expect(2).to.be.equal(2);
            pm.expect(object).to.have.eql({ a: 1, nested: [2, 3] });
            pm.expect(3).to.be.above(2);
            pm.expect(2).to.be.below(3);
            pm.expect("abcdef").to.include("cde");
            pm.expect([1, 2, 3]).to.include(2);
            pm.expect(object).to.have.property("nested");
            pm.expect("text").to.be.a("string");
            pm.expect([1]).to.be.an("array");
            pm.expect(7).to.be.a("number");
            pm.expect([1, 2]).to.have.lengthOf(2);
            pm.expect("ab").to.have.lengthOf(2);
            pm.expect(true).to.be.true;
            pm.expect(false).to.be.false;
            pm.expect(null).to.be.null;
            pm.expect(undefined).to.be.undefined;
            pm.expect(1).to.be.ok;
            pm.expect("value").to.be.ok;
        });
        "#,
    );
    assert_all_passed(&outcome);
}

#[test]
fn expect_not_negates_assertions_and_flags() {
    let (outcome, _, _) = run_pre(
        r#"
        pm.test("all negated assertions", () => {
            pm.expect(2).to.not.equal(3);
            pm.expect({ a: 1 }).to.not.eql({ a: 2 });
            pm.expect(2).to.not.be.above(3);
            pm.expect(3).to.not.be.below(2);
            pm.expect("abc").to.not.include("z");
            pm.expect({ a: 1 }).to.not.have.property("b");
            pm.expect("text").to.not.be.a("number");
            pm.expect({}).to.not.be.an("array");
            pm.expect([1]).to.not.have.lengthOf(2);
            pm.expect(false).to.not.be.true;
            pm.expect(true).to.not.be.false;
            pm.expect(0).to.not.be.null;
            pm.expect(null).to.not.be.undefined;
            pm.expect(0).to.not.be.ok;
        });
        "#,
    );
    assert_all_passed(&outcome);
}

#[test]
fn expect_failures_throw_inside_pm_test() {
    let (outcome, _, _) = run_pre(
        r#"
        pm.test("equal failure", () => pm.expect(1).to.equal(2));
        pm.test("eql failure", () => pm.expect({ a: 1 }).to.eql({ a: 2 }));
        pm.test("above failure", () => pm.expect(1).to.be.above(2));
        pm.test("below failure", () => pm.expect(2).to.be.below(1));
        pm.test("include failure", () => pm.expect("abc").to.include("z"));
        pm.test("property failure", () => pm.expect({}).to.have.property("x"));
        pm.test("a failure", () => pm.expect("x").to.be.a("number"));
        pm.test("an failure", () => pm.expect({}).to.be.an("array"));
        pm.test("lengthOf failure", () => pm.expect([1]).to.have.lengthOf(2));
        pm.test("true failure", () => pm.expect(false).to.be.true);
        pm.test("false failure", () => pm.expect(true).to.be.false);
        pm.test("null failure", () => pm.expect(0).to.be.null);
        pm.test("undefined failure", () => pm.expect(null).to.be.undefined);
        pm.test("ok failure", () => pm.expect(0).to.be.ok);
        pm.test("negated failure", () => pm.expect(1).to.not.equal(1));
        "#,
    );

    assert_eq!(outcome.tests.len(), 15);
    for test in &outcome.tests {
        assert!(!test.passed, "{} unexpectedly passed", test.name);
        assert!(
            test.error.as_deref().is_some_and(|error| !error.is_empty()),
            "{} had no assertion message",
            test.name
        );
    }
}

#[test]
fn console_methods_capture_stringified_arguments() {
    let (outcome, _, _) = run_pre(
        r#"
        console.log("text", 3, true, null, { a: 1 }, [2, "x"]);
        console.warn("warning", undefined);
        console.error("error", "two");
        "#,
    );

    assert_eq!(
        outcome.logs,
        [
            "text 3 true null {\"a\":1} [2,\"x\"]",
            "warning undefined",
            "error two",
        ]
    );
}

#[test]
fn response_is_undefined_for_pre_request_scripts() {
    let (outcome, _, _) = run_pre(
        r#"
        pm.test("no response", () => {
            pm.expect(pm.response).to.be.undefined;
            pm.expect(typeof pm.response).to.equal("undefined");
        });
        "#,
    );
    assert_all_passed(&outcome);
}

#[test]
fn response_exposes_body_json_headers_status_and_timing() {
    let response = ScriptResponse {
        code: 201,
        status: status_phrase(201).into(),
        headers: vec![
            ("Content-Type".into(), "application/json".into()),
            ("X-Request-Id".into(), "abc".into()),
        ],
        body: r#"{"token":"abc","count":2}"#.into(),
        response_time_ms: 123,
    };
    let outcome = run_post(
        r#"
        pm.test("response API", () => {
            pm.expect(pm.response.code).to.equal(201);
            pm.expect(pm.response.status).to.equal("Created");
            pm.expect(pm.response.text()).to.equal('{"token":"abc","count":2}');
            pm.expect(pm.response.json()).to.eql({ token: "abc", count: 2 });
            pm.expect(pm.response.headers.get("content-type")).to.equal("application/json");
            pm.expect(pm.response.headers.get("X-REQUEST-ID")).to.equal("abc");
            pm.expect(pm.response.headers.get("missing")).to.be.null;
            pm.expect(pm.response.responseTime).to.equal(123);
        });
        "#,
        &response,
    );
    assert_all_passed(&outcome);
}

#[test]
fn invalid_response_json_throws_an_error() {
    let response = ScriptResponse {
        code: 200,
        status: "OK".into(),
        body: "not json".into(),
        ..ScriptResponse::default()
    };
    let outcome = run_post(
        r#"pm.test("invalid JSON", () => pm.response.json());"#,
        &response,
    );
    assert_eq!(outcome.tests.len(), 1);
    assert!(!outcome.tests[0].passed);
    assert!(!outcome.tests[0].error.as_deref().unwrap().is_empty());
}

#[test]
fn syntax_runtime_and_infinite_loop_errors_are_script_errors() {
    for source in [
        "const = ;",
        "throw new Error('uncaught boom')",
        "while (true) {}",
    ] {
        let mut variables = VariableStore::new();
        let mut request = ScriptRequest::default();
        let error = run_script(
            source,
            ScriptContext {
                variables: &mut variables,
                request: &mut request,
                response: None,
            },
        )
        .unwrap_err();
        assert!(!error.message.is_empty(), "empty error for {source}");
    }
}

#[test]
fn invocations_do_not_share_javascript_state_or_logs() {
    let (first, _, _) = run_pre("globalThis.leaked = 42; console.log('first');");
    assert_eq!(first.logs, ["first"]);

    let (second, _, _) = run_pre(
        r#"
        pm.test("fresh realm", () => {
            pm.expect(globalThis.leaked).to.be.undefined;
            pm.expect(typeof leaked).to.equal("undefined");
        });
        "#,
    );
    assert_all_passed(&second);
    assert!(second.logs.is_empty());
}

#[test]
fn status_phrase_matches_the_s7_table_and_unknown_codes_are_empty() {
    let expected = [
        (200, "OK"),
        (201, "Created"),
        (204, "No Content"),
        (301, "Moved Permanently"),
        (302, "Found"),
        (400, "Bad Request"),
        (401, "Unauthorized"),
        (403, "Forbidden"),
        (404, "Not Found"),
        (409, "Conflict"),
        (422, "Unprocessable Entity"),
        (429, "Too Many Requests"),
        (500, "Internal Server Error"),
        (502, "Bad Gateway"),
        (503, "Service Unavailable"),
        (504, "Gateway Timeout"),
    ];
    for (code, phrase) in expected {
        assert_eq!(status_phrase(code), phrase);
    }
    assert_eq!(status_phrase(418), "");
    assert_eq!(status_phrase(0), "");
}
