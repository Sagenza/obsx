use super::{Context, Execution, ensure_confirmation};
use crate::app::{WriteRoute, run_official, write_route};
use crate::error::{ObsxError, Result};
use crate::fsops::atomic_write;
use crate::markdown::{compose_document, get_nested, parse_document, remove_nested, set_nested};
use serde_json::json;
use serde_yaml::{Mapping, Value};

pub fn get(context: &Context<'_>, note: &str, name: Option<&str>) -> Result<Execution> {
    let vault = context.vault()?;
    let path = vault.resolve_note(note)?;
    let (content, _) = crate::fsops::read(&path)?;
    let document = parse_document(&content)?;
    let value = match name {
        Some(name) => get_nested(&document.properties, name)
            .cloned()
            .ok_or_else(|| ObsxError::not_found(format!("Property not found: {name}")))?,
        None => Value::Mapping(document.properties),
    };
    Ok(Execution::new(
        "props.get",
        json!({"path": vault.relative(&path)?, "name": name, "value": serde_json::to_value(value)?}),
    ))
}

pub fn set(context: &Context<'_>, note: &str, name: &str, raw_value: &str) -> Result<Execution> {
    if name.trim().is_empty() {
        return Err(ObsxError::invalid("Property name cannot be empty"));
    }
    let value: Value = serde_yaml::from_str(raw_value)?;
    let vault = context.vault()?;
    let path = vault.resolve_note(note)?;
    let (content, _) = crate::fsops::read(&path)?;
    let mut document = parse_document(&content)?;
    set_nested(&mut document.properties, name, value.clone())?;
    let updated = compose_document(&document)?;
    let route = write_route(context.mode, false)?;
    if route == WriteRoute::App {
        if name.contains('.') || matches!(value, Value::Mapping(_) | Value::Sequence(_)) {
            return Err(ObsxError::unsupported(
                "Nested and structured properties require headless mode with Obsidian closed",
            ));
        }
        let property_type = match value {
            Value::Bool(_) => Some("checkbox"),
            Value::Number(_) => Some("number"),
            _ => Some("text"),
        };
        let value_text = match &value {
            Value::String(value) => value.clone(),
            Value::Bool(value) => value.to_string(),
            Value::Number(value) => value.to_string(),
            Value::Null => String::new(),
            _ => unreachable!(),
        };
        let mut args = vec![
            "property:set".into(),
            format!("path={note}"),
            format!("name={name}"),
            format!("value={value_text}"),
        ];
        if let Some(property_type) = property_type {
            args.push(format!("type={property_type}"));
        }
        run_official(&vault, &args)?;
        let actual = parse_document(&crate::fsops::read(&path)?.0)?;
        if get_nested(&actual.properties, name) != Some(&value) {
            return Err(ObsxError::new(
                "VERIFY_FAILED",
                "Obsidian property:set returned, but the typed YAML value differs",
                500,
                7,
            ));
        }
        return Ok(Execution::routed(
            "props.set",
            json!({"path": vault.relative(&path)?, "name": name, "value": serde_json::to_value(value)?, "verified": true}),
            route,
        ));
    }
    let receipt = atomic_write(&vault, &path, &updated, context.write_options())?;
    Ok(Execution::routed(
        "props.set",
        json!({"name": name, "value": serde_json::to_value(value)?, "write": receipt}),
        route,
    ))
}

pub fn remove(context: &Context<'_>, note: &str, name: &str, yes: bool) -> Result<Execution> {
    ensure_confirmation(yes, "property removal")?;
    let vault = context.vault()?;
    let path = vault.resolve_note(note)?;
    let (content, _) = crate::fsops::read(&path)?;
    let mut document = parse_document(&content)?;
    let removed = remove_nested(&mut document.properties, name)
        .ok_or_else(|| ObsxError::not_found(format!("Property not found: {name}")))?;
    let updated = compose_document(&document)?;
    let route = write_route(context.mode, false)?;
    if route == WriteRoute::App {
        if name.contains('.') {
            return Err(ObsxError::unsupported(
                "Nested properties require headless mode",
            ));
        }
        run_official(
            &vault,
            &[
                "property:remove".into(),
                format!("path={note}"),
                format!("name={name}"),
            ],
        )?;
        let actual = parse_document(&crate::fsops::read(&path)?.0)?;
        if get_nested(&actual.properties, name).is_some() {
            return Err(ObsxError::new(
                "VERIFY_FAILED",
                "Property still exists after Obsidian removal",
                500,
                7,
            ));
        }
        return Ok(Execution::routed(
            "props.remove",
            json!({"path": vault.relative(&path)?, "name": name, "removed": serde_json::to_value(removed)?, "verified": true}),
            route,
        ));
    }
    let receipt = atomic_write(&vault, &path, &updated, context.write_options())?;
    Ok(Execution::routed(
        "props.remove",
        json!({"name": name, "removed": serde_json::to_value(removed)?, "write": receipt}),
        route,
    ))
}

#[allow(dead_code)]
fn empty_mapping() -> Mapping {
    Mapping::new()
}
