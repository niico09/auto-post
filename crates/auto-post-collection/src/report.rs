//! Run report types shared by the script sandbox, assertions and the runner.

use serde::{Deserialize, Serialize};

/// Outcome of one test: a declarative assertion or a `pm.test` call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestResult {
    pub name: String,
    pub passed: bool,
    pub error: Option<String>,
}

/// One response header in a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeaderOut {
    pub name: String,
    pub value: String,
}

/// Snapshot of the received response in a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResponseSnapshot {
    pub status: u16,
    pub headers: Vec<HeaderOut>,
    pub body: String,
    pub duration_ms: u64,
}

/// Result of executing one request item.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItemResult {
    pub name: String,
    /// Folder names from the top level followed by the item name.
    pub path: Vec<String>,
    pub method: String,
    /// Resolved URL with secret values replaced by `***`.
    pub url: String,
    pub response: Option<ResponseSnapshot>,
    pub tests: Vec<TestResult>,
    pub logs: Vec<String>,
    pub error: Option<String>,
    pub passed: bool,
}

/// Result of a whole collection run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunReport {
    pub collection: String,
    pub passed: usize,
    pub failed: usize,
    pub items: Vec<ItemResult>,
}
