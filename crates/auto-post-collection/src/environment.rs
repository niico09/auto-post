//! Postman environment JSON (`environment` and `globals` scope files).
//! Contract: S4.

use serde_json::Value;

use crate::error::ImportError;
use crate::model::Variable;

/// A parsed Postman environment document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Environment {
    pub name: String,
    pub values: Vec<Variable>,
}

impl Environment {
    pub fn empty() -> Self {
        Self::default()
    }

    /// Enabled variables only.
    pub fn enabled(&self) -> impl Iterator<Item = &Variable> {
        self.values.iter().filter(|variable| variable.enabled)
    }
}

/// Parses a Postman environment/globals JSON document.
pub fn parse_environment(input: &str) -> Result<Environment, ImportError> {
    let value: Value = serde_json::from_str(input)?;
    parse_environment_value(&value)
}

/// Parses an already-parsed JSON environment document.
pub(crate) fn parse_environment_value(value: &Value) -> Result<Environment, ImportError> {
    let object = value
        .as_object()
        .ok_or_else(|| ImportError::invalid("$", "expected an object"))?;
    let name = match object.get("name") {
        None => String::new(),
        Some(value) => value
            .as_str()
            .ok_or_else(|| ImportError::invalid("name", "expected a string"))?
            .to_owned(),
    };
    let raw_values = match object.get("values") {
        None => Vec::new(),
        Some(value) => value
            .as_array()
            .ok_or_else(|| ImportError::invalid("values", "expected an array"))?
            .clone(),
    };
    let mut values = Vec::with_capacity(raw_values.len());
    for (index, entry) in raw_values.iter().enumerate() {
        let path = format!("values[{index}]");
        let entry = entry
            .as_object()
            .ok_or_else(|| ImportError::invalid(&path, "expected an object"))?;
        let key = entry
            .get("key")
            .ok_or_else(|| ImportError::invalid(format!("{path}.key"), "missing field"))?
            .as_str()
            .ok_or_else(|| ImportError::invalid(format!("{path}.key"), "expected a string"))?
            .to_owned();
        let value = match entry.get("value") {
            None | Some(Value::Null) => Value::Null,
            Some(value) => value.clone(),
        };
        let enabled = match entry.get("enabled") {
            None => true,
            Some(flag) => flag.as_bool().ok_or_else(|| {
                ImportError::invalid(format!("{path}.enabled"), "expected a boolean")
            })?,
        };
        let secret = match entry.get("type") {
            None => false,
            Some(kind) => {
                kind.as_str().ok_or_else(|| {
                    ImportError::invalid(format!("{path}.type"), "expected a string")
                })? == "secret"
            }
        };
        values.push(Variable {
            key,
            value,
            secret,
            enabled,
        });
    }
    Ok(Environment { name, values })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_default_and_secret_values_with_enabled_default_true() {
        let environment = parse_environment(
            &json!({
                "id": "ignored",
                "name": "dev",
                "values": [
                    {"key": "base_url", "value": "http://api.test", "type": "default", "enabled": true},
                    {"key": "token", "value": "abc", "type": "secret"},
                    {"key": "off", "value": "x", "enabled": false},
                    {"key": "unset", "value": null},
                    {"key": "number", "value": 5}
                ],
                "_postman_variable_scope": "environment",
                "_postman_exported_at": "2026-01-01T00:00:00Z",
                "_postman_exported_using": "Postman/11"
            })
            .to_string(),
        )
        .unwrap();
        assert_eq!(environment.name, "dev");
        assert_eq!(environment.values.len(), 5);
        assert_eq!(environment.values[0].key, "base_url");
        assert_eq!(environment.values[0].value, json!("http://api.test"));
        assert!(!environment.values[0].secret);
        assert!(environment.values[1].secret);
        assert!(environment.values[1].enabled);
        assert!(!environment.values[2].enabled);
        assert_eq!(environment.values[3].value, Value::Null);
        assert_eq!(environment.values[4].value, json!(5));
        let enabled: Vec<&str> = environment.enabled().map(|v| v.key.as_str()).collect();
        assert_eq!(enabled, vec!["base_url", "token", "unset", "number"]);
    }

    #[test]
    fn missing_name_and_values_default_to_empty() {
        let environment = parse_environment("{}").unwrap();
        assert_eq!(environment, Environment::empty());
    }

    #[test]
    fn reports_path_and_message_on_invalid_documents() {
        assert_eq!(
            parse_environment("[]").unwrap_err().to_string(),
            "$: expected an object"
        );
        assert_eq!(
            parse_environment("not json").unwrap_err().to_string(),
            "invalid JSON: expected ident at line 1 column 2"
        );
        assert_eq!(
            parse_environment(r#"{"name": 3}"#).unwrap_err().to_string(),
            "name: expected a string"
        );
        assert_eq!(
            parse_environment(r#"{"values": {}}"#)
                .unwrap_err()
                .to_string(),
            "values: expected an array"
        );
        assert_eq!(
            parse_environment(r#"{"values": [{"value": "x"}]}"#)
                .unwrap_err()
                .to_string(),
            "values[0].key: missing field"
        );
        assert_eq!(
            parse_environment(r#"{"values": [{"key": 1}]}"#)
                .unwrap_err()
                .to_string(),
            "values[0].key: expected a string"
        );
        assert_eq!(
            parse_environment(r#"{"values": [{"key": "a", "enabled": "yes"}]}"#)
                .unwrap_err()
                .to_string(),
            "values[0].enabled: expected a boolean"
        );
    }
}
