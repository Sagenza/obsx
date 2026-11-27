use crate::error::{ObsxError, Result};
use crate::markdown::{all_tags, parse_document};
use crate::vault::{Vault, list_notes};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::cmp::Ordering;
use std::fs;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteRecord {
    pub path: String,
    pub name: String,
    pub properties: Value,
    pub tags: Vec<String>,
}

pub fn load_records(vault: &Vault) -> Result<Vec<NoteRecord>> {
    let mut records = Vec::new();
    for path in list_notes(vault)? {
        let content =
            fs::read_to_string(&path).map_err(|e| ObsxError::io("Cannot read", &path, e))?;
        let document = parse_document(&content)?;
        records.push(NoteRecord {
            path: vault.relative(&path)?,
            name: path
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_string(),
            properties: serde_json::to_value(document.properties)?,
            tags: all_tags(&content)?,
        });
    }
    Ok(records)
}

pub fn field(record: &NoteRecord, name: &str) -> Option<Value> {
    match name {
        "file.name" => Some(json!(record.name)),
        "file.path" => Some(json!(record.path)),
        "file.tags" => Some(json!(record.tags)),
        "file.folder" => Some(json!(
            std::path::Path::new(&record.path)
                .parent()
                .map(|v| v.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default()
        )),
        _ => record
            .properties
            .as_object()
            .and_then(|properties| nested_json(properties, &name.split('.').collect::<Vec<_>>())),
    }
}

fn nested_json(object: &serde_json::Map<String, Value>, parts: &[&str]) -> Option<Value> {
    let mut value = object.get(*parts.first()?)?.clone();
    for part in &parts[1..] {
        value = value.as_object()?.get(*part)?.clone();
    }
    Some(value)
}

pub fn evaluate_and(record: &NoteRecord, expression: &str) -> Result<bool> {
    for condition in split_and(expression) {
        if !evaluate(record, condition.trim())? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn evaluate(record: &NoteRecord, expression: &str) -> Result<bool> {
    let has_tag = Regex::new(r#"(?i)^\s*file\.hasTag\(\s*[\"']([^\"']+)[\"']\s*\)\s*$"#)
        .expect("hasTag regex");
    if let Some(captures) = has_tag.captures(expression) {
        let wanted = captures
            .get(1)
            .expect("tag")
            .as_str()
            .trim_start_matches('#');
        return Ok(record
            .tags
            .iter()
            .any(|tag| tag.trim_start_matches('#') == wanted));
    }
    let comparison =
        Regex::new(r"(?i)^\s*([a-zA-Z0-9_.-]+)\s*(==|=|!=|>=|<=|>|<|contains)\s*(.+?)\s*$")
            .expect("comparison regex");
    let captures = comparison.captures(expression).ok_or_else(|| {
        ObsxError::unsupported(format!(
            "Unsupported read-only filter expression: {expression}"
        ))
    })?;
    let field_name = captures.get(1).expect("field").as_str();
    let operator = captures.get(2).expect("operator").as_str().to_lowercase();
    let raw_expected = captures.get(3).expect("value").as_str();
    let expected: serde_yaml::Value = serde_yaml::from_str(raw_expected)?;
    let expected = serde_json::to_value(expected)?;
    let actual = field(record, field_name).unwrap_or(Value::Null);
    Ok(compare(&actual, &operator, &expected))
}

fn compare(actual: &Value, operator: &str, expected: &Value) -> bool {
    if operator == "contains" {
        return match actual {
            Value::Array(values) => values.iter().any(|value| value == expected),
            Value::String(value) => expected
                .as_str()
                .is_some_and(|wanted| value.contains(wanted)),
            _ => false,
        };
    }
    let ordering = compare_values(actual, expected);
    match operator {
        "=" | "==" => {
            actual == expected
                || actual
                    .as_f64()
                    .zip(expected.as_f64())
                    .is_some_and(|(a, b)| a == b)
                || actual
                    .as_str()
                    .zip(expected.as_str())
                    .is_some_and(|(a, b)| a == b)
        }
        "!=" => {
            !(actual == expected
                || actual
                    .as_f64()
                    .zip(expected.as_f64())
                    .is_some_and(|(a, b)| a == b))
        }
        ">" => ordering == Some(Ordering::Greater),
        "<" => ordering == Some(Ordering::Less),
        ">=" => matches!(ordering, Some(Ordering::Greater | Ordering::Equal)),
        "<=" => matches!(ordering, Some(Ordering::Less | Ordering::Equal)),
        _ => false,
    }
}

pub fn compare_values(left: &Value, right: &Value) -> Option<Ordering> {
    if let Some((left, right)) = left.as_f64().zip(right.as_f64()) {
        return left.partial_cmp(&right);
    }
    if let Some((left, right)) = left.as_str().zip(right.as_str()) {
        return Some(left.cmp(right));
    }
    if let Some((left, right)) = left.as_bool().zip(right.as_bool()) {
        return Some(left.cmp(&right));
    }
    None
}

pub fn sort_records(records: &mut [NoteRecord], field_name: &str, descending: bool) {
    records.sort_by(|left, right| {
        let ordering = compare_values(
            &field(left, field_name).unwrap_or(Value::Null),
            &field(right, field_name).unwrap_or(Value::Null),
        )
        .unwrap_or_else(|| left.path.cmp(&right.path));
        if descending {
            ordering.reverse()
        } else {
            ordering
        }
    });
}

fn split_and(expression: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0usize;
    let mut quote = None;
    let bytes = expression.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        let character = bytes[index] as char;
        if character == '\'' || character == '"' {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            }
            index += 1;
            continue;
        }
        if quote.is_none()
            && index + 5 <= bytes.len()
            && expression[index..index + 5].eq_ignore_ascii_case(" and ")
        {
            result.push(&expression[start..index]);
            start = index + 5;
            index = start;
            continue;
        }
        index += 1;
    }
    result.push(&expression[start..]);
    result
}

pub fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> NoteRecord {
        NoteRecord {
            path: "Projects/A.md".into(),
            name: "A".into(),
            properties: json!({"status": "active", "priority": 2}),
            tags: vec!["project".into()],
        }
    }

    #[test]
    fn evaluates_safe_filters() {
        let record = record();
        assert!(evaluate_and(&record, "status = active AND priority >= 2").unwrap());
        assert!(evaluate(&record, "file.hasTag(\"project\")").unwrap());
        assert!(!evaluate(&record, "priority < 2").unwrap());
        assert!(evaluate(&record, "file.path contains Projects").unwrap());
        assert!(evaluate(&record, "status; app.eval()").is_err());
    }
}
