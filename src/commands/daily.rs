use super::{Context, Execution};
use crate::app::{WriteRoute, run_official, write_route};
use crate::error::{ObsxError, Result};
use crate::fsops::atomic_write;
use crate::markdown::{moment_to_chrono, render_template};
use chrono::{Local, NaiveDate};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub fn today(context: &Context<'_>) -> Result<Execution> {
    open(context, Local::now().date_naive())
}

pub fn open_date(context: &Context<'_>, date: &str) -> Result<Execution> {
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| ObsxError::invalid("Daily note date must be YYYY-MM-DD"))?;
    open(context, date)
}

fn open(context: &Context<'_>, date: NaiveDate) -> Result<Execution> {
    let vault = context.vault()?;
    let config = read_config(&vault.path.join(".obsidian/daily-notes.json"))?;
    let format = config
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("YYYY-MM-DD");
    let folder = config.get("folder").and_then(Value::as_str).unwrap_or("");
    let filename = date.format(&moment_to_chrono(format)).to_string();
    let relative = if folder.trim_matches('/').is_empty() {
        format!("{filename}.md")
    } else {
        format!("{}/{filename}.md", folder.trim_matches('/'))
    };
    let path = vault.resolve_note(&relative)?;
    if path.is_file() {
        let (content, fingerprint) = crate::fsops::read(&path)?;
        return Ok(Execution::new(
            "daily.open",
            json!({"path": relative, "date": date.to_string(), "created": false, "content": content, "sha256": fingerprint.sha256}),
        ));
    }
    let content = load_template(&vault.path, &config, &filename)?;
    let route = write_route(context.mode, false)?;
    match route {
        WriteRoute::Headless => {
            let receipt = atomic_write(&vault, &path, &content, context.write_options())?;
            Ok(Execution::routed(
                "daily.open",
                json!({"path": relative, "date": date.to_string(), "created": true, "write": receipt}),
                route,
            ))
        }
        WriteRoute::App => {
            run_official(
                &vault,
                &[
                    "create".into(),
                    format!("path={relative}"),
                    format!("content={content}"),
                ],
            )?;
            let actual = fs::read_to_string(&path)
                .map_err(|e| ObsxError::io("Cannot verify daily note", &path, e))?;
            if actual != content {
                return Err(ObsxError::new(
                    "VERIFY_FAILED",
                    "Daily note verification failed",
                    500,
                    7,
                ));
            }
            Ok(Execution::routed(
                "daily.open",
                json!({"path": relative, "date": date.to_string(), "created": true, "verified": true}),
                route,
            ))
        }
    }
}

fn read_config(path: &Path) -> Result<Value> {
    if !path.is_file() {
        return Ok(Value::Object(serde_json::Map::new()));
    }
    let raw = fs::read_to_string(path).map_err(|e| ObsxError::io("Cannot read", path, e))?;
    Ok(serde_json::from_str(&raw)?)
}

fn load_template(vault: &Path, config: &Value, title: &str) -> Result<String> {
    let Some(template) = config.get("template").and_then(Value::as_str) else {
        return Ok(String::new());
    };
    let template = template.trim().trim_matches('/');
    let template = if template.ends_with(".md") {
        template.to_string()
    } else {
        format!("{template}.md")
    };
    let path = vault.join(&template);
    if !path.is_file() {
        return Err(ObsxError::not_found(format!(
            "Daily note template not found: {template}"
        )));
    }
    let content = fs::read_to_string(&path).map_err(|e| ObsxError::io("Cannot read", &path, e))?;
    Ok(render_template(
        &content,
        title,
        "YYYY-MM-DD",
        "HH:mm",
        Local::now(),
    ))
}
