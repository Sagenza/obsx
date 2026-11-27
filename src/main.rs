mod app;
mod branding;
mod cli;
mod commands;
mod error;
mod fsops;
mod markdown;
mod query;
mod update;
mod vault;

use clap::Parser;
use cli::{
    AppCommand, BasesCommand, Cli, Command, DailyCommand, DataviewCommand, LinksCommand,
    NoteCommand, PropsCommand, TagsCommand, TemplateCommand, VaultsCommand, read_content,
};
use commands::{Context, Execution};
use error::ObsxError;
use serde_json::json;
use std::io::{self, IsTerminal};
use std::process::ExitCode;

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            if matches!(
                error.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) {
                let _ = error.print();
                return ExitCode::SUCCESS;
            }
            let json_requested = std::env::args().any(|arg| arg == "--json");
            if json_requested {
                let error = ObsxError::new("USAGE_ERROR", error.to_string(), 400, 2);
                println!("{}", error.as_json());
            } else {
                let _ = error.print();
            }
            return ExitCode::from(2);
        }
    };
    let json_output = cli.json;
    let version_output = matches!(&cli.command, Command::Version);
    let update_output = matches!(&cli.command, Command::Update { .. });
    let context = Context {
        mode: cli.mode,
        vault_selector: cli.vault.as_ref(),
        backup: cli.backup,
        expected_sha256: cli.expected_sha256.as_deref(),
    };
    match execute(&context, cli.command) {
        Ok(execution) => {
            if json_output {
                let envelope = json!({
                    "ok": true,
                    "schemaVersion": 1,
                    "command": execution.command,
                    "data": execution.data,
                    "route": execution.route,
                    "warnings": execution.warnings,
                });
                println!("{envelope}");
            } else {
                if version_output {
                    let color =
                        io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
                    println!("{}", branding::render(color));
                } else if update_output {
                    println!("{}", update::render_human(&execution.data));
                } else if let Ok(text) = serde_json::to_string_pretty(&execution.data) {
                    println!("{text}");
                }
                for warning in execution.warnings {
                    eprintln!("warning: {warning}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            if json_output {
                println!("{}", error.as_json());
            } else {
                eprintln!("{} [{}]: {}", error.code, error.http_status, error.message);
                if let Some(details) = error.details {
                    eprintln!("{details}");
                }
            }
            ExitCode::from(error.exit_code)
        }
    }
}

fn execute(context: &Context<'_>, command: Command) -> error::Result<Execution> {
    match command {
        Command::Vaults {
            command: VaultsCommand::List,
        } => {
            let vaults = vault::discover()?;
            let data = vaults
                .iter()
                .map(|vault| json!({"id": vault.id, "name": vault.name, "path": vault.path, "exists": vault.path.is_dir()}))
                .collect::<Vec<_>>();
            Ok(Execution::new(
                "vaults.list",
                json!({"vaults": data, "count": data.len()}),
            ))
        }
        Command::Vaults {
            command: VaultsCommand::Info,
        } => {
            let vault = context.vault()?;
            let notes = vault::list_notes(&vault)?;
            Ok(Execution::new(
                "vaults.info",
                json!({"id": vault.id, "name": vault.name, "path": vault.path, "notes": notes.len()}),
            ))
        }
        Command::App {
            command: AppCommand::Status,
        } => Ok(Execution::new("app.status", json!(app::status()?))),
        Command::Note { command } => match command {
            NoteCommand::Read { note } => commands::notes::read(context, &note),
            NoteCommand::Create { note, content } => {
                let content = read_content(&content)?;
                commands::notes::create(context, &note, &content)
            }
            NoteCommand::Append {
                note,
                content,
                inline,
            } => {
                let content = read_content(&content)?;
                commands::notes::append(context, &note, &content, inline)
            }
            NoteCommand::Edit {
                note,
                find,
                replace,
                all,
            } => {
                let find = read_content(&find)?;
                let replace = read_content(&replace)?;
                commands::notes::edit(context, &note, &find, &replace, all)
            }
            NoteCommand::Delete { note, yes } => commands::notes::delete(context, &note, yes),
        },
        Command::Search {
            query,
            tag,
            path,
            limit,
            case,
        } => commands::search::run(
            context,
            &query,
            tag.as_deref(),
            path.as_deref(),
            limit,
            case,
        ),
        Command::Links { command } => match command {
            LinksCommand::List { note } => commands::links::list(context, note.as_deref()),
            LinksCommand::Backlinks { note } => commands::links::backlinks(context, &note),
        },
        Command::Props { command } => match command {
            PropsCommand::Get { note, name } => {
                commands::props::get(context, &note, name.as_deref())
            }
            PropsCommand::Set { note, name, value } => {
                commands::props::set(context, &note, &name, &value)
            }
            PropsCommand::Remove { note, name, yes } => {
                commands::props::remove(context, &note, &name, yes)
            }
        },
        Command::Tags { command } => match command {
            TagsCommand::List => commands::tags::list(context),
            TagsCommand::Rename {
                old,
                new,
                dry_run,
                yes,
            } => commands::tags::rename(context, &old, &new, dry_run, yes),
        },
        Command::Daily { command } => match command {
            DailyCommand::Today => commands::daily::today(context),
            DailyCommand::Open { date } => commands::daily::open_date(context, &date),
        },
        Command::Template { command } => match command {
            TemplateCommand::List => commands::templates::list(context),
            TemplateCommand::Apply {
                template,
                note,
                title,
                yes,
            } => commands::templates::apply(context, &template, &note, title.as_deref(), yes),
        },
        Command::Rename {
            note,
            to,
            dry_run,
            yes,
        } => commands::rename::run(context, &note, &to, dry_run, yes),
        Command::Bases {
            command: BasesCommand::Query { file, view, limit },
        } => commands::bases::query(context, &file, view.as_deref(), limit),
        Command::Dataview {
            command: DataviewCommand::Query { dql },
        } => commands::dataview::query(context, &dql),
        Command::Watch { debounce_ms } => commands::watch::run(context, debounce_ms),
        Command::Version => Ok(Execution::new(
            "version",
            json!({
                "name": "obsx",
                "version": branding::VERSION,
                "repository": branding::REPOSITORY,
            }),
        )),
        Command::Update { check } => update::run(check),
    }
}
