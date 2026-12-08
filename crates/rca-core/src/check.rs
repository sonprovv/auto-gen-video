//! Loading and checking JSON that the user pastes back from ChatGPT. Shared by
//! the per-video analysis and the Creative DNA.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{IoContext, Result};
use crate::preprocess::write_json;
use crate::prompt::{render, TEMPLATE_FIX_JSON};
use crate::schema::{validate, Issue};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Missing,
    Valid,
    ValidWithWarnings,
    Invalid,
}

impl CheckStatus {
    pub fn is_usable(self) -> bool {
        matches!(self, CheckStatus::Valid | CheckStatus::ValidWithWarnings)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CheckReport {
    pub document: String,
    pub subject: String,
    pub status: CheckStatus,
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
    /// The pasted text was not plain JSON (code fences, extra prose) and was
    /// rewritten; the original is kept as `<name>.raw.txt`.
    pub normalized: bool,
    pub fix_prompt: Option<String>,
    pub checked_unix: u64,
}

/// Semantic problems found beyond the schema.
#[derive(Default)]
pub struct Findings {
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
}

impl Findings {
    pub fn error(&mut self, path: impl Into<String>, msg: impl Into<String>) {
        self.errors.push(Issue::new(path, msg));
    }
    pub fn warn(&mut self, path: impl Into<String>, msg: impl Into<String>) {
        self.warnings.push(Issue::new(path, msg));
    }
}

pub enum Loaded {
    Missing,
    Unreadable(Issue),
    Json { value: Value, normalized: bool },
}

/// Pulls the JSON object out of a ChatGPT reply: the inside of a code fence
/// if there is one, otherwise everything from the first `{` to the last `}`.
pub fn extract_json(raw: &str) -> Option<&str> {
    let s = raw.trim_start_matches('\u{feff}').trim();
    if let Some(start) = s.find("```") {
        let after = &s[start + 3..];
        let after = after
            .strip_prefix("json")
            .or_else(|| after.strip_prefix("JSON"))
            .unwrap_or(after);
        if let Some(end) = after.find("```") {
            return Some(after[..end].trim());
        }
    }
    let a = s.find('{')?;
    let b = s.rfind('}')?;
    (b > a).then(|| &s[a..=b])
}

/// Reads `<base>.json`, or a raw paste saved as `<base>.txt` / `<base>.md`.
/// When the text needs cleaning, the clean JSON is written to `<base>.json`.
pub fn load_document(dir: &Path, base: &str) -> Result<Loaded> {
    let json_path = dir.join(format!("{base}.json"));
    let source = [
        json_path.clone(),
        dir.join(format!("{base}.txt")),
        dir.join(format!("{base}.md")),
    ]
    .into_iter()
    .find(|p| p.is_file());
    let Some(source) = source else {
        return Ok(Loaded::Missing);
    };
    let bytes = fs::read(&source).at(&source)?;
    let Ok(raw) = String::from_utf8(bytes) else {
        return Ok(Loaded::Unreadable(Issue::new(
            "$",
            "file is not UTF-8 text",
        )));
    };
    let plain = raw.trim_start_matches('\u{feff}');

    if source == json_path {
        if let Ok(value) = serde_json::from_str::<Value>(plain) {
            return Ok(Loaded::Json {
                value,
                normalized: false,
            });
        }
    }
    let Some(candidate) = extract_json(plain) else {
        return Ok(Loaded::Unreadable(Issue::new(
            "$",
            "no JSON object found in the text",
        )));
    };
    match serde_json::from_str::<Value>(candidate) {
        Ok(value) => {
            let raw_path = dir.join(format!("{base}.raw.txt"));
            fs::write(&raw_path, &raw).at(&raw_path)?;
            write_json(&json_path, &value)?;
            if source != json_path {
                fs::remove_file(&source).at(&source)?;
            }
            Ok(Loaded::Json {
                value,
                normalized: true,
            })
        }
        Err(e) => Ok(Loaded::Unreadable(Issue::new(
            "$",
            format!("invalid JSON: {e}"),
        ))),
    }
}

pub struct CheckSpec<'a> {
    pub dir: &'a Path,
    /// File name without extension, e.g. `analysis`.
    pub base: &'a str,
    /// Shown in reports and the fix prompt, e.g. the video ID.
    pub subject: &'a str,
    pub schema: &'a str,
    /// Extra facts for the fix prompt (valid frame IDs, duration, ...).
    pub fix_context: String,
}

/// Loads, validates and records the result as `<base>_check.json`, writing
/// `<base>_fix_prompt.md` when there are errors (and removing a stale one).
pub fn check_document(
    spec: &CheckSpec,
    semantic: impl FnOnce(&Value) -> Findings,
) -> Result<CheckReport> {
    let schema: Value = serde_json::from_str(spec.schema)?;
    let (status, errors, warnings, normalized) = match load_document(spec.dir, spec.base)? {
        Loaded::Missing => (CheckStatus::Missing, Vec::new(), Vec::new(), false),
        Loaded::Unreadable(issue) => (CheckStatus::Invalid, vec![issue], Vec::new(), false),
        Loaded::Json { value, normalized } => {
            let mut errors = validate(&schema, &value);
            let findings = semantic(&value);
            errors.extend(findings.errors);
            let status = if !errors.is_empty() {
                CheckStatus::Invalid
            } else if findings.warnings.is_empty() {
                CheckStatus::Valid
            } else {
                CheckStatus::ValidWithWarnings
            };
            (status, errors, findings.warnings, normalized)
        }
    };

    let fix_name = format!("{}_fix_prompt.md", spec.base);
    let fix_path = spec.dir.join(&fix_name);
    let fix_prompt = if status == CheckStatus::Invalid {
        let list = errors
            .iter()
            .map(|e| format!("- {}: {}", e.path, e.message))
            .collect::<Vec<_>>()
            .join("\n");
        let text = render(
            TEMPLATE_FIX_JSON,
            &[
                ("document", spec.base),
                ("subject", spec.subject),
                ("errors", &list),
                ("context", &spec.fix_context),
                ("schema", spec.schema.trim()),
            ],
        );
        fs::write(&fix_path, text).at(&fix_path)?;
        Some(fix_name)
    } else {
        if fix_path.exists() {
            fs::remove_file(&fix_path).at(&fix_path)?;
        }
        None
    };

    let report = CheckReport {
        document: format!("{}.json", spec.base),
        subject: spec.subject.to_string(),
        status,
        errors,
        warnings,
        normalized,
        fix_prompt,
        checked_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    if status != CheckStatus::Missing {
        write_json(&spec.dir.join(format!("{}_check.json", spec.base)), &report)?;
    }
    Ok(report)
}

/// Reads an array of strings at `v[key]`, ignoring anything else.
pub(crate) fn str_list<'a>(v: &'a Value, key: &str) -> Vec<&'a str> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn extracts_from_fences_and_prose() {
        assert_eq!(extract_json("```json\n{\"a\":1}\n```"), Some("{\"a\":1}"));
        assert_eq!(
            extract_json("Here you go:\n```\n{\"a\":1}\n```\nDone"),
            Some("{\"a\":1}")
        );
        assert_eq!(
            extract_json("Sure! {\"a\":{\"b\":2}} hope it helps"),
            Some("{\"a\":{\"b\":2}}")
        );
        assert_eq!(extract_json("\u{feff}{\"a\":1}"), Some("{\"a\":1}"));
        assert_eq!(extract_json("no json"), None);
    }

    #[test]
    fn normalizes_pasted_text() {
        let dir = TempDir::new();
        fs::write(
            dir.path().join("doc.txt"),
            "Kết quả:\n```json\n{\"x\": 1}\n```",
        )
        .unwrap();
        match load_document(dir.path(), "doc").unwrap() {
            Loaded::Json { value, normalized } => {
                assert!(normalized);
                assert_eq!(value["x"], 1);
            }
            _ => panic!("expected json"),
        }
        assert!(dir.path().join("doc.json").is_file());
        assert!(dir.path().join("doc.raw.txt").is_file());
        assert!(!dir.path().join("doc.txt").exists());
        // Second load reads the clean file as is.
        assert!(matches!(
            load_document(dir.path(), "doc").unwrap(),
            Loaded::Json {
                normalized: false,
                ..
            }
        ));
    }

    #[test]
    fn missing_and_broken() {
        let dir = TempDir::new();
        assert!(matches!(
            load_document(dir.path(), "doc").unwrap(),
            Loaded::Missing
        ));
        fs::write(dir.path().join("doc.json"), "{\"x\": 1,,}").unwrap();
        assert!(matches!(
            load_document(dir.path(), "doc").unwrap(),
            Loaded::Unreadable(_)
        ));
    }

    #[test]
    fn fix_prompt_written_and_cleared() {
        let dir = TempDir::new();
        let schema = r#"{"type":"object","required":["a"],"properties":{"a":{"type":"number"}}}"#;
        let spec = CheckSpec {
            dir: dir.path(),
            base: "doc",
            subject: "test",
            schema,
            fix_context: String::new(),
        };
        fs::write(dir.path().join("doc.json"), "{\"a\": \"x\"}").unwrap();
        let r = check_document(&spec, |_| Findings::default()).unwrap();
        assert_eq!(r.status, CheckStatus::Invalid);
        let fix = fs::read_to_string(dir.path().join("doc_fix_prompt.md")).unwrap();
        assert!(fix.contains("$.a: expected number"));

        fs::write(dir.path().join("doc.json"), "{\"a\": 1}").unwrap();
        let r = check_document(&spec, |_| {
            let mut f = Findings::default();
            f.warn("$.a", "small");
            f
        })
        .unwrap();
        assert_eq!(r.status, CheckStatus::ValidWithWarnings);
        assert!(!dir.path().join("doc_fix_prompt.md").exists());
        assert!(dir.path().join("doc_check.json").is_file());
    }
}
