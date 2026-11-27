use super::{Context, Execution};
use crate::error::{ObsxError, Result};
use crate::query::{NoteRecord, evaluate, load_records, sort_records};
use serde_json::json;
use serde_yaml::{Mapping, Value};
use std::collections::BTreeSet;
use std::fs;

pub fn query(
    context: &Context<'_>,
    file: &str,
    view: Option<&str>,
    limit: usize,
) -> Result<Execution> {
    let vault = context.vault()?;
    let path = vault.resolve_file(file)?;
    if path.extension().and_then(|v| v.to_str()) != Some("base") {
        return Err(ObsxError::invalid(
            "Bases query requires an exact .base path",
        ));
    }
    let raw = fs::read_to_string(&path).map_err(|e| ObsxError::io("Cannot read", &path, e))?;
    let value: Value = serde_yaml::from_str(&raw)?;
    let root = value
        .as_mapping()
        .ok_or_else(|| ObsxError::invalid("Base root must be a mapping"))?;
    let known = BTreeSet::from(["filters", "views", "formulas", "properties", "settings"]);
    let warnings = root
        .keys()
        .filter_map(Value::as_str)
        .filter(|key| !known.contains(*key))
        .map(|key| format!("Unknown top-level Base field was ignored: {key}"))
        .collect::<Vec<_>>();
    let selected_view = select_view(root, view)?;
    let records = load_records(&vault)?;
    let mut filtered = Vec::new();
    for record in records {
        if matches_filters(&record, root.get(Value::String("filters".into())))? {
            filtered.push(record);
        }
    }
    if let Some(view) = selected_view {
        if let Some(order) = view
            .get(Value::String("order".into()))
            .and_then(Value::as_sequence)
        {
            if let Some(order) = order.first().and_then(Value::as_str) {
                let mut parts = order.split_whitespace();
                let field = parts.next().unwrap_or("file.name");
                let descending = parts.next().is_some_and(|v| v.eq_ignore_ascii_case("DESC"));
                sort_records(&mut filtered, field, descending);
            }
        }
    }
    let view_limit = selected_view
        .and_then(|view| view.get(Value::String("limit".into())))
        .and_then(Value::as_u64)
        .map(|v| v as usize);
    let effective_limit = view_limit.unwrap_or(limit).min(limit).clamp(1, 1000);
    let total = filtered.len();
    filtered.truncate(effective_limit);
    let rows = filtered
        .iter()
        .map(|record| json!({"path": record.path, "name": record.name, "properties": record.properties, "tags": record.tags}))
        .collect::<Vec<_>>();
    Ok(Execution::new(
        "bases.query",
        json!({
            "file": vault.relative(&path)?,
            "view": selected_view.and_then(|view| view.get(Value::String("name".into()))).and_then(Value::as_str),
            "rows": rows,
            "totalMatched": total,
            "limit": effective_limit,
            "readOnly": true,
        }),
    )
    .with_warnings(warnings))
}

fn select_view<'a>(root: &'a Mapping, wanted: Option<&str>) -> Result<Option<&'a Mapping>> {
    let views = root
        .get(Value::String("views".into()))
        .and_then(Value::as_sequence);
    let Some(views) = views else {
        return Ok(None);
    };
    if views.is_empty() {
        return Ok(None);
    }
    for value in views {
        let mapping = value
            .as_mapping()
            .ok_or_else(|| ObsxError::invalid("Each Base view must be a mapping"))?;
        let name = mapping
            .get(Value::String("name".into()))
            .and_then(Value::as_str);
        if wanted.is_none() || wanted == name {
            return Ok(Some(mapping));
        }
    }
    Err(ObsxError::not_found(format!(
        "Base view not found: {}",
        wanted.unwrap_or_default()
    )))
}

fn matches_filters(record: &NoteRecord, filters: Option<&Value>) -> Result<bool> {
    let Some(filters) = filters else {
        return Ok(true);
    };
    let mapping = filters
        .as_mapping()
        .ok_or_else(|| ObsxError::unsupported("Base filters must be a mapping"))?;
    for (key, value) in mapping {
        let key = key.as_str().unwrap_or("");
        let expressions = match value {
            Value::Sequence(values) => values.iter().filter_map(Value::as_str).collect::<Vec<_>>(),
            Value::String(value) => vec![value.as_str()],
            _ => {
                return Err(ObsxError::unsupported(
                    "Base filter groups must contain strings",
                ));
            }
        };
        match key {
            "and" => {
                for expression in expressions {
                    if !evaluate(record, expression)? {
                        return Ok(false);
                    }
                }
            }
            "or" => {
                let mut matched = false;
                for expression in expressions {
                    if evaluate(record, expression)? {
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    return Ok(false);
                }
            }
            "not" => {
                for expression in expressions {
                    if evaluate(record, expression)? {
                        return Ok(false);
                    }
                }
            }
            _ => {
                return Err(ObsxError::unsupported(format!(
                    "Unsupported Base filter group: {key}"
                )));
            }
        }
    }
    Ok(true)
}
