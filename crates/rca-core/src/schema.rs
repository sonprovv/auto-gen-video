//! Minimal JSON Schema checker covering the subset our schemas use (type,
//! const, enum, required, properties, additionalProperties: false, items,
//! minItems, minimum, minLength). Unlike a full validator it pulls in no
//! dependencies and reports every problem with a readable path.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Issue {
    /// JSON path such as `$.scenes[2].end_sec`.
    pub path: String,
    pub message: String,
}

impl Issue {
    pub fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

pub fn validate(schema: &Value, value: &Value) -> Vec<Issue> {
    let mut out = Vec::new();
    check(schema, value, "$", &mut out);
    out
}

fn check(s: &Value, v: &Value, path: &str, out: &mut Vec<Issue>) {
    if let Some(types) = s.get("type") {
        let types: Vec<&str> = match types {
            Value::String(t) => vec![t.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if !types.is_empty() && !types.iter().any(|t| type_matches(t, v)) {
            out.push(Issue::new(
                path,
                format!("expected {}, got {}", types.join(" or "), type_name(v)),
            ));
            return;
        }
    }
    if let Some(c) = s.get("const") {
        if v != c {
            out.push(Issue::new(path, format!("must be {c}")));
            return;
        }
    }
    if let Some(options) = s.get("enum").and_then(Value::as_array) {
        if !options.contains(v) {
            let list: Vec<String> = options.iter().map(|o| o.to_string()).collect();
            out.push(Issue::new(
                path,
                format!("{} is not one of {}", short(v), list.join(", ")),
            ));
            return;
        }
    }

    match v {
        Value::Object(map) => {
            if let Some(required) = s.get("required").and_then(Value::as_array) {
                for key in required.iter().filter_map(Value::as_str) {
                    if !map.contains_key(key) {
                        out.push(Issue::new(path, format!("missing field \"{key}\"")));
                    }
                }
            }
            let props = s.get("properties").and_then(Value::as_object);
            let closed = s.get("additionalProperties") == Some(&Value::Bool(false));
            for (key, child) in map {
                let child_path = format!("{path}.{key}");
                match props.and_then(|p| p.get(key)) {
                    Some(child_schema) => check(child_schema, child, &child_path, out),
                    None if closed => out.push(Issue::new(child_path, "unknown field")),
                    None => {}
                }
            }
        }
        Value::Array(items) => {
            if let Some(min) = s.get("minItems").and_then(Value::as_u64) {
                if (items.len() as u64) < min {
                    out.push(Issue::new(path, format!("needs at least {min} item(s)")));
                }
            }
            if let Some(item_schema) = s.get("items") {
                for (i, item) in items.iter().enumerate() {
                    check(item_schema, item, &format!("{path}[{i}]"), out);
                }
            }
        }
        Value::Number(n) => {
            if let (Some(min), Some(x)) = (s.get("minimum").and_then(Value::as_f64), n.as_f64()) {
                if x < min {
                    out.push(Issue::new(path, format!("must be >= {min}")));
                }
            }
        }
        Value::String(text) => {
            if let Some(min) = s.get("minLength").and_then(Value::as_u64) {
                if (text.chars().count() as u64) < min {
                    out.push(Issue::new(
                        path,
                        format!("must have at least {min} character(s)"),
                    ));
                }
            }
        }
        _ => {}
    }
}

fn type_matches(t: &str, v: &Value) -> bool {
    match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        _ => false,
    }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 40 {
        format!("{}…", s.chars().take(40).collect::<String>())
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["v", "items"],
            "properties": {
                "v": {"const": "1.0"},
                "kind": {"enum": ["a", "b"]},
                "n": {"type": "number", "minimum": 0},
                "maybe": {"type": ["string", "null"]},
                "items": {"type": "array", "minItems": 1, "items": {
                    "type": "object", "required": ["id"], "properties": {"id": {"type": "string", "minLength": 1}}
                }}
            }
        })
    }

    #[test]
    fn accepts_valid() {
        let v = json!({"v": "1.0", "kind": "a", "n": 3, "maybe": null, "items": [{"id": "x"}]});
        assert_eq!(validate(&schema(), &v), vec![]);
    }

    #[test]
    fn reports_every_problem_with_paths() {
        let v = json!({"v": "2.0", "kind": "c", "n": -1, "maybe": 5, "extra": 1, "items": [{"id": ""}, {}]});
        let issues = validate(&schema(), &v);
        let paths: Vec<&str> = issues.iter().map(|i| i.path.as_str()).collect();
        for p in [
            "$.v",
            "$.kind",
            "$.n",
            "$.maybe",
            "$.extra",
            "$.items[0].id",
            "$.items[1]",
        ] {
            assert!(paths.contains(&p), "missing {p} in {issues:#?}");
        }
    }

    #[test]
    fn missing_and_empty() {
        let issues = validate(&schema(), &json!({"items": []}));
        assert!(issues.iter().any(|i| i.message.contains("\"v\"")));
        assert!(issues
            .iter()
            .any(|i| i.path == "$.items" && i.message.contains("at least 1")));
        let issues = validate(&schema(), &json!([1]));
        assert_eq!(issues.len(), 1);
        assert!(issues[0].message.contains("expected object"));
    }

    #[test]
    fn project_schemas_are_consistent() {
        // Every "required" key must be declared in "properties".
        fn walk(s: &Value, path: &str) {
            if let (Some(req), Some(props)) = (
                s.get("required").and_then(Value::as_array),
                s.get("properties"),
            ) {
                for r in req {
                    assert!(
                        props.get(r.as_str().unwrap()).is_some(),
                        "{path}: {r} required but undeclared"
                    );
                }
            }
            if let Some(props) = s.get("properties").and_then(Value::as_object) {
                for (k, child) in props {
                    walk(child, &format!("{path}.{k}"));
                }
            }
            if let Some(items) = s.get("items") {
                walk(items, &format!("{path}[]"));
            }
        }
        for text in [
            crate::prompt::SCHEMA_REFERENCE_ANALYSIS,
            crate::prompt::SCHEMA_CREATIVE_DNA,
            crate::prompt::SCHEMA_BRIEFS,
            crate::prompt::SCHEMA_APP_PROFILE,
            crate::prompt::SCHEMA_TIKTOK_PROFILE,
        ] {
            walk(&serde_json::from_str(text).unwrap(), "$");
        }
    }
}
