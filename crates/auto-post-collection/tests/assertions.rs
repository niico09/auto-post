use auto_post_collection::assertions::evaluate_assertions;
use auto_post_collection::model::Assertion;
use auto_post_collection::report::TestResult;
use auto_post_core::http::HttpResponse;
use serde_json::json;

fn response(status: u16, headers: &[(&str, &str)], body: &str) -> HttpResponse {
    HttpResponse::new(
        status,
        headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
        body,
    )
}

fn assert_result(result: &TestResult, name: &str, passed: bool, error: Option<&str>) {
    assert_eq!(
        result,
        &TestResult {
            name: name.to_owned(),
            passed,
            error: error.map(str::to_owned),
        }
    );
}

#[test]
fn status_equals_passes_and_fails_with_exact_result() {
    let response = response(404, &[], "");
    let results = evaluate_assertions(
        &[
            Assertion::StatusEquals { value: 404 },
            Assertion::StatusEquals { value: 200 },
        ],
        &response,
        0,
    );

    assert_eq!(results.len(), 2);
    assert_result(&results[0], "status equals 404", true, None);
    assert_result(
        &results[1],
        "status equals 200",
        false,
        Some("expected status 200, got 404"),
    );
}

#[test]
fn status_in_passes_and_fails_with_exact_result() {
    let response = response(404, &[], "");
    let results = evaluate_assertions(
        &[
            Assertion::StatusIn {
                values: vec![404, 500],
            },
            Assertion::StatusIn {
                values: vec![200, 201],
            },
        ],
        &response,
        0,
    );

    assert_result(&results[0], "status in [404, 500]", true, None);
    assert_result(
        &results[1],
        "status in [200, 201]",
        false,
        Some("expected status in [200, 201], got 404"),
    );
}

#[test]
fn json_exists_passes_and_fails_with_exact_result() {
    let response = response(200, &[], r#"{"token":null}"#);
    let results = evaluate_assertions(
        &[
            Assertion::JsonExists {
                path: "$.token".to_owned(),
            },
            Assertion::JsonExists {
                path: "$.missing".to_owned(),
            },
        ],
        &response,
        0,
    );

    assert_result(&results[0], "json $.token exists", true, None);
    assert_result(
        &results[1],
        "json $.missing exists",
        false,
        Some("json path $.missing not found"),
    );
}

#[test]
fn json_equals_passes_and_fails_with_exact_result() {
    let response = response(200, &[], r#"{"name":"other","demo":"demo"}"#);
    let results = evaluate_assertions(
        &[
            Assertion::JsonEquals {
                path: "$.demo".to_owned(),
                value: json!("demo"),
            },
            Assertion::JsonEquals {
                path: "$.name".to_owned(),
                value: json!("demo"),
            },
            Assertion::JsonEquals {
                path: "$.missing".to_owned(),
                value: json!("demo"),
            },
        ],
        &response,
        0,
    );

    assert_result(&results[0], "json $.demo equals \"demo\"", true, None);
    assert_result(
        &results[1],
        "json $.name equals \"demo\"",
        false,
        Some("expected \"demo\", got \"other\""),
    );
    assert_result(
        &results[2],
        "json $.missing equals \"demo\"",
        false,
        Some("json path $.missing not found"),
    );
}

#[test]
fn json_paths_support_nested_objects_and_arrays() {
    let response = response(
        200,
        &[],
        r#"{"items":[{"flags":[true]},{"name":"second"}]}"#,
    );
    let results = evaluate_assertions(
        &[
            Assertion::JsonExists {
                path: "$.items[0].flags[0]".to_owned(),
            },
            Assertion::JsonEquals {
                path: "$.items[1].name".to_owned(),
                value: json!("second"),
            },
        ],
        &response,
        0,
    );

    assert_result(&results[0], "json $.items[0].flags[0] exists", true, None);
    assert_result(
        &results[1],
        "json $.items[1].name equals \"second\"",
        true,
        None,
    );
}

#[test]
fn invalid_json_body_reports_the_exact_error_for_both_json_assertions() {
    let response = response(200, &[], "not JSON");
    let results = evaluate_assertions(
        &[
            Assertion::JsonExists {
                path: "$.token".to_owned(),
            },
            Assertion::JsonEquals {
                path: "$.token".to_owned(),
                value: json!("abc"),
            },
        ],
        &response,
        0,
    );

    assert_result(
        &results[0],
        "json $.token exists",
        false,
        Some("response body is not valid JSON"),
    );
    assert_result(
        &results[1],
        "json $.token equals \"abc\"",
        false,
        Some("response body is not valid JSON"),
    );
}

#[test]
fn body_contains_passes_and_fails_with_exact_result() {
    let response = response(200, &[], "prefix x suffix");
    let results = evaluate_assertions(
        &[
            Assertion::BodyContains {
                value: "x".to_owned(),
            },
            Assertion::BodyContains {
                value: "absent".to_owned(),
            },
        ],
        &response,
        0,
    );

    assert_result(&results[0], "body contains \"x\"", true, None);
    assert_result(
        &results[1],
        "body contains \"absent\"",
        false,
        Some("body does not contain \"absent\""),
    );
}

#[test]
fn header_equals_is_case_insensitive_and_reports_mismatch_or_missing() {
    let response = response(200, &[("Content-Type", "application/json")], "");
    let results = evaluate_assertions(
        &[
            Assertion::HeaderEquals {
                name: "content-type".to_owned(),
                value: "application/json".to_owned(),
            },
            Assertion::HeaderEquals {
                name: "CONTENT-TYPE".to_owned(),
                value: "text/html".to_owned(),
            },
            Assertion::HeaderEquals {
                name: "x-missing".to_owned(),
                value: "x".to_owned(),
            },
        ],
        &response,
        0,
    );

    assert_result(
        &results[0],
        "header content-type equals \"application/json\"",
        true,
        None,
    );
    assert_result(
        &results[1],
        "header CONTENT-TYPE equals \"text/html\"",
        false,
        Some("expected \"text/html\", got \"application/json\""),
    );
    assert_result(
        &results[2],
        "header x-missing equals \"x\"",
        false,
        Some("header x-missing not found"),
    );
}

#[test]
fn header_contains_passes_and_fails_with_exact_result() {
    let response = response(200, &[("Content-Type", "application/json")], "");
    let results = evaluate_assertions(
        &[
            Assertion::HeaderContains {
                name: "content-type".to_owned(),
                value: "json".to_owned(),
            },
            Assertion::HeaderContains {
                name: "content-type".to_owned(),
                value: "xml".to_owned(),
            },
            Assertion::HeaderContains {
                name: "x-missing".to_owned(),
                value: "json".to_owned(),
            },
        ],
        &response,
        0,
    );

    assert_result(
        &results[0],
        "header content-type contains \"json\"",
        true,
        None,
    );
    assert_result(
        &results[1],
        "header content-type contains \"xml\"",
        false,
        Some("header content-type does not contain \"xml\""),
    );
    assert_result(
        &results[2],
        "header x-missing contains \"json\"",
        false,
        Some("header x-missing not found"),
    );
}

#[test]
fn duration_is_strictly_below_the_limit() {
    let response = response(200, &[], "");
    let passing = evaluate_assertions(
        &[Assertion::DurationBelowMs { value: 2000 }],
        &response,
        1999,
    );
    assert_result(&passing[0], "duration below 2000ms", true, None);

    let failing = evaluate_assertions(
        &[Assertion::DurationBelowMs { value: 2000 }],
        &response,
        2500,
    );
    assert_result(
        &failing[0],
        "duration below 2000ms",
        false,
        Some("expected duration below 2000ms, got 2500ms"),
    );

    let boundary = evaluate_assertions(
        &[Assertion::DurationBelowMs { value: 2000 }],
        &response,
        2000,
    );
    assert_result(
        &boundary[0],
        "duration below 2000ms",
        false,
        Some("expected duration below 2000ms, got 2000ms"),
    );
}

#[test]
fn every_assertion_is_evaluated_even_when_others_fail() {
    let response = response(500, &[], "actual body");
    let results = evaluate_assertions(
        &[
            Assertion::StatusEquals { value: 200 },
            Assertion::BodyContains {
                value: "actual".to_owned(),
            },
            Assertion::BodyContains {
                value: "missing".to_owned(),
            },
        ],
        &response,
        0,
    );

    assert_eq!(results.len(), 3);
    assert_result(
        &results[0],
        "status equals 200",
        false,
        Some("expected status 200, got 500"),
    );
    assert_result(&results[1], "body contains \"actual\"", true, None);
    assert_result(
        &results[2],
        "body contains \"missing\"",
        false,
        Some("body does not contain \"missing\""),
    );
}
