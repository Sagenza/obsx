use crate::error::{ObsxError, Result};
use serde::Serialize;
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};
use walkdir::{DirEntry, WalkDir};

const INTERNAL_DIRS: [&str; 3] = [".obsidian", ".obsx", ".trash"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Vault {
    pub id: Option<String>,
    pub name: String,
    pub path: PathBuf,
}

impl Vault {
    pub fn resolve(selector: Option<&Path>) -> Result<Self> {
        let candidate = if let Some(path) = selector {
            path.to_path_buf()
        } else if let Some(path) = env::var_os("OBSX_VAULT") {
            PathBuf::from(path)
        } else {
            let cwd =
                env::current_dir().map_err(|e| ObsxError::io("Cannot read", Path::new("."), e))?;
            let local = cwd
                .ancestors()
                .find(|path| path.join(".obsidian").is_dir())
                .map(Path::to_path_buf);
            match local {
                Some(path) => path,
                None => {
                    let known = discover()?;
                    let existing: Vec<_> =
                        known.iter().filter(|v| v.path.is_dir()).cloned().collect();
                    if existing.len() == 1 {
                        existing[0].path.clone()
                    } else {
                        return Err(ObsxError::invalid(
                            "Select a vault with --vault or OBSX_VAULT; no unique vault was detected",
                        )
                        .with_details(json!({"knownVaults": known})));
                    }
                }
            }
        };
        let path = candidate
            .canonicalize()
            .map_err(|e| ObsxError::io("Cannot open vault", &candidate, e))?;
        if !path.is_dir() || !path.join(".obsidian").is_dir() {
            return Err(ObsxError::invalid(format!(
                "Not an Obsidian vault (missing .obsidian): {}",
                path.display()
            )));
        }
        let id = discover()?
            .iter()
            .find(|known| known.path.canonicalize().ok().as_ref() == Some(&path))
            .and_then(|known| known.id.clone());
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("Vault")
            .to_string();
        Ok(Self { id, name, path })
    }

    pub fn relative(&self, path: &Path) -> Result<String> {
        path.strip_prefix(&self.path)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .map_err(|_| ObsxError::invalid("Path escapes the selected vault"))
    }

    pub fn resolve_file(&self, relative: &str) -> Result<PathBuf> {
        let relative = normalize_relative(relative)?;
        let path = self.path.join(&relative);
        self.ensure_inside(&path)?;
        Ok(path)
    }

    pub fn resolve_note(&self, relative: &str) -> Result<PathBuf> {
        let normalized = normalize_relative(relative)?;
        if Path::new(&normalized).extension().and_then(|v| v.to_str()) != Some("md") {
            return Err(ObsxError::invalid(
                "Exact note path must include the .md extension",
            ));
        }
        self.resolve_file(&normalized)
    }

    pub fn ensure_inside(&self, path: &Path) -> Result<()> {
        let probe = if path.exists() {
            path.to_path_buf()
        } else {
            path.ancestors()
                .find(|ancestor| ancestor.exists())
                .unwrap_or(&self.path)
                .to_path_buf()
        };
        let canonical = probe
            .canonicalize()
            .map_err(|e| ObsxError::io("Cannot resolve", &probe, e))?;
        if !canonical.starts_with(&self.path) {
            return Err(ObsxError::new(
                "PATH_ESCAPE",
                "The selected path resolves outside the vault",
                403,
                4,
            ));
        }
        Ok(())
    }
}

pub fn discover() -> Result<Vec<Vault>> {
    let Some(config) = obsidian_config() else {
        return Ok(Vec::new());
    };
    if !config.is_file() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&config).map_err(|e| ObsxError::io("Cannot read", &config, e))?;
    let value: Value = serde_json::from_str(&raw)?;
    let mut vaults = Vec::new();
    if let Some(entries) = value.get("vaults").and_then(Value::as_object) {
        for (id, entry) in entries {
            if let Some(path) = entry.get("path").and_then(Value::as_str) {
                let path = PathBuf::from(path);
                let name = path
                    .file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or("Vault")
                    .to_string();
                vaults.push(Vault {
                    id: Some(id.clone()),
                    name,
                    path,
                });
            }
        }
    }
    vaults.sort_by_key(|vault| vault.name.to_lowercase());
    Ok(vaults)
}

fn obsidian_config() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData/Roaming"))
            })
            .map(|p| p.join("obsidian/obsidian.json"))
    }
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME")
            .map(|p| PathBuf::from(p).join("Library/Application Support/obsidian/obsidian.json"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .map(|p| p.join("obsidian/obsidian.json"))
    }
}

pub fn normalize_relative(relative: &str) -> Result<String> {
    let replaced = relative.trim().replace('\\', "/");
    if replaced.is_empty() {
        return Err(ObsxError::invalid("Path cannot be empty"));
    }
    let path = Path::new(&replaced);
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(value) => {
                let value = value.to_string_lossy();
                if INTERNAL_DIRS
                    .iter()
                    .any(|blocked| value.eq_ignore_ascii_case(blocked))
                {
                    return Err(ObsxError::new(
                        "INTERNAL_PATH",
                        format!("Access to internal directory is forbidden: {value}"),
                        403,
                        4,
                    ));
                }
                parts.push(value.to_string());
            }
            Component::CurDir => {}
            _ => {
                return Err(ObsxError::new(
                    "PATH_TRAVERSAL",
                    "Absolute paths, drive prefixes and '..' are forbidden",
                    403,
                    4,
                ));
            }
        }
    }
    if parts.is_empty() {
        return Err(ObsxError::invalid("Path cannot be empty"));
    }
    Ok(parts.join("/"))
}

fn excluded(entry: &DirEntry) -> bool {
    entry.file_type().is_dir()
        && entry
            .file_name()
            .to_str()
            .map(|name| {
                INTERNAL_DIRS
                    .iter()
                    .any(|blocked| name.eq_ignore_ascii_case(blocked))
            })
            .unwrap_or(false)
}

pub fn list_files(vault: &Vault, extension: Option<&str>) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(&vault.path)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| !excluded(entry))
    {
        let entry = entry.map_err(|e| {
            ObsxError::new(
                "VAULT_WALK_ERROR",
                format!("Cannot walk vault: {e}"),
                500,
                7,
            )
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        if extension.is_some_and(|expected| {
            entry.path().extension().and_then(|v| v.to_str()) != Some(expected)
        }) {
            continue;
        }
        files.push(entry.path().to_path_buf());
    }
    files.sort_by(|a, b| {
        a.strip_prefix(&vault.path)
            .unwrap_or(a)
            .to_string_lossy()
            .to_lowercase()
            .cmp(
                &b.strip_prefix(&vault.path)
                    .unwrap_or(b)
                    .to_string_lossy()
                    .to_lowercase(),
            )
    });
    Ok(files)
}

pub fn list_notes(vault: &Vault) -> Result<Vec<PathBuf>> {
    list_files(vault, Some("md"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_and_internal_paths() {
        for value in [
            "../x.md",
            "/tmp/x.md",
            "a/../../x.md",
            ".obsidian/app.json",
            ".obsx/x",
        ] {
            assert!(normalize_relative(value).is_err(), "accepted {value}");
        }
    }

    #[test]
    fn normalizes_without_fuzzy_resolution() {
        assert_eq!(
            normalize_relative("folder\\note.md").unwrap(),
            "folder/note.md"
        );
        assert_eq!(
            normalize_relative("./folder/note.md").unwrap(),
            "folder/note.md"
        );
    }
}
