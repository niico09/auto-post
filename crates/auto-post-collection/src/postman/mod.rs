//! Postman Collection v2.1 import and export. Contract: S2, S3.

pub const SCHEMA: &str = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";

mod export;
mod import;

pub use export::export_collection;
pub use import::{import_collection, import_value};
