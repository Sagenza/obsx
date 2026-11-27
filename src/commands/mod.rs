pub mod bases;
pub mod daily;
pub mod dataview;
pub mod links;
pub mod notes;
pub mod props;
pub mod rename;
pub mod sapp;
pub mod search;
pub mod tags;
pub mod templates;
pub mod watch;

use crate::app::WriteRoute;
use crate::cli::Mode;
use crate::error::Result;
use crate::fsops::WriteOptions;
use crate::vault::Vault;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct Context<'a> {
    pub mode: Mode,
    pub vault_selector: Option<&'a PathBuf>,
    pub backup: bool,
    pub expected_sha256: Option<&'a str>,
}

impl<'a> Context<'a> {
    pub fn vault(&self) -> Result<Vault> {
        Vault::resolve(self.vault_selector.map(PathBuf::as_path))
    }

    pub fn write_options(&self) -> WriteOptions<'a> {
        WriteOptions {
            backup: self.backup,
            expected_sha256: self.expected_sha256,
            ..WriteOptions::default()
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Execution {
    pub command: String,
    pub data: Value,
    pub route: Option<WriteRoute>,
    pub warnings: Vec<String>,
}

impl Execution {
    pub fn new(command: impl Into<String>, data: Value) -> Self {
        Self {
            command: command.into(),
            data,
            route: None,
            warnings: Vec::new(),
        }
    }

    pub fn routed(command: impl Into<String>, data: Value, route: WriteRoute) -> Self {
        Self {
            command: command.into(),
            data,
            route: Some(route),
            warnings: Vec::new(),
        }
    }

    pub fn with_warnings(mut self, warnings: Vec<String>) -> Self {
        self.warnings = warnings;
        self
    }
}

pub fn ensure_confirmation(yes: bool, action: &str) -> Result<()> {
    if yes {
        Ok(())
    } else {
        Err(crate::error::ObsxError::invalid(format!(
            "Refusing {action} without explicit --yes"
        )))
    }
}

pub fn read_text(path: &Path) -> Result<String> {
    crate::fsops::read(path).map(|(content, _)| content)
}
