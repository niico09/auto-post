//! Declarative assertions (`x-auto-post-assertions`). Contract: S8.

use auto_post_core::http::HttpResponse;
use auto_post_core::path::{lookup, parse};
use serde_json::Value;

use crate::model::Assertion;
use crate::report::TestResult;

/// Evaluates every assertion against the response and yields one
/// [`TestResult`] per assertion (names and errors are specified in S8).
pub fn evaluate_assertions(
    assertions: &[Assertion],
    response: &HttpResponse,
    duration_ms: u64,
) -> Vec<TestResult> {
    assertions
        .iter()
        .map(|assertion| {
            let (name, error) = match assertion {
                Assertion::StatusEquals { value } => {
                    let name = format!("status equals {value}");
                    let error = (response.status() != *value)
                        .then(|| format!("expected status {value}, got {}", response.status()));
                    (name, error)
                }
                Assertion::StatusIn { values } => {
                    let name = format!("status in {values:?}");
                    let error = (!values.contains(&response.status())).then(|| {
                        format!("expected status in {values:?}, got {}", response.status())
                    });
                    (name, error)
                }
                Assertion::JsonExists { path } => {
                    let name = format!("json {path} exists");
                    let error = match response.json_body() {
                        Err(_) => Some("response body is not valid JSON".to_owned()),
                        Ok(body) => json_path(&body, path)
                            .is_none()
                            .then(|| format!("json path {path} not found")),
                    };
                    (name, error)
                }
                Assertion::JsonEquals { path, value } => {
                    let name = format!("json {path} equals {value}");
                    let error = match response.json_body() {
                        Err(_) => Some("response body is not valid JSON".to_owned()),
                        Ok(body) => match json_path(&body, path) {
                            None => Some(format!("json path {path} not found")),
                            Some(actual) if actual != value => {
                                Some(format!("expected {value}, got {actual}"))
                            }
                            Some(_) => None,
                        },
                    };
                    (name, error)
                }
                Assertion::BodyContains { value } => {
                    let quoted = quote(value);
                    let name = format!("body contains {quoted}");
                    let error = (!response.body_text().contains(value))
                        .then(|| format!("body does not contain {quoted}"));
                    (name, error)
                }
                Assertion::HeaderEquals { name, value } => {
                    let test_name = format!("header {name} equals {}", quote(value));
                    let error = match response.header(name) {
                        None => Some(format!("header {name} not found")),
                        Some(actual) if actual != value => {
                            Some(format!("expected {}, got {}", quote(value), quote(actual)))
                        }
                        Some(_) => None,
                    };
                    (test_name, error)
                }
                Assertion::HeaderContains { name, value } => {
                    let quoted = quote(value);
                    let test_name = format!("header {name} contains {quoted}");
                    let error = match response.header(name) {
                        None => Some(format!("header {name} not found")),
                        Some(actual) if !actual.contains(value) => {
                            Some(format!("header {name} does not contain {quoted}"))
                        }
                        Some(_) => None,
                    };
                    (test_name, error)
                }
                Assertion::DurationBelowMs { value } => {
                    let name = format!("duration below {value}ms");
                    let error = (duration_ms >= *value)
                        .then(|| format!("expected duration below {value}ms, got {duration_ms}ms"));
                    (name, error)
                }
            };
            TestResult {
                name,
                passed: error.is_none(),
                error,
            }
        })
        .collect()
}

fn json_path<'a>(body: &'a Value, path: &str) -> Option<&'a Value> {
    let segments = parse(path).ok()?;
    lookup(body, &segments)
}

fn quote(value: &str) -> String {
    serde_json::to_string(value).expect("serializing a string cannot fail")
}
