use crate::error::{ObsxError, Result};
use chrono::{DateTime, Local};
use pulldown_cmark::{Event, Options, Parser, Tag};
use regex::Regex;
use serde_yaml::{Mapping, Value};
use std::ops::Range;

#[derive(Debug, Clone)]
pub struct Document {
    pub properties: Mapping,
    pub body: String,
}

#[derive(Debug, Clone)]
pub struct LinkRef {
    pub raw: String,
    pub target: String,
    pub heading: Option<String>,
    pub alias: Option<String>,
    pub embed: bool,
    pub range: Range<usize>,
    pub line: usize,
}

pub fn parse_document(content: &str) -> Result<Document> {
    let Some((yaml, body)) = split_frontmatter(content)? else {
        return Ok(Document {
            properties: Mapping::new(),
            body: content.to_string(),
        });
    };
    let value: Value = if yaml.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml::from_str(yaml)?
    };
    let Value::Mapping(properties) = value else {
        return Err(ObsxError::invalid(
            "Frontmatter root must be a YAML mapping",
        ));
    };
    Ok(Document {
        properties,
        body: body.to_string(),
    })
}

pub fn compose_document(document: &Document) -> Result<String> {
    if document.properties.is_empty() {
        return Ok(document.body.clone());
    }
    let yaml = serde_yaml::to_string(&document.properties)?;
    Ok(format!("---\n{yaml}---\n{}", document.body))
}

pub fn split_frontmatter(content: &str) -> Result<Option<(&str, &str)>> {
    let Some(first_newline) = content.find('\n') else {
        return Ok(None);
    };
    if content[..first_newline].trim_end_matches('\r') != "---" {
        return Ok(None);
    }
    let yaml_start = first_newline + 1;
    let mut cursor = yaml_start;
    for line in content[yaml_start..].split_inclusive('\n') {
        let marker = line.trim_end_matches(['\r', '\n']);
        if marker == "---" || marker == "..." {
            return Ok(Some((
                &content[yaml_start..cursor],
                &content[cursor + line.len()..],
            )));
        }
        cursor += line.len();
    }
    Err(ObsxError::invalid(
        "Frontmatter starts with --- but has no closing marker",
    ))
}

pub fn get_nested<'a>(mapping: &'a Mapping, path: &str) -> Option<&'a Value> {
    let mut parts = path.split('.');
    let mut value = mapping.get(Value::String(parts.next()?.to_string()));
    for part in parts {
        value = value?.as_mapping()?.get(Value::String(part.to_string()));
    }
    value
}

pub fn set_nested(mapping: &mut Mapping, path: &str, value: Value) -> Result<()> {
    let parts = path
        .split('.')
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>();
    if parts.is_empty() {
        return Err(ObsxError::invalid("Property name cannot be empty"));
    }
    let mut current = mapping;
    for part in &parts[..parts.len() - 1] {
        let key = Value::String((*part).to_string());
        if !current.contains_key(&key) {
            current.insert(key.clone(), Value::Mapping(Mapping::new()));
        }
        current = current
            .get_mut(&key)
            .and_then(Value::as_mapping_mut)
            .ok_or_else(|| ObsxError::invalid(format!("Property {part} is not a mapping")))?;
    }
    current.insert(Value::String(parts[parts.len() - 1].to_string()), value);
    Ok(())
}

pub fn remove_nested(mapping: &mut Mapping, path: &str) -> Option<Value> {
    let parts = path
        .split('.')
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>();
    if parts.is_empty() {
        return None;
    }
    let mut current = mapping;
    for part in &parts[..parts.len() - 1] {
        current = current
            .get_mut(Value::String((*part).to_string()))?
            .as_mapping_mut()?;
    }
    current.remove(Value::String(parts[parts.len() - 1].to_string()))
}

fn text_ranges(content: &str) -> Vec<Range<usize>> {
    let body = split_frontmatter(content)
        .ok()
        .flatten()
        .map(|(_, body)| body)
        .unwrap_or(content);
    let body_offset = body.as_ptr() as usize - content.as_ptr() as usize;
    let mut options = Options::empty();
    options.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
    let parser = Parser::new_ext(body, options);
    let mut ranges = Vec::new();
    let mut code_blocks = 0usize;
    for (event, range) in parser.into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) => code_blocks += 1,
            Event::End(pulldown_cmark::TagEnd::CodeBlock) => {
                code_blocks = code_blocks.saturating_sub(1);
            }
            Event::Text(_) if code_blocks == 0 => {
                ranges.push(Range {
                    start: range.start + body_offset,
                    end: range.end + body_offset,
                });
            }
            _ => {}
        }
    }
    if ranges.is_empty() && !content.trim().is_empty() {
        // Fail-soft for malformed Markdown: line scanner still avoids fenced code.
        return fallback_text_ranges(content);
    }
    ranges
}

fn fallback_text_ranges(content: &str) -> Vec<Range<usize>> {
    let (body, base) = match split_frontmatter(content).ok().flatten() {
        Some((_, body)) => (body, body.as_ptr() as usize - content.as_ptr() as usize),
        None => (content, 0),
    };
    let mut ranges = Vec::new();
    let mut fenced = false;
    let mut offset = base;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
        } else if !fenced {
            let mut inline = false;
            let mut start = 0usize;
            for (index, character) in line.char_indices() {
                if character == '`' {
                    if !inline {
                        if start < index {
                            ranges.push(offset + start..offset + index);
                        }
                    } else {
                        start = index + 1;
                    }
                    inline = !inline;
                }
            }
            if !inline && start < line.len() {
                ranges.push(offset + start..offset + line.len());
            }
        }
        offset += line.len();
    }
    ranges
}

pub fn extract_links(content: &str) -> Vec<LinkRef> {
    let regex = Regex::new(r"(!)?\[\[([^\[\]\r\n]+)\]\]").expect("valid wikilink regex");
    let mut links = Vec::new();
    for range in fallback_text_ranges(content) {
        let Some(text) = content.get(range.clone()) else {
            continue;
        };
        for captures in regex.captures_iter(text) {
            let whole = captures.get(0).expect("whole match");
            let inner = captures.get(2).expect("inner capture").as_str();
            let (target_part, alias) = inner
                .split_once('|')
                .map(|(a, b)| (a, Some(b.to_string())))
                .unwrap_or((inner, None));
            let (target, heading) = target_part
                .split_once('#')
                .map(|(a, b)| (a, Some(b.to_string())))
                .unwrap_or((target_part, None));
            let start = range.start + whole.start();
            links.push(LinkRef {
                raw: whole.as_str().to_string(),
                target: target.trim().to_string(),
                heading,
                alias,
                embed: captures.get(1).is_some(),
                range: start..range.start + whole.end(),
                line: content[..start].lines().count().max(1),
            });
        }
    }
    links
}

pub fn extract_inline_tags(content: &str) -> Vec<String> {
    let regex = Regex::new(r"(?m)(?:^|[^\p{L}\p{N}_/#])#([\p{L}_][\p{L}\p{N}_/-]*)")
        .expect("valid tag regex");
    let mut tags = Vec::new();
    for range in text_ranges(content) {
        if let Some(text) = content.get(range) {
            for captures in regex.captures_iter(text) {
                if let Some(tag) = captures.get(1) {
                    tags.push(tag.as_str().to_string());
                }
            }
        }
    }
    tags
}

pub fn frontmatter_tags(document: &Document) -> Vec<String> {
    let Some(value) = document.properties.get(Value::String("tags".into())) else {
        return Vec::new();
    };
    let values: Vec<&str> = match value {
        Value::String(value) => value.split_whitespace().collect(),
        Value::Sequence(values) => values.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    values
        .into_iter()
        .map(|value| value.trim().trim_start_matches('#').to_string())
        .filter(|value| !value.is_empty())
        .collect()
}

pub fn all_tags(content: &str) -> Result<Vec<String>> {
    let document = parse_document(content)?;
    let mut tags = frontmatter_tags(&document);
    tags.extend(extract_inline_tags(content));
    Ok(tags)
}

pub fn replace_inline_tags(content: &str, old: &str, new: &str) -> (String, usize) {
    let old = old.trim().trim_start_matches('#');
    let new = new.trim().trim_start_matches('#');
    let regex = Regex::new(r"(?m)(^|[^\p{L}\p{N}_/#])#([\p{L}_][\p{L}\p{N}_/-]*)")
        .expect("valid tag regex");
    let mut replacements = Vec::new();
    let mut count = 0;
    for range in text_ranges(content) {
        let Some(text) = content.get(range.clone()) else {
            continue;
        };
        for captures in regex.captures_iter(text) {
            let tag = captures.get(2).expect("tag");
            if tag.as_str() != old {
                continue;
            }
            let whole = captures.get(0).expect("whole tag");
            let prefix = captures.get(1).map(|v| v.as_str()).unwrap_or("");
            replacements.push((
                range.start + whole.start()..range.start + whole.end(),
                format!("{prefix}#{new}"),
            ));
            count += 1;
        }
    }
    let mut result = content.to_string();
    for (range, replacement) in replacements.into_iter().rev() {
        result.replace_range(range, &replacement);
    }
    (result, count)
}

pub fn moment_to_chrono(format: &str) -> String {
    const TOKENS: &[(&str, &str)] = &[
        ("YYYY", "%Y"),
        ("MMMM", "%B"),
        ("MM", "%m"),
        ("DDDD", "%j"),
        ("DD", "%d"),
        ("dddd", "%A"),
        ("ddd", "%a"),
        ("MMM", "%b"),
        ("HH", "%H"),
        ("mm", "%M"),
        ("ss", "%S"),
        ("YY", "%y"),
        ("A", "%p"),
        ("a", "%P"),
    ];
    let mut result = String::new();
    let mut rest = format;
    while !rest.is_empty() {
        if let Some((token, replacement)) = TOKENS.iter().find(|(token, _)| rest.starts_with(token))
        {
            result.push_str(replacement);
            rest = &rest[token.len()..];
        } else {
            let character = rest.chars().next().expect("non-empty");
            result.push(character);
            rest = &rest[character.len_utf8()..];
        }
    }
    result
}

pub fn render_template(
    template: &str,
    title: &str,
    date_format: &str,
    time_format: &str,
    now: DateTime<Local>,
) -> String {
    let regex =
        Regex::new(r"\{\{\s*(date|time|title)(?::([^}]+))?\s*\}\}").expect("valid template regex");
    regex
        .replace_all(template, |captures: &regex::Captures<'_>| {
            let kind = captures.get(1).expect("kind").as_str();
            let custom = captures.get(2).map(|v| v.as_str());
            match kind {
                "title" => title.to_string(),
                "date" => now
                    .format(&moment_to_chrono(custom.unwrap_or(date_format)))
                    .to_string(),
                "time" => now
                    .format(&moment_to_chrono(custom.unwrap_or(time_format)))
                    .to_string(),
                _ => String::new(),
            }
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn preserves_body_and_property_types() {
        let mut document = parse_document("---\ncount: 2\npublished: true\n---\nBody\n").unwrap();
        set_nested(
            &mut document.properties,
            "nested.value",
            Value::Sequence(vec![Value::from("a")]),
        )
        .unwrap();
        let output = compose_document(&document).unwrap();
        let parsed = parse_document(&output).unwrap();
        assert_eq!(parsed.body, "Body\n");
        assert_eq!(
            parsed.properties.get("count").and_then(Value::as_i64),
            Some(2)
        );
        assert_eq!(
            parsed.properties.get("published").and_then(Value::as_bool),
            Some(true)
        );
        assert!(
            get_nested(&parsed.properties, "nested.value")
                .unwrap()
                .is_sequence()
        );
    }

    #[test]
    fn parses_wikilinks_and_ignores_code() {
        let content = "[[Note#Heading|Alias]]\n![[Other]]\n```\n[[Ignored]]\n```\n`[[Inline]]`";
        let links = extract_links(content);
        let targets = links.iter().map(|v| v.target.as_str()).collect::<Vec<_>>();
        assert!(targets.contains(&"Note"));
        assert!(targets.contains(&"Other"));
        assert!(!targets.contains(&"Ignored"));
        assert!(!targets.contains(&"Inline"));
    }

    #[test]
    fn replaces_only_real_tags() {
        let content = "#old\n```\n#old\n```\n`#old`\n#old/sub";
        let (result, count) = replace_inline_tags(content, "old", "new");
        assert_eq!(count, 1);
        assert!(result.starts_with("#new"));
        assert!(result.contains("#old/sub"));
        let tags = extract_inline_tags(content);
        assert!(tags.contains(&"old".into()));
        assert!(tags.contains(&"old/sub".into()));
    }

    #[test]
    fn renders_core_template_variables() {
        let now = Local.with_ymd_and_hms(2026, 11, 26, 22, 5, 0).unwrap();
        let rendered = render_template(
            "{{date}} {{time}} {{title}}",
            "Test",
            "YYYY-MM-DD",
            "HH:mm",
            now,
        );
        assert_eq!(rendered, "2026-11-26 22:05 Test");
    }
}
