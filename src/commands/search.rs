use super::{Context, Execution};
use crate::error::{ObsxError, Result};
use crate::markdown::all_tags;
use crate::vault::{list_notes, normalize_relative};
use serde_json::json;
use std::fs;

pub fn run(
    context: &Context<'_>,
    query: &str,
    tag: Option<&str>,
    path_filter: Option<&str>,
    limit: usize,
    case_sensitive: bool,
) -> Result<Execution> {
    if query.is_empty() && tag.is_none() {
        return Err(ObsxError::invalid(
            "Search query cannot be empty unless --tag is supplied",
        ));
    }
    let limit = limit.clamp(1, 1000);
    let vault = context.vault()?;
    let path_filter = path_filter.map(normalize_relative).transpose()?;
    let needle = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    let tag = tag.map(|tag| tag.trim().trim_start_matches('#').to_string());
    let mut matches = Vec::new();
    let mut warnings = Vec::new();
    let mut truncated = false;
    'files: for path in list_notes(&vault)? {
        let relative = vault.relative(&path)?;
        if path_filter.as_ref().is_some_and(|filter| {
            relative != *filter && !relative.starts_with(&format!("{filter}/"))
        }) {
            continue;
        }
        let content = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) => {
                warnings.push(format!("Skipped {relative}: {error}"));
                continue;
            }
        };
        if tag.as_ref().is_some_and(|wanted| {
            !all_tags(&content)
                .unwrap_or_default()
                .iter()
                .any(|tag| tag == wanted)
        }) {
            continue;
        }
        for (line_index, line) in content.lines().enumerate() {
            let haystack = if case_sensitive {
                line.to_string()
            } else {
                line.to_lowercase()
            };
            if needle.is_empty() || haystack.contains(&needle) {
                matches.push(json!({
                    "path": relative,
                    "line": line_index + 1,
                    "text": line.chars().take(500).collect::<String>(),
                }));
                if matches.len() > limit {
                    matches.pop();
                    truncated = true;
                    break 'files;
                }
            }
        }
    }
    Ok(Execution::new(
        "search",
        json!({"query": query, "matches": matches, "truncated": truncated, "limit": limit}),
    )
    .with_warnings(warnings))
}
