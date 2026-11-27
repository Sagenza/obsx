use crate::error::{ObsxError, Result};
use crate::vault::Vault;
use chrono::Utc;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fingerprint {
    pub size: u64,
    pub modified_ns: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy)]
pub struct WriteOptions<'a> {
    pub backup: bool,
    pub expected_sha256: Option<&'a str>,
    pub keep_backups: usize,
}

impl<'a> Default for WriteOptions<'a> {
    fn default() -> Self {
        Self {
            backup: false,
            expected_sha256: None,
            keep_backups: 10,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteReceipt {
    pub path: String,
    pub bytes: usize,
    pub before: Option<Fingerprint>,
    pub after: Fingerprint,
    pub backup: Option<String>,
    pub verified: bool,
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn fingerprint(path: &Path) -> Result<Fingerprint> {
    let metadata = fs::metadata(path).map_err(|e| ObsxError::io("Cannot stat", path, e))?;
    let modified_ns = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos().min(u64::MAX as u128) as u64)
        .unwrap_or(0);
    let bytes = fs::read(path).map_err(|e| ObsxError::io("Cannot read", path, e))?;
    let after = fs::metadata(path).map_err(|e| ObsxError::io("Cannot stat", path, e))?;
    if metadata.len() != after.len()
        || metadata.modified().ok() != after.modified().ok()
        || bytes.len() as u64 != after.len()
    {
        return Err(ObsxError::conflict(format!(
            "File changed while it was being read: {}",
            path.display()
        )));
    }
    Ok(Fingerprint {
        size: bytes.len() as u64,
        modified_ns,
        sha256: sha256_bytes(&bytes),
    })
}

pub fn read(path: &Path) -> Result<(String, Fingerprint)> {
    let bytes = fs::read(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ObsxError::not_found(format!("Note not found: {}", path.display()))
        } else {
            ObsxError::io("Cannot read", path, e)
        }
    })?;
    let content = String::from_utf8(bytes)
        .map_err(|_| ObsxError::invalid(format!("File is not UTF-8: {}", path.display())))?;
    let fingerprint = fingerprint(path)?;
    Ok((content, fingerprint))
}

pub fn atomic_write(
    vault: &Vault,
    path: &Path,
    content: &str,
    options: WriteOptions<'_>,
) -> Result<WriteReceipt> {
    vault.ensure_inside(path)?;
    let before = if path.exists() {
        Some(fingerprint(path)?)
    } else {
        None
    };
    if let (Some(actual), Some(expected)) = (&before, options.expected_sha256) {
        if !actual.sha256.eq_ignore_ascii_case(expected) {
            return Err(conflict(path, Some(actual), expected));
        }
    }
    let parent = path
        .parent()
        .ok_or_else(|| ObsxError::invalid("Target has no parent directory"))?;
    fs::create_dir_all(parent).map_err(|e| ObsxError::io("Cannot create", parent, e))?;
    vault.ensure_inside(parent)?;

    let mut temp = NamedTempFile::new_in(parent)
        .map_err(|e| ObsxError::io("Cannot create temporary file in", parent, e))?;
    temp.write_all(content.as_bytes())
        .and_then(|_| temp.flush())
        .map_err(|e| ObsxError::io("Cannot write temporary file for", path, e))?;
    temp.as_file()
        .sync_all()
        .map_err(|e| ObsxError::io("Cannot sync temporary file for", path, e))?;

    ensure_unchanged(path, &before, options.expected_sha256)?;
    let backup = if options.backup && before.is_some() {
        Some(create_backup(vault, path, options.keep_backups)?)
    } else {
        None
    };
    ensure_unchanged(path, &before, options.expected_sha256)?;

    if before.is_none() {
        temp.persist_noclobber(path).map_err(|e| {
            if path.exists() {
                ObsxError::conflict(format!(
                    "A new file appeared before create completed: {}",
                    path.display()
                ))
            } else {
                ObsxError::io("Cannot persist", path, e.error)
            }
        })?;
    } else {
        temp.persist(path)
            .map_err(|e| ObsxError::io("Cannot atomically replace", path, e.error))?;
    }
    let verified = fs::read(path).map_err(|e| ObsxError::io("Cannot verify", path, e))?;
    if verified != content.as_bytes() {
        return Err(ObsxError::new(
            "VERIFY_FAILED",
            format!("Post-write verification failed: {}", path.display()),
            500,
            7,
        ));
    }
    let after = fingerprint(path)?;
    Ok(WriteReceipt {
        path: vault.relative(path)?,
        bytes: content.len(),
        before,
        after,
        backup,
        verified: true,
    })
}

fn ensure_unchanged(
    path: &Path,
    before: &Option<Fingerprint>,
    expected_sha256: Option<&str>,
) -> Result<()> {
    let current = if path.exists() {
        Some(fingerprint(path)?)
    } else {
        None
    };
    if &current != before {
        return Err(ObsxError::conflict(format!(
            "File changed between read and atomic rename: {}",
            path.display()
        ))
        .with_details(json!({"before": before, "current": current})));
    }
    if let (Some(actual), Some(expected)) = (&current, expected_sha256) {
        if !actual.sha256.eq_ignore_ascii_case(expected) {
            return Err(conflict(path, Some(actual), expected));
        }
    }
    Ok(())
}

fn conflict(path: &Path, actual: Option<&Fingerprint>, expected: &str) -> ObsxError {
    ObsxError::conflict(format!("SHA-256 precondition failed: {}", path.display()))
        .with_details(json!({"expectedSha256": expected, "actual": actual}))
}

fn create_backup(vault: &Vault, path: &Path, keep: usize) -> Result<String> {
    let relative = vault.relative(path)?;
    let relative_path = Path::new(&relative);
    let stem = relative_path
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("note");
    let parent = relative_path.parent().unwrap_or_else(|| Path::new(""));
    let directory = vault.path.join(".obsx/backups").join(parent).join(stem);
    fs::create_dir_all(&directory).map_err(|e| ObsxError::io("Cannot create", &directory, e))?;
    let before = fingerprint(path)?;
    let name = format!(
        "{}-{}.bak",
        Utc::now().format("%Y%m%dT%H%M%S%.3fZ"),
        &before.sha256[..12]
    );
    let destination = directory.join(name);
    fs::copy(path, &destination)
        .map_err(|e| ObsxError::io("Cannot back up to", &destination, e))?;
    let backup_fingerprint = fingerprint(&destination)?;
    if backup_fingerprint.sha256 != before.sha256 {
        return Err(ObsxError::new(
            "BACKUP_VERIFY_FAILED",
            "Backup hash differs from the source",
            500,
            7,
        ));
    }
    rotate_backups(&directory, keep.max(1))?;
    vault.relative(&destination)
}

fn rotate_backups(directory: &Path, keep: usize) -> Result<()> {
    let mut entries = fs::read_dir(directory)
        .map_err(|e| ObsxError::io("Cannot list", directory, e))?
        .filter_map(std::result::Result::ok)
        .filter(|entry| entry.path().is_file())
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    let remove_count = entries.len().saturating_sub(keep);
    for entry in entries.into_iter().take(remove_count) {
        fs::remove_file(entry.path())
            .map_err(|e| ObsxError::io("Cannot rotate backup", &entry.path(), e))?;
    }
    Ok(())
}

pub fn move_to_trash(vault: &Vault, path: &Path, expected_sha256: Option<&str>) -> Result<String> {
    let before = fingerprint(path)?;
    if let Some(expected) = expected_sha256 {
        if !before.sha256.eq_ignore_ascii_case(expected) {
            return Err(conflict(path, Some(&before), expected));
        }
    }
    let directory = vault.path.join(".obsx/trash");
    fs::create_dir_all(&directory).map_err(|e| ObsxError::io("Cannot create", &directory, e))?;
    let filename = path
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("note.md");
    let destination = directory.join(format!(
        "{}-{filename}",
        Utc::now().format("%Y%m%dT%H%M%S%.3fZ")
    ));
    let current = fingerprint(path)?;
    if current != before {
        return Err(ObsxError::conflict(
            "File changed before it was moved to .obsx/trash",
        ));
    }
    fs::rename(path, &destination).map_err(|e| ObsxError::io("Cannot move to trash", path, e))?;
    if path.exists() || !destination.is_file() {
        return Err(ObsxError::new(
            "VERIFY_FAILED",
            "Delete verification failed",
            500,
            7,
        ));
    }
    vault.relative(&destination)
}

pub fn atomic_move(
    vault: &Vault,
    source: &Path,
    destination: &Path,
    backup: bool,
) -> Result<(String, String)> {
    vault.ensure_inside(source)?;
    vault.ensure_inside(destination)?;
    if !source.is_file() {
        return Err(ObsxError::not_found(format!(
            "Source not found: {}",
            source.display()
        )));
    }
    if destination.exists() {
        return Err(ObsxError::conflict(format!(
            "Destination exists: {}",
            destination.display()
        )));
    }
    let before = fingerprint(source)?;
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|e| ObsxError::io("Cannot create", parent, e))?;
    }
    if backup {
        create_backup(vault, source, 10)?;
    }
    if fingerprint(source)? != before || destination.exists() {
        return Err(ObsxError::conflict(
            "Rename preconditions changed before move",
        ));
    }
    fs::rename(source, destination).map_err(|e| ObsxError::io("Cannot rename", source, e))?;
    if source.exists() || !destination.is_file() {
        return Err(ObsxError::new(
            "VERIFY_FAILED",
            "Rename verification failed",
            500,
            7,
        ));
    }
    Ok((vault.relative(source)?, vault.relative(destination)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn vault() -> (TempDir, Vault) {
        let temp = TempDir::new().unwrap();
        fs::create_dir(temp.path().join(".obsidian")).unwrap();
        let vault = Vault {
            id: None,
            name: "Test".into(),
            path: temp.path().canonicalize().unwrap(),
        };
        (temp, vault)
    }

    #[test]
    fn writes_atomically_and_verifies() {
        let (_temp, vault) = vault();
        let path = vault.path.join("note.md");
        let receipt = atomic_write(&vault, &path, "hello", WriteOptions::default()).unwrap();
        assert!(receipt.verified);
        assert_eq!(fs::read_to_string(path).unwrap(), "hello");
    }

    #[test]
    fn rejects_wrong_precondition_and_preserves_file() {
        let (_temp, vault) = vault();
        let path = vault.path.join("note.md");
        fs::write(&path, "original").unwrap();
        let result = atomic_write(
            &vault,
            &path,
            "replacement",
            WriteOptions {
                expected_sha256: Some("00"),
                ..WriteOptions::default()
            },
        );
        assert!(result.is_err());
        assert_eq!(result.unwrap_err().http_status, 409);
        assert_eq!(fs::read_to_string(path).unwrap(), "original");
    }

    #[test]
    fn rotates_backups() {
        let (_temp, vault) = vault();
        let path = vault.path.join("note.md");
        fs::write(&path, "v0").unwrap();
        for index in 1..=4 {
            atomic_write(
                &vault,
                &path,
                &format!("v{index}"),
                WriteOptions {
                    backup: true,
                    keep_backups: 2,
                    ..WriteOptions::default()
                },
            )
            .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let directory = vault.path.join(".obsx/backups/note");
        assert_eq!(fs::read_dir(directory).unwrap().count(), 2);
        assert_eq!(fs::read_to_string(path).unwrap(), "v4");
    }
}
