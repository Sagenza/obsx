use super::{Context, Execution, ensure_confirmation};
use crate::app::{WriteRoute, run_official, write_route};
use crate::error::{ObsxError, Result};
use crate::fsops::atomic_write;
use crate::markdown::{moment_to_chrono, render_template};
use chrono::Local;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub fn list(context: &Context<'_>) -> Result<Execution> {
    let vault = context.vault()?;
    let config = read_config(&vault.path.join(".obsidian/templates.json"))?;
    let folder = template_folder(&config);
    let root = vault.path.join(&folder);
    let mut templates = Vec::new();
    if root.is_dir() {
        for entry in WalkDir::new(&root).follow_links(false) {
            let entry =
                entry.map_err(|e| ObsxError::invalid(format!("Cannot walk templates: {e}")))?;
            if entry.file_type().is_file()
                && entry.path().extension().and_then(|v| v.to_str()) == Some("md")
            {
                templates.push(vault.relative(entry.path())?);
            }
        }
    }
    templates.sort();
    Ok(Execution::new(
        "template.list",
        json!({"folder": folder, "templates": templates, "count": templates.len()}),
    ))
}

pub fn apply(
    context: &Context<'_>,
    template: &str,
    note: &str,
    title: Option<&str>,
    yes: bool,
) -> Result<Execution> {
    let vault = context.vault()?;
    let config = read_config(&vault.path.join(".obsidian/templates.json"))?;
    let template_path = resolve_template(&vault.path, &config, template)?;
    let content = fs::read_to_string(&template_path)
        .map_err(|e| ObsxError::io("Cannot read", &template_path, e))?;
    let target = vault.resolve_note(note)?;
    let exists = target.exists();
    if exists {
        ensure_confirmation(yes, "overwriting a note with a template")?;
    }
    let title = title.map(str::to_string).unwrap_or_else(|| {
        target
            .file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_string()
    });
    let date_format = config
        .get("dateFormat")
        .and_then(Value::as_str)
        .unwrap_or("YYYY-MM-DD");
    let time_format = config
        .get("timeFormat")
        .and_then(Value::as_str)
        .unwrap_or("HH:mm");
    let rendered = render_template(&content, &title, date_format, time_format, Local::now());
    let route = write_route(context.mode, false)?;
    match route {
        WriteRoute::Headless => {
            let receipt = atomic_write(&vault, &target, &rendered, context.write_options())?;
            Ok(Execution::routed(
                "template.apply",
                json!({"template": vault.relative(&template_path)?, "title": title, "write": receipt}),
                route,
            ))
        }
        WriteRoute::App => {
            let mut args = vec![
                "create".into(),
                format!("path={note}"),
                format!("content={rendered}"),
            ];
            if exists {
                args.push("overwrite".into());
            }
            run_official(&vault, &args)?;
            let actual = fs::read_to_string(&target)
                .map_err(|e| ObsxError::io("Cannot verify", &target, e))?;
            if actual != rendered {
                return Err(ObsxError::new(
                    "VERIFY_FAILED",
                    "Template verification failed",
                    500,
                    7,
                ));
            }
            Ok(Execution::routed(
                "template.apply",
                json!({"path": note, "title": title, "verified": true}),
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

fn template_folder(config: &Value) -> String {
    config
        .get("folder")
        .and_then(Value::as_str)
        .unwrap_or("Templates")
        .trim()
        .trim_matches('/')
        .to_string()
}

fn resolve_template(vault: &Path, config: &Value, selector: &str) -> Result<PathBuf> {
    let folder = template_folder(config);
    let selector = selector.trim().trim_matches('/');
    let with_folder = if selector.starts_with(&format!("{folder}/")) {
        selector.to_string()
    } else {
        format!("{folder}/{selector}")
    };
    let relative = if with_folder.ends_with(".md") {
        with_folder
    } else {
        format!("{with_folder}.md")
    };
    let direct = vault.join(&relative);
    if direct.is_file() {
        return Ok(direct);
    }
    let mut matches = Vec::new();
    let wanted = Path::new(&relative)
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("");
    for entry in WalkDir::new(vault.join(&folder)).follow_links(false) {
        let entry = entry.map_err(|e| ObsxError::invalid(format!("Cannot walk templates: {e}")))?;
        if entry.path().is_file()
            && entry.path().file_stem().and_then(|v| v.to_str()) == Some(wanted)
        {
            matches.push(entry.path().to_path_buf());
        }
    }
    match matches.len() {
        0 => Err(ObsxError::not_found(format!(
            "Template not found: {selector}"
        ))),
        1 => Ok(matches.remove(0)),
        _ => Err(ObsxError::conflict(format!(
            "Template name is ambiguous: {selector}"
        ))),
    }
}

#[allow(dead_code)]
fn _format_example(format: &str) -> String {
    Local::now().format(&moment_to_chrono(format)).to_string()
}
