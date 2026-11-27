use super::{Context, Execution, ensure_confirmation, read_text};
use crate::app::{WriteRoute, run_official, write_route};
use crate::error::{ObsxError, Result};
use crate::fsops::{atomic_write, fingerprint, move_to_trash};
use serde_json::json;

pub fn read(context: &Context<'_>, note: &str) -> Result<Execution> {
    let vault = context.vault()?;
    let path = vault.resolve_note(note)?;
    let (content, fingerprint) = crate::fsops::read(&path)?;
    Ok(Execution::new(
        "note.read",
        json!({
            "path": vault.relative(&path)?,
            "content": content,
            "bytes": fingerprint.size,
            "modifiedNs": fingerprint.modified_ns,
            "sha256": fingerprint.sha256,
        }),
    ))
}

pub fn create(context: &Context<'_>, note: &str, content: &str) -> Result<Execution> {
    if context.expected_sha256.is_some() {
        return Err(ObsxError::invalid(
            "--expected-sha256 cannot be used when creating a new note",
        ));
    }
    let vault = context.vault()?;
    let path = vault.resolve_note(note)?;
    let route = write_route(context.mode, false)?;
    match route {
        WriteRoute::Headless => {
            let receipt = atomic_write(&vault, &path, content, context.write_options())?;
            Ok(Execution::routed(
                "note.create",
                json!({"write": receipt}),
                route,
            ))
        }
        WriteRoute::App => {
            run_official(&vault, &app_args("create", note, content, false))?;
            verify_content(&path, content)?;
            let after = fingerprint(&path)?;
            Ok(Execution::routed(
                "note.create",
                json!({"path": vault.relative(&path)?, "after": after, "verified": true}),
                route,
            ))
        }
    }
}

pub fn append(context: &Context<'_>, note: &str, content: &str, inline: bool) -> Result<Execution> {
    let vault = context.vault()?;
    let path = vault.resolve_note(note)?;
    let (current, before) = crate::fsops::read(&path)?;
    check_expected(&before.sha256, context.expected_sha256)?;
    let expected = appended_content(&current, content, inline);
    let route = write_route(context.mode, false)?;
    match route {
        WriteRoute::Headless => {
            let receipt = atomic_write(&vault, &path, &expected, context.write_options())?;
            Ok(Execution::routed(
                "note.append",
                json!({"write": receipt}),
                route,
            ))
        }
        WriteRoute::App => {
            let mut args = app_args("append", note, content, false);
            if inline {
                args.push("inline".into());
            }
            run_official(&vault, &args)?;
            verify_content(&path, &expected)?;
            Ok(Execution::routed(
                "note.append",
                json!({"path": vault.relative(&path)?, "before": before, "after": fingerprint(&path)?, "verified": true}),
                route,
            ))
        }
    }
}

pub fn edit(
    context: &Context<'_>,
    note: &str,
    find: &str,
    replace: &str,
    all: bool,
) -> Result<Execution> {
    if find.is_empty() {
        return Err(ObsxError::invalid("--find cannot be empty"));
    }
    let vault = context.vault()?;
    let path = vault.resolve_note(note)?;
    let (current, before) = crate::fsops::read(&path)?;
    check_expected(&before.sha256, context.expected_sha256)?;
    let occurrences = current.matches(find).count();
    if occurrences == 0 {
        return Err(ObsxError::not_found(
            "The --find text was not found in the note",
        ));
    }
    let updated = if all {
        current.replace(find, replace)
    } else {
        current.replacen(find, replace, 1)
    };
    let route = write_route(context.mode, false)?;
    match route {
        WriteRoute::Headless => {
            let receipt = atomic_write(&vault, &path, &updated, context.write_options())?;
            Ok(Execution::routed(
                "note.edit",
                json!({"occurrences": if all { occurrences } else { 1 }, "write": receipt}),
                route,
            ))
        }
        WriteRoute::App => {
            run_official(&vault, &app_args("create", note, &updated, true))?;
            verify_content(&path, &updated)?;
            Ok(Execution::routed(
                "note.edit",
                json!({"occurrences": if all { occurrences } else { 1 }, "path": vault.relative(&path)?, "before": before, "after": fingerprint(&path)?, "verified": true}),
                route,
            ))
        }
    }
}

pub fn delete(context: &Context<'_>, note: &str, yes: bool) -> Result<Execution> {
    ensure_confirmation(yes, "note deletion")?;
    let vault = context.vault()?;
    let path = vault.resolve_note(note)?;
    let before = fingerprint(&path)?;
    check_expected(&before.sha256, context.expected_sha256)?;
    let route = write_route(context.mode, false)?;
    match route {
        WriteRoute::Headless => {
            let moved_to = move_to_trash(&vault, &path, context.expected_sha256)?;
            Ok(Execution::routed(
                "note.delete",
                json!({"path": vault.relative(&path)?, "movedTo": moved_to, "before": before, "verified": true}),
                route,
            ))
        }
        WriteRoute::App => {
            run_official(&vault, &["delete".into(), format!("path={note}")])?;
            if path.exists() {
                return Err(ObsxError::new(
                    "VERIFY_FAILED",
                    "Obsidian delete returned but the path still exists",
                    500,
                    7,
                ));
            }
            Ok(Execution::routed(
                "note.delete",
                json!({"path": vault.relative(&path)?, "before": before, "verified": true}),
                route,
            ))
        }
    }
}

fn app_args(command: &str, note: &str, content: &str, overwrite: bool) -> Vec<String> {
    let mut args = vec![
        command.into(),
        format!("path={note}"),
        format!("content={content}"),
    ];
    if overwrite {
        args.push("overwrite".into());
    }
    args
}

fn check_expected(actual: &str, expected: Option<&str>) -> Result<()> {
    if expected.is_some_and(|expected| !actual.eq_ignore_ascii_case(expected)) {
        return Err(ObsxError::conflict("SHA-256 precondition failed")
            .with_details(json!({"expectedSha256": expected, "actualSha256": actual})));
    }
    Ok(())
}

fn verify_content(path: &std::path::Path, expected: &str) -> Result<()> {
    let actual = read_text(path)?;
    if actual != expected {
        return Err(ObsxError::new(
            "VERIFY_FAILED",
            format!(
                "Obsidian wrote content that differs from the verified expectation: {}",
                path.display()
            ),
            500,
            7,
        ));
    }
    Ok(())
}

fn appended_content(current: &str, content: &str, inline: bool) -> String {
    if inline || current.is_empty() || current.ends_with('\n') {
        format!("{current}{content}")
    } else {
        format!("{current}\n{content}")
    }
}
