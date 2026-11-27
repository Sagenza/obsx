use crate::cli::Mode;
use crate::error::{ObsxError, Result};
use crate::vault::Vault;
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::Duration;
use wait_timeout::ChildExt;

const APP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WriteRoute {
    App,
    Headless,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    pub running: bool,
    pub cli_available: bool,
    pub cli_path: Option<PathBuf>,
    pub version: Option<String>,
    pub active_vault: Option<Value>,
}

pub fn status() -> Result<AppStatus> {
    let running = process_running()?;
    let cli_path = find_cli()?;
    let version = if running && cli_path.is_some() {
        run_process_str(cli_path.as_deref().unwrap(), &["version"], None)
            .ok()
            .and_then(|output| output_string(&output, "version").ok())
    } else {
        None
    };
    let active_vault = if running && cli_path.is_some() {
        run_process_str(cli_path.as_deref().unwrap(), &["vault"], None)
            .ok()
            .and_then(|output| output_string(&output, "vault").ok())
            .map(|raw| parse_active_vault(&raw))
    } else {
        None
    };
    Ok(AppStatus {
        running,
        cli_available: cli_path.is_some(),
        cli_path,
        version,
        active_vault,
    })
}

pub fn write_route(mode: Mode, batch: bool) -> Result<WriteRoute> {
    decide_write_route(mode, process_running()?, batch)
}

pub fn decide_write_route(mode: Mode, running: bool, batch: bool) -> Result<WriteRoute> {
    if batch && (running || mode == Mode::App) {
        return Err(ObsxError::new(
            "BATCH_REQUIRES_HEADLESS",
            "Batch mutations require Obsidian to be closed; use --dry-run to inspect the plan",
            412,
            5,
        ));
    }
    match (mode, running) {
        (Mode::Headless, true) => Err(ObsxError::app_required(
            "Obsidian is running; a direct headless mutation is refused to protect dirty buffers",
        )),
        (Mode::App, false) => Err(ObsxError::app_unavailable(
            "--mode app requires a running Obsidian; obsx will not launch it implicitly",
        )),
        (Mode::Auto, true) | (Mode::App, true) => Ok(WriteRoute::App),
        (Mode::Auto, false) | (Mode::Headless, false) => Ok(WriteRoute::Headless),
    }
}

pub fn run_official(vault: &Vault, args: &[String]) -> Result<String> {
    let cli = find_cli()?.ok_or_else(|| {
        ObsxError::app_unavailable(
            "Official Obsidian CLI was not found in PATH; enable it in Obsidian Settings → General",
        )
    })?;
    let output = run_process(&cli, args, Some(&vault.path))?;
    output_string(&output, "official CLI")
}

fn output_string(output: &Output, operation: &str) -> Result<String> {
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        return Err(ObsxError::app_unavailable(format!(
            "Obsidian {operation} failed with {}: {}",
            output.status,
            if stderr.is_empty() { &stdout } else { &stderr }
        )));
    }
    Ok(stdout)
}

fn run_process(program: &Path, args: &[String], cwd: Option<&Path>) -> Result<Output> {
    run_process_str(
        program,
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
        cwd,
    )
}

fn run_process_str(program: &Path, args: &[&str], cwd: Option<&Path>) -> Result<Output> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let mut child = command
        .spawn()
        .map_err(|e| ObsxError::io("Cannot start", program, e))?;
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let stdout_thread = thread::spawn(move || {
        let mut buffer = Vec::new();
        stdout.read_to_end(&mut buffer).map(|_| buffer)
    });
    let stderr_thread = thread::spawn(move || {
        let mut buffer = Vec::new();
        stderr.read_to_end(&mut buffer).map(|_| buffer)
    });
    let status = child.wait_timeout(APP_TIMEOUT).map_err(|e| {
        ObsxError::new(
            "APP_WAIT_ERROR",
            format!("Cannot wait for Obsidian CLI: {e}"),
            503,
            6,
        )
    })?;
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ObsxError::new(
            "APP_TIMEOUT",
            format!("Obsidian CLI exceeded {} seconds", APP_TIMEOUT.as_secs()),
            504,
            6,
        ));
    }
    let stdout = stdout_thread
        .join()
        .map_err(|_| ObsxError::app_unavailable("Cannot collect Obsidian CLI stdout"))?;
    let stderr = stderr_thread
        .join()
        .map_err(|_| ObsxError::app_unavailable("Cannot collect Obsidian CLI stderr"))?;
    Ok(Output {
        status: status.expect("checked above"),
        stdout: stdout.map_err(|e| ObsxError::io("Cannot read output from", program, e))?,
        stderr: stderr.map_err(|e| ObsxError::io("Cannot read errors from", program, e))?,
    })
}

fn find_cli() -> Result<Option<PathBuf>> {
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("where.exe", &["obsidian"])
    } else {
        ("which", &["obsidian"])
    };
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| ObsxError::io("Cannot inspect PATH for", Path::new(program), e))?;
    let found = if output.status.success() {
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(PathBuf::from)
    } else {
        None
    };
    if found.is_some() {
        return Ok(found);
    }
    #[cfg(target_os = "windows")]
    {
        // The desktop client can outlive a user PATH update. Find the registered
        // terminal redirector beside the running executable without restarting Kimi.
        let output = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                "Get-Process -Name Obsidian -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Path",
            ])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| ObsxError::io("Cannot locate", Path::new("Obsidian.com"), e))?;
        if output.status.success() {
            if let Some(executable) = String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(PathBuf::from)
            {
                let cli = executable.with_file_name("Obsidian.com");
                if cli.is_file() {
                    return Ok(Some(cli));
                }
            }
        }
    }
    Ok(None)
}

fn process_running() -> Result<bool> {
    #[cfg(target_os = "windows")]
    {
        let output = Command::new("tasklist.exe")
            .args(["/FI", "IMAGENAME eq Obsidian.exe", "/FO", "CSV", "/NH"])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| {
                ObsxError::io(
                    "Cannot inspect processes with",
                    Path::new("tasklist.exe"),
                    e,
                )
            })?;
        if !output.status.success() {
            return Err(ObsxError::app_unavailable(
                "tasklist could not inspect Obsidian",
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(text.lines().any(|line| {
            line.split(',')
                .next()
                .map(|v| v.trim_matches('"'))
                .is_some_and(|name| name.eq_ignore_ascii_case("Obsidian.exe"))
        }))
    }
    #[cfg(not(target_os = "windows"))]
    {
        for name in ["Obsidian", "obsidian"] {
            let output = Command::new("pgrep")
                .args(["-x", name])
                .stdin(Stdio::null())
                .output()
                .map_err(|e| {
                    ObsxError::io("Cannot inspect processes with", Path::new("pgrep"), e)
                })?;
            if output.status.success() {
                return Ok(true);
            }
            if output.status.code() != Some(1) {
                return Err(ObsxError::app_unavailable(
                    "pgrep could not inspect Obsidian",
                ));
            }
        }
        Ok(false)
    }
}

fn parse_active_vault(raw: &str) -> Value {
    let mut name = None;
    let mut path = None;
    for line in raw.lines() {
        let mut fields = line.trim().splitn(2, char::is_whitespace);
        let key = fields.next().unwrap_or_default();
        let value = fields
            .next()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        match key {
            "name" => name = value.map(str::to_string),
            "path" => path = value.map(str::to_string),
            _ => {}
        }
    }
    json!({"name": name, "path": path, "raw": raw})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_never_falls_back_silently() {
        assert_eq!(
            decide_write_route(Mode::Auto, false, false).unwrap(),
            WriteRoute::Headless
        );
        assert_eq!(
            decide_write_route(Mode::Auto, true, false).unwrap(),
            WriteRoute::App
        );
        assert!(decide_write_route(Mode::Headless, true, false).is_err());
        assert!(decide_write_route(Mode::App, false, false).is_err());
        assert!(decide_write_route(Mode::Auto, true, true).is_err());
        assert!(decide_write_route(Mode::App, false, true).is_err());
    }

    #[test]
    fn parses_tab_separated_active_vault() {
        let vault = parse_active_vault("name\tapp-vault\npath\tE:\\Vaults\\app-vault\nfiles\t2\n");
        assert_eq!(vault["name"], "app-vault");
        assert_eq!(vault["path"], "E:\\Vaults\\app-vault");
    }
}
