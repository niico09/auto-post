//! Variable scopes, Postman flat `{{name}}` template resolution and secret redaction.
//!
//! This intentionally differs from the core `{{scope.path}}` language in
//! `core/src/template.rs`: Postman trims names, has no dotted scopes or path
//! segments, leaves an unclosed `{{` literal, and renders null as `""`. Core
//! treats an unclosed placeholder as `TemplateError::Unclosed` and stringifies
//! null as JSON `null`. Non-null stringification is shared through
//! `auto_post_core::template::stringify`.
//!
//! Contract: S4, S5.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::environment::Environment;
use crate::error::TemplateError;
use crate::model::Variable;

/// The four variable scopes, listed from highest to lowest precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Local,
    Environment,
    Collection,
    Globals,
}

/// Runtime variable maps. Read precedence: local > environment > collection > globals.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VariableStore {
    pub local: BTreeMap<String, Value>,
    pub environment: BTreeMap<String, Value>,
    pub collection: BTreeMap<String, Value>,
    pub globals: BTreeMap<String, Value>,
}

impl VariableStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads `name` trying local, environment, collection, globals in order.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.local
            .get(name)
            .or_else(|| self.environment.get(name))
            .or_else(|| self.collection.get(name))
            .or_else(|| self.globals.get(name))
    }

    /// True when any scope defines `name`.
    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Immutable access to one scope map.
    pub fn scope(&self, scope: Scope) -> &BTreeMap<String, Value> {
        match scope {
            Scope::Local => &self.local,
            Scope::Environment => &self.environment,
            Scope::Collection => &self.collection,
            Scope::Globals => &self.globals,
        }
    }

    /// Mutable access to one scope map.
    pub fn scope_mut(&mut self, scope: Scope) -> &mut BTreeMap<String, Value> {
        match scope {
            Scope::Local => &mut self.local,
            Scope::Environment => &mut self.environment,
            Scope::Collection => &mut self.collection,
            Scope::Globals => &mut self.globals,
        }
    }
}

/// Stringifies a variable value for template substitution: strings as-is,
/// null as `""`, everything else as compact JSON.
pub(crate) fn stringify_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        other => auto_post_core::template::stringify(other),
    }
}

/// Resolves every `{{name}}` placeholder in `input` against `store`.
///
/// * placeholder names are trimmed (`{{ name }}` == `{{name}}`);
/// * an empty placeholder is an error;
/// * an unknown variable is an error naming it;
/// * an unclosed `{{` is kept literal up to the end of the string;
/// * inserted values are not resolved again.
pub fn resolve_string(input: &str, store: &VariableStore) -> Result<String, TemplateError> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("}}") else {
            out.push_str(&rest[open..]);
            return Ok(out);
        };
        let name = after_open[..close].trim();
        if name.is_empty() {
            return Err(TemplateError::Empty);
        }
        match store.get(name) {
            Some(value) => out.push_str(&stringify_value(value)),
            None => {
                return Err(TemplateError::Unknown {
                    name: name.to_owned(),
                })
            }
        }
        rest = &after_open[close + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Replaces every non-empty secret value found in `text` (raw and its
/// percent-encoded form) with `***`, longest form first so partial matches
/// cannot leak. Percent-escape hex digits match in either case, so lowercase
/// encodings such as `%2f` are masked too.
pub fn redact_secrets(text: &str, secrets: &[String]) -> String {
    let mut forms: Vec<String> = Vec::new();
    for secret in secrets {
        if secret.is_empty() {
            continue;
        }
        forms.push(secret.clone());
        let encoded = percent_encode(secret);
        if encoded != *secret {
            forms.push(encoded);
        }
    }
    forms.sort_by_key(|form| std::cmp::Reverse(form.len()));
    forms.dedup();
    let mut redacted = text.to_owned();
    for form in forms {
        redacted = replace_ignoring_hex_case(&redacted, &form, "***");
    }
    redacted
}

/// Replaces every occurrence of `pattern` in `text`, comparing ASCII hex
/// digits that follow a `%` escape in `pattern` without regard to case.
fn replace_ignoring_hex_case(text: &str, pattern: &str, replacement: &str) -> String {
    let needle = pattern.as_bytes();
    if needle.is_empty() {
        return text.to_owned();
    }
    let haystack = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < haystack.len() {
        if index + needle.len() <= haystack.len()
            && matches_ignoring_hex_case(&haystack[index..], needle)
        {
            out.push_str(replacement);
            index += needle.len();
        } else {
            let ch = text[index..]
                .chars()
                .next()
                .expect("index is a char boundary");
            out.push(ch);
            index += ch.len_utf8();
        }
    }
    out
}

fn matches_ignoring_hex_case(haystack: &[u8], needle: &[u8]) -> bool {
    let mut index = 0;
    while index < needle.len() {
        let expected = needle[index];
        if expected == b'%'
            && index + 2 < needle.len()
            && needle[index + 1].is_ascii_hexdigit()
            && needle[index + 2].is_ascii_hexdigit()
        {
            if haystack[index] != b'%'
                || !haystack[index + 1].eq_ignore_ascii_case(&needle[index + 1])
                || !haystack[index + 2].eq_ignore_ascii_case(&needle[index + 2])
            {
                return false;
            }
            index += 3;
        } else {
            if haystack[index] != expected {
                return false;
            }
            index += 1;
        }
    }
    true
}

/// Percent-encodes everything except RFC 3986 unreserved characters
/// (`A-Z a-z 0-9 - . _ ~`); other UTF-8 bytes become `%XX` uppercase hex.
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Collects enabled secrets from environment and globals, longest first and deduplicated.
pub fn collect_secrets(environment: &Environment, globals: &Environment) -> Vec<String> {
    let mut secrets = secrets_of(&environment.values);
    secrets.extend(secrets_of(&globals.values));
    secrets.sort_by_key(|value| std::cmp::Reverse(value.len()));
    secrets.dedup();
    secrets
}

/// Collects the stringified values of enabled, secret variables (deduplicated,
/// empty values skipped, longer values first so partial secrets do not leak).
pub fn secrets_of(values: &[Variable]) -> Vec<String> {
    let mut secrets: Vec<String> = Vec::new();
    for variable in values {
        if variable.enabled && variable.secret {
            let value = stringify_value(&variable.value);
            if !value.is_empty() && !secrets.contains(&value) {
                secrets.push(value);
            }
        }
    }
    secrets.sort_by_key(|value| std::cmp::Reverse(value.len()));
    secrets
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn store_with(pairs: &[(&str, Value)]) -> VariableStore {
        let mut store = VariableStore::new();
        for (name, value) in pairs {
            store.environment.insert((*name).to_owned(), value.clone());
        }
        store
    }

    #[test]
    fn precedence_is_local_then_environment_then_collection_then_globals() {
        let mut store = VariableStore::new();
        store.globals.insert("x".into(), json!("global"));
        store.collection.insert("y".into(), json!("collection"));
        store.environment.insert("y".into(), json!("env"));
        store.local.insert("y".into(), json!("local"));
        assert_eq!(store.get("x"), Some(&json!("global")));
        assert_eq!(store.get("y"), Some(&json!("local")));
        store.local.remove("y");
        assert_eq!(store.get("y"), Some(&json!("env")));
        store.environment.remove("y");
        assert_eq!(store.get("y"), Some(&json!("collection")));
        assert!(!store.has("missing"));
    }

    #[test]
    fn resolves_embedded_and_repeated_placeholders() {
        let store = store_with(&[("host", json!("api.test")), ("token", json!("abc"))]);
        assert_eq!(
            resolve_string("Bearer {{ token }} @ {{host}}/{{token}}", &store).unwrap(),
            "Bearer abc @ api.test/abc"
        );
        assert_eq!(resolve_string("no vars", &store).unwrap(), "no vars");
    }

    #[test]
    fn stringifies_non_string_values() {
        let store = store_with(&[
            ("n", json!(3)),
            ("flag", json!(true)),
            ("nothing", Value::Null),
            ("obj", json!({"a": 1})),
        ]);
        assert_eq!(
            resolve_string("{{n}}/{{flag}}/{{nothing}}/{{obj}}", &store).unwrap(),
            "3/true//{\"a\":1}"
        );
    }

    #[test]
    fn inserted_values_are_not_resolved_again() {
        let store = store_with(&[("a", json!("{{b}}")), ("b", json!("boom"))]);
        assert_eq!(resolve_string("{{a}}", &store).unwrap(), "{{b}}");
    }

    #[test]
    fn unknown_variable_and_empty_placeholder_errors() {
        let store = VariableStore::new();
        assert_eq!(
            resolve_string("{{nope}}", &store).unwrap_err(),
            TemplateError::Unknown {
                name: "nope".into()
            }
        );
        assert_eq!(
            resolve_string("a {{ }} b", &store).unwrap_err(),
            TemplateError::Empty
        );
    }

    #[test]
    fn unclosed_placeholder_stays_literal() {
        let store = store_with(&[("a", json!("1"))]);
        assert_eq!(
            resolve_string("{{a}} then {{ open", &store).unwrap(),
            "1 then {{ open"
        );
    }

    #[test]
    fn secret_redaction_masks_longest_first_and_skips_empties() {
        let values = vec![
            Variable {
                key: "token".into(),
                value: json!("s3cr3t-token"),
                secret: true,
                enabled: true,
            },
            Variable {
                key: "short".into(),
                value: json!("s3cr3t"),
                secret: true,
                enabled: true,
            },
            Variable {
                key: "off".into(),
                value: json!("hidden"),
                secret: true,
                enabled: false,
            },
            Variable {
                key: "empty".into(),
                value: json!(""),
                secret: true,
                enabled: true,
            },
        ];
        let secrets = secrets_of(&values);
        assert_eq!(secrets, vec!["s3cr3t-token", "s3cr3t"]);
        assert_eq!(
            redact_secrets("url?k=s3cr3t-token&t=s3cr3t&x=hidden", &secrets),
            "url?k=***&t=***&x=hidden"
        );
    }

    #[test]
    fn secret_redaction_masks_raw_and_percent_encoded_forms() {
        let secret = "abc+def/ghi=".to_owned();
        assert_eq!(percent_encode(&secret), "abc%2Bdef%2Fghi%3D");
        assert_eq!(
            redact_secrets(
                "raw=abc+def/ghi= enc=abc%2Bdef%2Fghi%3D low=abc%2bdef%2fghi%3d",
                std::slice::from_ref(&secret)
            ),
            "raw=*** enc=*** low=***"
        );
    }
}
