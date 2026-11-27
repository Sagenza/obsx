use super::{Context, Execution, ensure_confirmation};
use crate::app::write_route;
use crate::commands::links::{note_paths, resolve_link};
use crate::error::{ObsxError, Result};
use crate::fsops::{Fingerprint, WriteOptions, atomic_move, atomic_write, fingerprint};
use crate::markdown::{LinkRef, extract_links};
use serde_json::json;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub fn run(
    context: &Context<'_>,
    note: &str,
    to: &str,
    dry_run: bool,
    yes: bool,
) -> Result<Execution> {
    if context.expected_sha256.is_some() {
        return Err(ObsxError::invalid(
            "--expected-sha256 is ambiguous for rename; each affected file gets its own preflight fingerprint",
        ));
    }
    if !dry_run {
        ensure_confirmation(yes, "rename with backlink updates")?;
    }
    let vault = context.vault()?;
    let source = vault.resolve_note(note)?;
    let destination = vault.resolve_note(to)?;
    if !source.is_file() {
        return Err(ObsxError::not_found(format!("Note not found: {note}")));
    }
    if destination.exists() {
        return Err(ObsxError::conflict(format!(
            "Destination already exists: {to}"
        )));
    }
    let old_relative = vault.relative(&source)?;
    let new_relative = vault.relative(&destination)?;
    let notes = note_paths(&vault)?;
    let mut changes = Vec::new();
    for path in crate::vault::list_notes(&vault)? {
        let source_relative = vault.relative(&path)?;
        let content =
            fs::read_to_string(&path).map_err(|e| ObsxError::io("Cannot read", &path, e))?;
        let links = extract_links(&content);
        let mut replacements = Vec::new();
        for link in links.iter().filter(|link| {
            resolve_link(&source_relative, link, &notes).as_deref() == Some(old_relative.as_str())
        }) {
            let replacement = rewritten_link(&source_relative, &old_relative, &new_relative, link);
            replacements.push((link.range.clone(), replacement));
        }
        if replacements.is_empty() {
            continue;
        }
        let mut updated = content.clone();
        for (range, replacement) in replacements.iter().rev() {
            updated.replace_range(range.clone(), replacement);
        }
        changes.push(Change {
            path,
            relative: source_relative,
            updated,
            links: replacements.len(),
            before: None,
        });
    }
    if dry_run {
        return Ok(Execution::new(
            "rename",
            json!({
                "from": old_relative,
                "to": new_relative,
                "dryRun": true,
                "changes": changes.iter().map(|change| json!({"path": change.relative, "links": change.links})).collect::<Vec<_>>(),
            }),
        ));
    }
    let route = write_route(context.mode, true)?;
    for change in &mut changes {
        change.before = Some(fingerprint(&change.path)?);
    }
    let source_before = fingerprint(&source)?;
    let mut receipts = Vec::new();
    for change in &changes {
        let expected = change.before.as_ref().map(|value| value.sha256.clone());
        receipts.push(atomic_write(
            &vault,
            &change.path,
            &change.updated,
            WriteOptions {
                backup: true,
                expected_sha256: expected.as_deref(),
                ..WriteOptions::default()
            },
        )?);
    }
    if fingerprint(&source)? != source_before {
        return Err(ObsxError::conflict(
            "Renamed note changed before the final move",
        ));
    }
    let (from, moved_to) = atomic_move(&vault, &source, &destination, true)?;
    Ok(Execution::routed(
        "rename",
        json!({"from": from, "to": moved_to, "dryRun": false, "writes": receipts, "verified": true}),
        route,
    ))
}

struct Change {
    path: PathBuf,
    relative: String,
    updated: String,
    links: usize,
    before: Option<Fingerprint>,
}

fn rewritten_link(source: &str, old: &str, new: &str, link: &LinkRef) -> String {
    let keep_extension = link.target.ends_with(".md");
    let mut target = if link.target.starts_with("./") || link.target.starts_with("../") {
        relative_note(source, new)
    } else if link.target.contains('/') {
        new.to_string()
    } else {
        Path::new(new)
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or(new)
            .to_string()
    };
    if !keep_extension {
        target = target.trim_end_matches(".md").to_string();
    }
    if link.target.starts_with("./") && !target.starts_with("..") {
        target = format!("./{target}");
    }
    let _ = old;
    let mut inner = target;
    if let Some(heading) = &link.heading {
        inner.push('#');
        inner.push_str(heading);
    }
    if let Some(alias) = &link.alias {
        inner.push('|');
        inner.push_str(alias);
    }
    format!("{}[[{inner}]]", if link.embed { "!" } else { "" })
}

fn relative_note(source: &str, destination: &str) -> String {
    let base = Path::new(source).parent().unwrap_or_else(|| Path::new(""));
    let source_parts = normal_parts(base);
    let destination_path = Path::new(destination);
    let destination_parts =
        normal_parts(destination_path.parent().unwrap_or_else(|| Path::new("")));
    let common = source_parts
        .iter()
        .zip(&destination_parts)
        .take_while(|(left, right)| left == right)
        .count();
    let mut result = vec!["..".to_string(); source_parts.len() - common];
    result.extend(destination_parts[common..].iter().cloned());
    if let Some(name) = destination_path.file_name().and_then(|v| v.to_str()) {
        result.push(name.to_string());
    }
    result.join("/")
}

fn normal_parts(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(value) => Some(value.to_string_lossy().to_string()),
            _ => None,
        })
        .collect()
}
