//! Headless Postman-compatible collection runtime: Postman Collection v2.1
//! import/export, environments with secrets, inherited auth, a JavaScript
//! sandbox (`pm.*`), declarative assertions and a collection runner.
//!
//! Contract: `odd/tasks/postman-core.md` (S1-S12).

pub mod assertions;
pub mod auth;
pub mod environment;
pub mod error;
pub mod model;
pub mod postman;
pub mod report;
pub mod runner;
pub mod script;
pub mod variables;
