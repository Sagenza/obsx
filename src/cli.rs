use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Auto,
    App,
    Headless,
}

#[derive(Debug, Parser)]
#[command(name = "obsx", version, about = "Safe dual-mode Obsidian vault CLI")]
pub struct Cli {
    /// Emit the stable machine-readable JSON envelope.
    #[arg(long, global = true)]
    pub json: bool,

    /// Execution mode for mutations. Reads stay headless unless APP is required.
    #[arg(long, global = true, value_enum, default_value_t = Mode::Auto)]
    pub mode: Mode,

    /// Vault path. Falls back to OBSX_VAULT, the current vault, or one known vault.
    #[arg(long, global = true)]
    pub vault: Option<PathBuf>,

    /// Save a rotating backup before overwriting a file.
    #[arg(long, global = true)]
    pub backup: bool,

    /// Require the current file SHA-256 before a mutation.
    #[arg(long, global = true)]
    pub expected_sha256: Option<String>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    Vaults {
        #[command(subcommand)]
        command: VaultsCommand,
    },
    App {
        #[command(subcommand)]
        command: AppCommand,
    },
    Note {
        #[command(subcommand)]
        command: NoteCommand,
    },
    Search {
        query: String,
        #[arg(long)]
        tag: Option<String>,
        #[arg(long)]
        path: Option<String>,
        #[arg(long, default_value_t = 100)]
        limit: usize,
        #[arg(long)]
        case: bool,
    },
    Links {
        #[command(subcommand)]
        command: LinksCommand,
    },
    Props {
        #[command(subcommand)]
        command: PropsCommand,
    },
    Tags {
        #[command(subcommand)]
        command: TagsCommand,
    },
    Daily {
        #[command(subcommand)]
        command: DailyCommand,
    },
    Template {
        #[command(subcommand)]
        command: TemplateCommand,
    },
    Rename {
        note: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        yes: bool,
    },
    Bases {
        #[command(subcommand)]
        command: BasesCommand,
    },
    Dataview {
        #[command(subcommand)]
        command: DataviewCommand,
    },
    /// Sync #sapp checkbox tasks with SingularityApp.
    Sapp {
        #[command(subcommand)]
        command: SappCommand,
    },
    Watch {
        #[arg(long, default_value_t = 250)]
        debounce_ms: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum VaultsCommand {
    List,
    Info,
}

#[derive(Debug, Subcommand)]
pub enum AppCommand {
    Status,
}

#[derive(Debug, Subcommand)]
pub enum NoteCommand {
    Read {
        note: String,
    },
    Create {
        note: String,
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        content: String,
    },
    Append {
        note: String,
        #[arg(long, allow_hyphen_values = true)]
        content: String,
        #[arg(long)]
        inline: bool,
    },
    Edit {
        note: String,
        #[arg(long, allow_hyphen_values = true)]
        find: String,
        #[arg(long, allow_hyphen_values = true)]
        replace: String,
        #[arg(long)]
        all: bool,
    },
    Delete {
        note: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum LinksCommand {
    List { note: Option<String> },
    Backlinks { note: String },
}

#[derive(Debug, Subcommand)]
pub enum PropsCommand {
    Get {
        note: String,
        name: Option<String>,
    },
    Set {
        note: String,
        name: String,
        value: String,
    },
    Remove {
        note: String,
        name: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum TagsCommand {
    List,
    Rename {
        old: String,
        new: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum DailyCommand {
    Today,
    Open { date: String },
}

#[derive(Debug, Subcommand)]
pub enum TemplateCommand {
    List,
    Apply {
        template: String,
        note: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum BasesCommand {
    Query {
        file: String,
        #[arg(long)]
        view: Option<String>,
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
}

#[derive(Debug, Subcommand)]
pub enum SappCommand {
    /// Full pass: push tasks, pull completion marks, report orphans.
    Sync {
        #[arg(long)]
        dry_run: bool,
    },
    /// Push #sapp checkbox tasks from notes to SingularityApp.
    Push {
        #[arg(long)]
        dry_run: bool,
    },
    /// Pull completion marks from SingularityApp into notes.
    Pull {
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum DataviewCommand {
    Query { dql: String },
}

pub fn read_content(value: &str) -> crate::error::Result<String> {
    if value == "-" {
        use std::io::Read;
        let mut content = String::new();
        std::io::stdin()
            .read_to_string(&mut content)
            .map_err(|error| {
                crate::error::ObsxError::new(
                    "STDIN_ERROR",
                    format!("Cannot read content from stdin: {error}"),
                    400,
                    4,
                )
            })?;
        Ok(content)
    } else {
        Ok(value.replace("\\n", "\n").replace("\\t", "\t"))
    }
}
