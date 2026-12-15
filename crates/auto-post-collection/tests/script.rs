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

