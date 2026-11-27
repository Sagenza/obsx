use super::{Context, Execution, ensure_confirmation};
use crate::app::write_route;
use crate::error::{ObsxError, Result};
use crate::fsops::{WriteOptions, atomic_write};
use crate::markdown::{all_tags, compose_document, parse_document, replace_inline_tags};
use crate::vault::list_notes;
use serde_json::json;
use serde_yaml::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

pub fn list(context: &Context<'_>) -> Result<Execution> {
    let vault = context.vault()?;
    let mut tags: BTreeMap<String, (usize, BTreeSet<String>)> = BTreeMap::new();
    for path in list_notes(&vault)? {
        let relative = vault.relative(&path)?;
        let content =
            fs::read_to_string(&path).map_err(|e| ObsxError::io("Cannot read", &path, e))?;
        for tag in all_tags(&content)? {
            let entry = tags.entry(tag).or_insert_with(|| (0, BTreeSet::new()));
            entry.0 += 1;
            entry.1.insert(relative.clone());
        }
    }
    let result = tags
        .into_iter()
        .map(|(tag, (count, files))| {
            json!({"tag": tag, "count": count, "files": files.into_iter().collect::<Vec<_>>()})
        })
        .collect::<Vec<_>>();
    Ok(Execution::new(
        "tags.list",
        json!({"tags": result, "count": result.len()}),
    ))
}

pub fn rename(
    context: &Context<'_>,
    old: &str,
    new: &str,
    dry_run: bool,
    yes: bool,
) -> Result<Execution> {
    let old = old.trim().trim_start_matches('#');
    let new = new.trim().trim_start_matches('#');
    if old.is_empty() || new.is_empty() {
        return Err(ObsxError::invalid("Tags cannot be empty"));
    }
    if !dry_run {
        ensure_confirmation(yes, "batch tag rename")?;
    }
    let vault = context.vault()?;
    let mut changes = Vec::new();
    for path in list_notes(&vault)? {
        let relative = vault.relative(&path)?;
        let content =
            fs::read_to_string(&path).map_err(|e| ObsxError::io("Cannot read", &path, e))?;
        let (mut updated, inline_count) = replace_inline_tags(&content, old, new);
        let mut document = parse_document(&updated)?;
        let frontmatter_count = rename_frontmatter(&mut document.properties, old, new);
        if frontmatter_count > 0 {
            updated = compose_document(&document)?;
        }
        if inline_count + frontmatter_count > 0 {
            changes.push((path, relative, updated, inline_count + frontmatter_count));
        }
    }
    if dry_run {
        return Ok(Execution::new(
            "tags.rename",
            json!({
                "old": old,
                "new": new,
                "dryRun": true,
                "changes": changes.iter().map(|(_, path, _, count)| json!({"path": path, "occurrences": count})).collect::<Vec<_>>(),
            }),
        ));
    }
    let route = write_route(context.mode, true)?;
    let mut receipts = Vec::new();
    for (path, _, updated, _) in &changes {
        receipts.push(atomic_write(
            &vault,
            path,
            updated,
            WriteOptions {
                backup: true,
                expected_sha256: context.expected_sha256,
                ..WriteOptions::default()
            },
        )?);
    }
    Ok(Execution::routed(
        "tags.rename",
        json!({"old": old, "new": new, "dryRun": false, "writes": receipts}),
        route,
    ))
}

fn rename_frontmatter(mapping: &mut serde_yaml::Mapping, old: &str, new: &str) -> usize {
    let key = Value::String("tags".into());
    let Some(value) = mapping.get_mut(&key) else {
        return 0;
    };
    let rename_one = |value: &mut Value| {
        if let Value::String(tag) = value {
            let normalized = tag.trim().trim_start_matches('#');
            if normalized == old {
                *tag = new.to_string();
                return 1;
            }
        }
        0
    };
    match value {
        Value::Sequence(values) => values.iter_mut().map(rename_one).sum(),
        Value::String(value) => {
            let mut count = 0;
            let updated = value
                .split_whitespace()
                .map(|tag| {
                    if tag.trim_start_matches('#') == old {
                        count += 1;
                        new.to_string()
                    } else {
                        tag.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            if count > 0 {
                *value = updated;
            }
            count
        }
        _ => 0,
    }
}
