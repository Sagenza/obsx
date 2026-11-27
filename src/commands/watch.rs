use super::{Context, Execution};
use crate::error::{ObsxError, Result};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use serde_json::json;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

static STOP: OnceLock<Arc<AtomicBool>> = OnceLock::new();

pub fn run(context: &Context<'_>, debounce_ms: u64) -> Result<Execution> {
    let vault = context.vault()?;
    let (sender, receiver) = mpsc::sync_channel::<notify::Result<Event>>(1024);
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = sender.try_send(event);
    })
    .map_err(|e| ObsxError::new("WATCH_ERROR", format!("Cannot create watcher: {e}"), 500, 7))?;
    watcher
        .watch(&vault.path, RecursiveMode::Recursive)
        .map_err(|e| ObsxError::new("WATCH_ERROR", format!("Cannot watch vault: {e}"), 500, 7))?;
    let stop = STOP
        .get_or_init(|| Arc::new(AtomicBool::new(false)))
        .clone();
    stop.store(false, Ordering::SeqCst);
    let handler_flag = stop.clone();
    ctrlc::set_handler(move || handler_flag.store(true, Ordering::SeqCst)).map_err(|e| {
        ObsxError::new(
            "WATCH_ERROR",
            format!("Cannot install Ctrl-C handler: {e}"),
            500,
            7,
        )
    })?;
    let debounce = Duration::from_millis(debounce_ms.clamp(10, 60_000));
    let mut recent: HashMap<PathBuf, Instant> = HashMap::new();
    let mut emitted = 0usize;
    let mut dropped = 0usize;
    while !stop.load(Ordering::SeqCst) {
        match receiver.recv_timeout(Duration::from_millis(200)) {
            Ok(Ok(event)) => {
                let event_kind = kind(&event);
                for path in event.paths {
                    if internal(&vault.path, &path) {
                        continue;
                    }
                    let now = Instant::now();
                    if recent
                        .get(&path)
                        .is_some_and(|last| now.duration_since(*last) < debounce)
                    {
                        dropped += 1;
                        continue;
                    }
                    recent.insert(path.clone(), now);
                    let relative = path
                        .strip_prefix(&vault.path)
                        .map(|v| v.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_else(|_| path.to_string_lossy().to_string());
                    let line = json!({
                        "kind": event_kind,
                        "path": relative,
                        "timestamp": chrono::Utc::now().to_rfc3339(),
                    });
                    println!("{line}");
                    std::io::stdout().flush().map_err(|e| {
                        ObsxError::io("Cannot flush", PathBuf::from("stdout").as_path(), e)
                    })?;
                    emitted += 1;
                }
            }
            Ok(Err(error)) => {
                return Err(ObsxError::new("WATCH_ERROR", error.to_string(), 500, 7));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        recent.retain(|_, last| last.elapsed() > debounce * 4);
    }
    Ok(Execution::new(
        "watch",
        json!({"stopped": true, "emitted": emitted, "debounced": dropped, "queueCapacity": 1024}),
    ))
}

fn internal(root: &std::path::Path, path: &std::path::Path) -> bool {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .any(|component| {
            component.as_os_str().to_str().is_some_and(|part| {
                [".obsidian", ".obsx", ".trash"]
                    .iter()
                    .any(|blocked| part.eq_ignore_ascii_case(blocked))
            })
        })
}

fn kind(event: &Event) -> &'static str {
    match event.kind {
        EventKind::Create(_) => "create",
        EventKind::Modify(_) => "modify",
        EventKind::Remove(_) => "remove",
        EventKind::Access(_) => "access",
        EventKind::Other => "other",
        EventKind::Any => "any",
    }
}
