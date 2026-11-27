use super::{Context, Execution};
use crate::error::Result;
use crate::markdown::{LinkRef, extract_links};
use crate::vault::{Vault, list_notes};
use serde_json::{Value, json};
use std::fs;
use std::path::{Component, Path};

pub fn list(context: &Context<'_>, note: Option<&str>) -> Result<Execution> {
    let vault = context.vault()?;
    let notes = note_paths(&vault)?;
    let sources = match note {
        Some(note) => vec![vault.resolve_note(note)?],
        None => list_notes(&vault)?,
    };
    let mut result = Vec::new();
    for source in sources {
        let content = fs::read_to_string(&source)
            .map_err(|e| crate::error::ObsxError::io("Cannot read", &source, e))?;
        let source_relative = vault.relative(&source)?;
        for link in extract_links(&content) {
            result.push(link_json(&vault, &source_relative, &link, &notes)?);
        }
    }
    Ok(Execution::new(
        "links.list",
        json!({"links": result, "count": result.len()}),
    ))
}

pub fn backlinks(context: &Context<'_>, note: &str) -> Result<Execution> {
    let vault = context.vault()?;
    let target = vault.resolve_note(note)?;
    let target_relative = vault.relative(&target)?;
    let notes = note_paths(&vault)?;
    let mut result = Vec::new();
    for source in list_notes(&vault)? {
        let content = fs::read_to_string(&source)
            .map_err(|e| crate::error::ObsxError::io("Cannot read", &source, e))?;
        let source_relative = vault.relative(&source)?;
        for link in extract_links(&content) {
            let resolved = resolve_link(&source_relative, &link, &notes);
            if resolved.as_deref() == Some(target_relative.as_str()) {
                result.push(link_json(&vault, &source_relative, &link, &notes)?);
            }
        }
    }
    Ok(Execution::new(
        "links.backlinks",
        json!({"target": target_relative, "backlinks": result, "count": result.len()}),
    ))
}

pub fn note_paths(vault: &Vault) -> Result<Vec<String>> {
    list_notes(vault)?
        .iter()
        .map(|path| vault.relative(path))
        .collect()
}

pub fn resolve_link(source: &str, link: &LinkRef, notes: &[String]) -> Option<String> {
    if link.target.contains("://") || link.target.starts_with("mailto:") {
        return None;
    }
    if link.target.is_empty() {
        return Some(source.to_string());
    }
    let target = link.target.replace('\\', "/");
    if target.starts_with("./") || target.starts_with("../") {
        let base = Path::new(source).parent().unwrap_or_else(|| Path::new(""));
        return normalize_from(base, &target).and_then(|candidate| exact_note(&candidate, notes));
    }
    if target.contains('/') {
        return exact_note(&target, notes);
    }
    let wanted = target.trim_end_matches(".md").to_lowercase();
    let mut candidates = notes
        .iter()
        .filter(|note| {
            Path::new(note)
                .file_stem()
                .and_then(|v| v.to_str())
                .is_some_and(|stem| stem.to_lowercase() == wanted)
        })
        .cloned()
        .collect::<Vec<_>>();
    candidates.sort_by_key(|note| (note.matches('/').count(), note.len(), note.clone()));
    candidates.into_iter().next()
}

fn exact_note(target: &str, notes: &[String]) -> Option<String> {
    let normalized = target
        .trim_start_matches('/')
        .trim_end_matches(".md")
        .to_lowercase();
    notes
        .iter()
        .find(|note| note.trim_end_matches(".md").to_lowercase() == normalized)
        .cloned()
}

fn normalize_from(base: &Path, target: &str) -> Option<String> {
    let mut parts = base
        .components()
        .filter_map(|component| match component {
            Component::Normal(value) => Some(value.to_string_lossy().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>();
    for component in Path::new(target).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(value) => parts.push(value.to_string_lossy().to_string()),
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

fn link_json(vault: &Vault, source: &str, link: &LinkRef, notes: &[String]) -> Result<Value> {
    let _ = vault;
    Ok(json!({
        "source": source,
        "target": link.target,
        "heading": link.heading,
        "alias": link.alias,
        "embed": link.embed,
        "line": link.line,
        "resolvedPath": resolve_link(source, link, notes),
        "raw": link.raw,
    }))
}
