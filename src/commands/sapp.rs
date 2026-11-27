//! Синхронизация чекбоксов Obsidian с задачами SingularityApp.
//!
//! Поведение повторяет плагин obsidian-sapp один в один: тот же разбор строк,
//! тот же журнал и тот же API, так что прогоны через obsx и через плагин
//! взаимозаменяемы и не плодят дублей.
//!
//! Маршрутизация следует общему роутеру obsx: при запущенном Obsidian прогон
//! делегируется плагину через официальный CLI (`command id=obsidian-sapp:…`),
//! при закрытом — выполняется нативно, с теми же безопасными записями fsops.

use crate::app::{self, WriteRoute, run_official};
use crate::commands::{Context, Execution};
use crate::error::{ObsxError, Result};
use crate::fsops::{self, WriteOptions};
use crate::vault::{self, Vault};
use chrono::{Local, NaiveDate, TimeZone, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const API_BASE: &str = "https://api.singularity-app.com/v2";
const PAGE_SIZE: usize = 200;
const MAX_PAGES: usize = 50;
const RETRY_ATTEMPTS: u32 = 3;
const EXTERNAL_PREFIX: &str = "obsidian:";
const START_HOUR: u32 = 9;

const PRIORITY_HIGH: i64 = 0;
const PRIORITY_NORMAL: i64 = 1;
const PRIORITY_LOW: i64 = 2;

const CHECKED_DONE: i64 = 1;
const CHECKED_CANCELLED: i64 = 2;

const DEFAULT_TOKEN_PATH: &str = "~/.singularity-token";
const DEFAULT_OPT_IN_TAG: &str = "sapp";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SappOp {
    Sync,
    Push,
    Pull,
}

impl SappOp {
    fn name(self) -> &'static str {
        match self {
            SappOp::Sync => "sapp.sync",
            SappOp::Push => "sapp.push",
            SappOp::Pull => "sapp.pull",
        }
    }
}

pub fn run(context: &Context, op: SappOp, dry_run: bool) -> Result<Execution> {
    let status = app::status()?;
    if status.running && context.mode != crate::cli::Mode::Headless {
        return delegate(context, op, dry_run);
    }
    if context.mode == crate::cli::Mode::App {
        return Err(ObsxError::app_required(
            "--mode app requires a running Obsidian; obsx will not launch it implicitly",
        ));
    }
    if status.running {
        return Err(ObsxError::invalid(
            "Obsidian is running; a direct headless sapp sync is refused to protect dirty buffers",
        ));
    }
    headless(context, op, dry_run)
}

/// Проброс команды в плагин через официальный CLI Obsidian.
fn delegate(context: &Context, op: SappOp, dry_run: bool) -> Result<Execution> {
    let vault = context.vault()?;
    let command_id = match (op, dry_run) {
        (SappOp::Sync, true) => "obsidian-sapp:sync-vault-dry",
        (SappOp::Sync, false) => "obsidian-sapp:sync-vault",
        (SappOp::Pull, false) => "obsidian-sapp:pull",
        (SappOp::Pull, true) => {
            return Err(ObsxError::unsupported(
                "The obsidian-sapp plugin has no dry-run pull command; close Obsidian and rerun headless",
            ));
        }
        (SappOp::Push, _) => {
            return Err(ObsxError::unsupported(
                "The obsidian-sapp plugin can only push the current note; close Obsidian and rerun headless for a full push",
            ));
        }
    };
    let args = vec!["command".to_string(), format!("id={command_id}")];
    let output = run_official(&vault, &args)?;
    let data = json!({
        "delegated": command_id,
        "dryRun": dry_run,
        "output": output,
        "detail": "Executed by the obsidian-sapp plugin inside the running Obsidian; its report appears as a Notice there",
    });
    Ok(Execution::routed(op.name(), data, WriteRoute::App))
}

// ---------------------------------------------------------------------------
// Настройки, журнал, токен
// ---------------------------------------------------------------------------

struct Settings {
    token_path: String,
    opt_in_tag: String,
    project_map: String,
    write_done_date: bool,
    complete_from_note: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JournalEntry {
    task_id: String,
    path: String,
    content_hash: String,
    updated_at: String,
    #[serde(default)]
    noted_done: bool,
}

fn data_path(vault: &Vault) -> PathBuf {
    vault
        .path
        .join(".obsidian")
        .join("plugins")
        .join("obsidian-sapp")
        .join("data.json")
}

fn load_data(vault: &Vault) -> Result<Value> {
    let path = data_path(vault);
    if !path.is_file() {
        return Err(ObsxError::not_found(format!(
            "obsidian-sapp is not installed in this vault (missing {})",
            path.display()
        )));
    }
    let text =
        std::fs::read_to_string(&path).map_err(|e| ObsxError::io("Cannot read", &path, e))?;
    serde_json::from_str(&text)
        .map_err(|e| ObsxError::invalid(format!("Cannot parse {}: {e}", path.display())))
}

fn settings_of(data: &Value) -> Settings {
    let s = &data["settings"];
    let str_or = |key: &str, default: &str| {
        s.get(key)
            .and_then(Value::as_str)
            .unwrap_or(default)
            .to_string()
    };
    let bool_or = |key: &str, default: bool| s.get(key).and_then(Value::as_bool).unwrap_or(default);
    Settings {
        token_path: str_or("tokenPath", DEFAULT_TOKEN_PATH),
        opt_in_tag: str_or("optInTag", DEFAULT_OPT_IN_TAG),
        project_map: str_or("projectMap", ""),
        write_done_date: bool_or("writeDoneDate", true),
        complete_from_note: bool_or("completeFromNote", true),
    }
}

fn journal_of(data: &Value) -> Result<(HashMap<String, JournalEntry>, Option<String>)> {
    let entries = match data.get("journal").and_then(|j| j.get("entries")) {
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|e| ObsxError::invalid(format!("Cannot parse sapp journal: {e}")))?,
        None => HashMap::new(),
    };
    let last_pull = data
        .get("journal")
        .and_then(|j| j.get("lastPull"))
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok((entries, last_pull))
}

fn save_journal(
    vault: &Vault,
    entries: &HashMap<String, JournalEntry>,
    last_pull: Option<&str>,
) -> Result<()> {
    let path = data_path(vault);
    let (text, fingerprint) = fsops::read(&path)?;
    let mut data: Value = serde_json::from_str(&text)
        .map_err(|e| ObsxError::invalid(format!("Cannot parse {}: {e}", path.display())))?;
    data["journal"] = json!({
        "entries": entries,
        "lastPull": last_pull,
    });
    let out = serde_json::to_string_pretty(&data)
        .map_err(|e| ObsxError::invalid(format!("Cannot serialize sapp data.json: {e}")))?;
    fsops::atomic_write(
        vault,
        &path,
        &out,
        WriteOptions {
            backup: true,
            expected_sha256: Some(&fingerprint.sha256),
            ..WriteOptions::default()
        },
    )?;
    Ok(())
}

fn expand_home(path: &str) -> PathBuf {
    if path == "~" || path.starts_with("~/") || path.starts_with("~\\") {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from);
        if let Some(home) = home {
            if path == "~" {
                return home;
            }
            return home.join(&path[2..]);
        }
    }
    PathBuf::from(path)
}

fn read_token(path: &str) -> Result<String> {
    let resolved = expand_home(path);
    let token = std::fs::read_to_string(&resolved).map_err(|_| {
        ObsxError::invalid(format!(
            "Токен не найден ({}). Создать: me.singularity-app.com → «Доступ по API», сохранить одной строкой в этот файл",
            resolved.display()
        ))
    })?;
    let token = token.trim().to_string();
    if token.is_empty() {
        return Err(ObsxError::invalid(format!(
            "Токен пуст ({})",
            resolved.display()
        )));
    }
    Ok(token)
}

// ---------------------------------------------------------------------------
// API-клиент
// ---------------------------------------------------------------------------

struct Client {
    agent: ureq::Agent,
    token: String,
    projects: Option<Vec<SapProject>>,
}

#[derive(Debug, Clone, Deserialize)]
struct SapProject {
    id: String,
    title: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SapTask {
    id: String,
    external_id: Option<String>,
    title: String,
    checked: i64,
}

impl Client {
    fn new(token: String) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        Self {
            agent,
            token,
            projects: None,
        }
    }

    fn request(&mut self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        let url = format!("{API_BASE}{path}");
        let mut last_error = String::new();
        for attempt in 0..RETRY_ATTEMPTS {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(600 * u64::from(attempt)));
            }
            let auth = format!("Bearer {}", self.token);
            let sent = match (method, body) {
                ("GET", _) => self.agent.get(&url).header("Authorization", &auth).call(),
                ("POST", payload) => self
                    .agent
                    .post(&url)
                    .header("Authorization", &auth)
                    .header("Content-Type", "application/json")
                    .send_json(payload.unwrap_or(&Value::Null)),
                ("PATCH", payload) => self
                    .agent
                    .patch(&url)
                    .header("Authorization", &auth)
                    .header("Content-Type", "application/json")
                    .send_json(payload.unwrap_or(&Value::Null)),
                (other, _) => {
                    return Err(ObsxError::invalid(format!("Unsupported method {other}")));
                }
            };
            match sent {
                Ok(mut response) => {
                    let status = response.status().as_u16();
                    let text = response.body_mut().read_to_string().unwrap_or_default();
                    if (200..300).contains(&status) {
                        return Ok(serde_json::from_str(&text).unwrap_or(Value::Null));
                    }
                    let snippet: String = text.chars().take(300).collect();
                    let message = format!("{method} {path} → {status}: {snippet}");
                    if status < 500 {
                        return Err(ObsxError::new("UPSTREAM_ERROR", message, 502, 7));
                    }
                    last_error = message;
                }
                Err(error) => {
                    last_error = format!("{method} {path}: {error}");
                }
            }
        }
        Err(ObsxError::new("UPSTREAM_ERROR", last_error, 502, 7))
    }

    fn list_projects(&mut self) -> Result<&[SapProject]> {
        if self.projects.is_none() {
            let response = self.request("GET", &format!("/project?maxCount={PAGE_SIZE}"), None)?;
            let projects = serde_json::from_value(
                response
                    .get("projects")
                    .cloned()
                    .unwrap_or_else(|| json!([])),
            )
            .map_err(|e| ObsxError::invalid(format!("Cannot parse project list: {e}")))?;
            self.projects = Some(projects);
        }
        Ok(self.projects.as_deref().unwrap_or(&[]))
    }

    fn find_project_id(&mut self, title: &str) -> Result<Option<String>> {
        let wanted = title.trim().to_lowercase();
        let projects = self.list_projects()?;
        Ok(projects
            .iter()
            .find(|p| p.title.trim().to_lowercase() == wanted)
            .map(|p| p.id.clone()))
    }

    fn create_task(&mut self, payload: &Value) -> Result<SapTask> {
        let response = self.request("POST", "/task", Some(payload))?;
        serde_json::from_value(response)
            .map_err(|e| ObsxError::invalid(format!("Cannot parse created task: {e}")))
    }

    fn update_task(&mut self, id: &str, payload: &Value) -> Result<()> {
        self.request("PATCH", &format!("/task/{id}"), Some(payload))?;
        Ok(())
    }

    fn complete_task(&mut self, id: &str) -> Result<()> {
        self.request("POST", &format!("/task/{id}/complete"), Some(&json!({})))?;
        Ok(())
    }

    /// Постраничная выдача с дедупликацией по id: повторяющаяся задача
    /// приходит по экземпляру на каждую дату с одним идентификатором
    fn list_tasks(&mut self, query: &[(&str, &str)]) -> Result<Vec<SapTask>> {
        let mut by_id: HashMap<String, SapTask> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for page in 0..MAX_PAGES {
            let mut params: Vec<String> = query
                .iter()
                .map(|(k, v)| format!("{k}={}", url_encode(v)))
                .collect();
            params.push(format!("maxCount={PAGE_SIZE}"));
            params.push(format!("offset={}", page * PAGE_SIZE));
            let path = format!("/task?{}", params.join("&"));
            let response = self.request("GET", &path, None)?;
            let tasks: Vec<SapTask> =
                serde_json::from_value(response.get("tasks").cloned().unwrap_or_else(|| json!([])))
                    .map_err(|e| ObsxError::invalid(format!("Cannot parse task list: {e}")))?;
            let count = tasks.len();
            for task in tasks {
                if !by_id.contains_key(&task.id) {
                    order.push(task.id.clone());
                }
                by_id.insert(task.id.clone(), task);
            }
            if count < PAGE_SIZE {
                break;
            }
        }
        Ok(order
            .into_iter()
            .filter_map(|id| by_id.remove(&id))
            .collect())
    }
}

fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Разбор строк заметок (зеркало tasks.ts плагина)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct VaultTask {
    local_id: Option<String>,
    path: String,
    line: usize,
    raw: String,
    title: String,
    done: bool,
    start: Option<String>,
    priority: i64,
}

fn checkbox_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(\s*(?:[-*+]|\d+[.)])\s+\[)(.)(\]\s*)(.*)$").unwrap())
}

fn id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"🆔\s*([A-Za-z0-9_-]+)").unwrap())
}

fn due_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"📅\s*(\d{4}-\d{2}-\d{2})").unwrap())
}

fn done_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s*✅\s*\d{4}-\d{2}-\d{2}").unwrap())
}

fn block_ref_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+\^[A-Za-z0-9-]+\s*$").unwrap())
}

fn other_fields_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[🛫⏳➕❌🔁]\s*\S+").unwrap())
}

fn priority_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[🔺⏫🔼🔽⏬]").unwrap())
}

fn whitespace_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").unwrap())
}

/// Граница справа обязательна, иначе #sapp совпадёт внутри #sapp-later.
/// JS-lookahead `(?![\w/-])` с флагом u — здесь проверка посимвольная.
fn has_tag(body: &str, tag: &str) -> bool {
    let name = tag.trim_start_matches('#');
    let needle = format!("#{name}");
    let mut offset = 0;
    while let Some(pos) = body[offset..].find(&needle) {
        let at = offset + pos;
        let before_ok = at == 0
            || body[..at]
                .chars()
                .next_back()
                .map(|c| c.is_whitespace())
                .unwrap_or(true);
        let after = &body[at + needle.len()..];
        let after_ok = after
            .chars()
            .next()
            .map(|c| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '/'))
            .unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
        offset = at + needle.len();
    }
    false
}

fn remove_tag(body: &str, tag: &str) -> String {
    let name = tag.trim_start_matches('#');
    let needle = format!("#{name}");
    let mut out = String::with_capacity(body.len());
    let mut offset = 0;
    while let Some(pos) = body[offset..].find(&needle) {
        let at = offset + pos;
        let before_ok = at == 0
            || body[..at]
                .chars()
                .next_back()
                .map(|c| c.is_whitespace())
                .unwrap_or(true);
        let after = &body[at + needle.len()..];
        let after_ok = after
            .chars()
            .next()
            .map(|c| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '/'))
            .unwrap_or(true);
        if before_ok && after_ok {
            out.push_str(&body[offset..at]);
            out.push(' ');
            offset = at + needle.len();
        } else {
            out.push_str(&body[offset..at + needle.len()]);
            offset = at + needle.len();
        }
    }
    out.push_str(&body[offset..]);
    out
}

fn read_priority(body: &str) -> i64 {
    if body.contains('🔺') || body.contains('⏫') {
        return PRIORITY_HIGH;
    }
    if body.contains('🔽') || body.contains('⏬') {
        return PRIORITY_LOW;
    }
    PRIORITY_NORMAL
}

/// Заголовок без служебных полей. Как в плагине: тег, приоритеты и прочие
/// поля Tasks снимаются все, 🆔/📅/✅/блочная ссылка — только первое вхождение.
fn strip_fields(body: &str, opt_in_tag: &str) -> String {
    let mut s = remove_tag(body, opt_in_tag);
    s = id_re().replace(&s, " ").into_owned();
    s = due_re().replace(&s, " ").into_owned();
    s = done_date_re().replace(&s, " ").into_owned();
    s = other_fields_re().replace_all(&s, " ").into_owned();
    s = priority_re().replace_all(&s, " ").into_owned();
    s = block_ref_re().replace(&s, " ").into_owned();
    whitespace_re().replace_all(&s, " ").trim().to_string()
}

fn parse_task_line(raw: &str, path: &str, line: usize, opt_in_tag: &str) -> Option<VaultTask> {
    let caps = checkbox_re().captures(raw)?;
    let state = caps.get(2)?.as_str();
    let body = caps.get(4)?.as_str();
    if !has_tag(body, opt_in_tag) {
        return None;
    }
    let title = strip_fields(body, opt_in_tag);
    if title.is_empty() {
        return None;
    }
    Some(VaultTask {
        local_id: id_re().captures(body).map(|c| c[1].to_string()),
        path: path.to_string(),
        line,
        raw: raw.to_string(),
        title,
        done: state != " ",
        start: due_re().captures(body).map(|c| c[1].to_string()),
        priority: read_priority(body),
    })
}

fn read_local_id(raw: &str) -> Option<String> {
    if !checkbox_re().is_match(raw) {
        return None;
    }
    id_re().captures(raw).map(|c| c[1].to_string())
}

/// Дописывает 🆔 в строку — перед блочной ссылкой, если она есть
fn with_local_id(raw: &str, local_id: &str) -> String {
    if id_re().is_match(raw) {
        return raw.to_string();
    }
    let field = format!(" 🆔 {local_id}");
    if let Some(found) = block_ref_re().find(raw) {
        let cut = raw.len() - found.as_str().len();
        return format!("{}{}{}", &raw[..cut], field, &raw[cut..]);
    }
    format!("{}{}", raw.trim_end(), field)
}

/// Переставляет состояние чекбокса и дату выполнения
fn with_mark(raw: &str, mark: &str, done_date: Option<&str>) -> String {
    let Some(caps) = checkbox_re().captures(raw) else {
        return raw.to_string();
    };
    let mut body = done_date_re()
        .replace(caps.get(4).unwrap().as_str(), "")
        .into_owned();
    if mark != " " {
        if let Some(date) = done_date {
            body = insert_done_date(&body, date);
        }
    }
    format!("{}{}{}{}", &caps[1], mark, &caps[3], body)
}

fn insert_done_date(body: &str, done_date: &str) -> String {
    let field = format!("✅ {done_date}");
    match id_re().find(body) {
        None => format!("{} {}", body.trim_end(), field),
        Some(found) => {
            let at = found.start();
            format!(
                "{} {} {}",
                body[..at].trim_end(),
                field,
                body[at..].trim_start()
            )
        }
    }
}

/// FNV-1a по кодовым единицам UTF-16 — как charCodeAt в JS
fn fnv1a(value: &str) -> String {
    let mut hash: u32 = 0x811c9dc5;
    for unit in value.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(0x01000193);
    }
    format!("{hash:08x}")
}

fn content_hash(task: &VaultTask, project_id: Option<&str>) -> String {
    let parts = [
        task.title.as_str(),
        task.start.as_deref().unwrap_or(""),
        &task.priority.to_string(),
        project_id.unwrap_or(""),
    ];
    fnv1a(&parts.join(" "))
}

fn new_local_id() -> String {
    use sha2::{Digest, Sha256};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seed = format!(
        "{nanos}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let digest = Sha256::digest(seed.as_bytes());
    digest[..4].iter().map(|b| format!("{b:02x}")).collect()
}

/// Дата задачи → ISO-8601 с явным часовым поясом; голую дату API отклоняет
fn start_to_iso(date: &str) -> Result<String> {
    let naive_date = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| ObsxError::invalid(format!("Ожидалась дата YYYY-MM-DD, получено «{date}»")))?;
    let naive = naive_date
        .and_hms_opt(START_HOUR, 0, 0)
        .ok_or_else(|| ObsxError::invalid(format!("Такой даты нет в календаре: «{date}»")))?;
    let local = Local
        .from_local_datetime(&naive)
        .single()
        .ok_or_else(|| ObsxError::invalid(format!("Такой даты нет в календаре: «{date}»")))?;
    Ok(local.format("%Y-%m-%dT%H:%M:%S%:z").to_string())
}

fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn now_iso() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

// ---------------------------------------------------------------------------
// Правила «папка → проект»
// ---------------------------------------------------------------------------

struct ProjectRule {
    prefix: String,
    project: String,
}

fn arrow_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s*(?:→|->)\s*").unwrap())
}

fn parse_project_map(source: &str) -> Vec<ProjectRule> {
    let mut rules = Vec::new();
    for line in source.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = arrow_re().split(trimmed).collect();
        if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
            continue;
        }
        rules.push(ProjectRule {
            prefix: parts[0].to_string(),
            project: parts[1].to_string(),
        });
    }
    rules.sort_by_key(|rule| std::cmp::Reverse(rule.prefix.len()));
    rules
}

/// Obsidian не индексирует dot-папки (.stversions и т.п.) — getMarkdownFiles
/// их не видит, значит и obsx при синке должен их пропускать
fn is_hidden(relative: &str) -> bool {
    relative
        .split(['/', '\\'])
        .any(|component| component.starts_with('.'))
}

fn project_for_path<'a>(path: &str, rules: &'a [ProjectRule]) -> Option<&'a str> {
    rules
        .iter()
        .find(|rule| path.starts_with(&rule.prefix))
        .map(|rule| rule.project.as_str())
}

// ---------------------------------------------------------------------------
// Отчёт
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    created: u64,
    updated: u64,
    closed: u64,
    reopened: u64,
    orphaned: Vec<String>,
    failed: Vec<String>,
    skipped: Vec<String>,
}

impl Report {
    fn merge(&mut self, other: Report) {
        self.created += other.created;
        self.updated += other.updated;
        self.closed += other.closed;
        self.reopened += other.reopened;
        self.orphaned.extend(other.orphaned);
        self.failed.extend(other.failed);
        self.skipped.extend(other.skipped);
    }
}

// ---------------------------------------------------------------------------
// Движок
// ---------------------------------------------------------------------------

enum EditResult {
    Changed,
    Unchanged,
    NotFound,
}

struct Engine {
    settings: Settings,
    entries: HashMap<String, JournalEntry>,
    last_pull: Option<String>,
    project_ids: HashMap<String, Option<String>>,
    external_index: Option<HashMap<String, String>>,
    backup: bool,
}

impl Engine {
    fn payload(task: &VaultTask, project_id: Option<&str>, local_id: Option<&str>) -> Value {
        let mut payload = json!({
            "title": task.title,
            "note": format!("Источник: Obsidian, заметка «{}»", task.path),
            "priority": task.priority,
        });
        if let Some(start) = &task.start {
            if let Ok(iso) = start_to_iso(start) {
                payload["start"] = json!(iso);
            }
        }
        if let Some(project) = project_id {
            payload["projectId"] = json!(project);
        }
        if let Some(id) = local_id {
            payload["externalId"] = json!(format!("{EXTERNAL_PREFIX}{id}"));
        }
        payload
    }

    fn remember(
        &mut self,
        local_id: &str,
        task_id: &str,
        path: &str,
        hash: String,
        noted_done: bool,
    ) {
        self.entries.insert(
            local_id.to_string(),
            JournalEntry {
                task_id: task_id.to_string(),
                path: path.to_string(),
                content_hash: hash,
                updated_at: now_iso(),
                noted_done,
            },
        );
    }

    fn resolve_project(
        &mut self,
        client: &mut Client,
        path: &str,
        rules: &[ProjectRule],
        report: &mut Report,
    ) -> Result<Option<String>> {
        let Some(title) = project_for_path(path, rules) else {
            return Ok(None);
        };
        if !self.project_ids.contains_key(title) {
            let id = client.find_project_id(title)?;
            if id.is_none() {
                report.skipped.push(format!(
                    "Проект «{title}» не найден — задачи уходят во входящие"
                ));
            }
            self.project_ids.insert(title.to_string(), id);
        }
        Ok(self.project_ids.get(title).cloned().flatten())
    }

    fn task_id_for(&mut self, client: &mut Client, local_id: &str) -> Result<Option<String>> {
        if let Some(entry) = self.entries.get(local_id) {
            return Ok(Some(entry.task_id.clone()));
        }
        // Журнала нет — связь ищется по externalId на стороне таск-менеджера.
        // Полная выдача тянется один раз за прогон и только при промахе
        if self.external_index.is_none() {
            let mut index = HashMap::new();
            for task in client.list_tasks(&[])? {
                if let Some(id) = local_id_of(&task) {
                    index.insert(id, task.id.clone());
                }
            }
            self.external_index = Some(index);
        }
        Ok(self
            .external_index
            .as_ref()
            .and_then(|index| index.get(local_id).cloned()))
    }

    /// Правка одной строки файла с verify-after-write через fsops
    fn edit_line<Locate, Transform>(
        &self,
        vault: &Vault,
        abs_path: &Path,
        locate: Locate,
        transform: Transform,
    ) -> Result<EditResult>
    where
        Locate: Fn(&[String]) -> Option<usize>,
        Transform: Fn(&str) -> String,
    {
        let (content, fingerprint) = fsops::read(abs_path)?;
        let mut lines: Vec<String> = content.split('\n').map(str::to_string).collect();
        let Some(index) = locate(&lines) else {
            return Ok(EditResult::NotFound);
        };
        let next = transform(&lines[index]);
        if next == lines[index] {
            return Ok(EditResult::Unchanged);
        }
        lines[index] = next;
        let out = lines.join("\n");
        // ensure_inside вызывается внутри atomic_write; путь всегда собран из Vault
        fsops::atomic_write(
            vault,
            abs_path,
            &out,
            WriteOptions {
                backup: self.backup,
                expected_sha256: Some(&fingerprint.sha256),
                ..WriteOptions::default()
            },
        )?;
        Ok(EditResult::Changed)
    }

    #[allow(clippy::too_many_arguments)]
    fn push_task(
        &mut self,
        client: &mut Client,
        vault: &Vault,
        abs_path: &Path,
        task: &VaultTask,
        rules: &[ProjectRule],
        dry_run: bool,
        report: &mut Report,
    ) -> Result<()> {
        let location = format!("{}:{}", task.path, task.line + 1);
        let project_id = self.resolve_project(client, &task.path, rules, report)?;
        let hash = content_hash(task, project_id.as_deref());

        let Some(local_id) = task.local_id.clone() else {
            // Выполненные чекбоксы без 🆔 не отправляются: иначе первый полный
            // прогон утащил бы в таск-менеджер всю историю закрытых дел
            if task.done {
                report
                    .skipped
                    .push(format!("{location} — уже выполнено, не отправляется"));
                return Ok(());
            }
            if dry_run {
                report.created += 1;
                return Ok(());
            }
            let local_id = new_local_id();
            // 🆔 пишется до создания задачи. При обратном порядке сбой записи
            // оставил бы задачу без якоря, и следующий прогон создал бы дубль
            let raw = task.raw.clone();
            let written = self.edit_line(
                vault,
                abs_path,
                move |lines| lines.iter().position(|line| *line == raw),
                |line| with_local_id(line, &local_id),
            )?;
            if !matches!(written, EditResult::Changed) {
                report
                    .failed
                    .push(format!("{location} — строка изменилась, 🆔 не проставлен"));
                return Ok(());
            }
            let created =
                client.create_task(&Self::payload(task, project_id.as_deref(), Some(&local_id)))?;
            self.remember(&local_id, &created.id, &task.path, hash, false);
            report.created += 1;
            return Ok(());
        };

        let Some(task_id) = self.task_id_for(client, &local_id)? else {
            // 🆔 в строке есть, а задачи нет: её удалили в таск-менеджере либо
            // журнал потерян и восстановить связь неоткуда. Заводим заново
            if dry_run {
                report.created += 1;
                return Ok(());
            }
            let created =
                client.create_task(&Self::payload(task, project_id.as_deref(), Some(&local_id)))?;
            self.remember(&local_id, &created.id, &task.path, hash, false);
            report.created += 1;
            return Ok(());
        };

        let entry_known = self.entries.contains_key(&local_id);
        let noted_done = self
            .entries
            .get(&local_id)
            .map(|e| e.noted_done)
            .unwrap_or(false);
        if self.settings.complete_from_note && task.done && !noted_done {
            if !dry_run {
                client.complete_task(&task_id)?;
            }
            report.closed += 1;
        }

        if entry_known {
            let entry = self.entries.get(&local_id).unwrap();
            if entry.content_hash == hash && entry.path == task.path {
                if entry.noted_done != task.done {
                    self.entries.get_mut(&local_id).unwrap().noted_done = task.done;
                }
                return Ok(());
            }
        }
        if dry_run {
            report.updated += 1;
            return Ok(());
        }
        client.update_task(&task_id, &Self::payload(task, project_id.as_deref(), None))?;
        self.remember(&local_id, &task_id, &task.path, hash, task.done);
        report.updated += 1;
        Ok(())
    }

    fn push(&mut self, client: &mut Client, vault: &Vault, dry_run: bool) -> Result<Report> {
        let mut report = Report::default();
        let rules = parse_project_map(&self.settings.project_map);
        let notes = vault::list_notes(vault)?;
        for abs_path in notes {
            let Ok(relative) = vault.relative(&abs_path) else {
                continue;
            };
            if is_hidden(&relative) {
                continue;
            }
            let Ok((content, _)) = fsops::read(&abs_path) else {
                continue;
            };
            for (index, raw) in content.split('\n').enumerate() {
                let Some(task) = parse_task_line(raw, &relative, index, &self.settings.opt_in_tag)
                else {
                    continue;
                };
                if let Err(error) = self.push_task(
                    client,
                    vault,
                    &abs_path,
                    &task,
                    &rules,
                    dry_run,
                    &mut report,
                ) {
                    report.failed.push(format!(
                        "{}:{} — {}",
                        task.path,
                        task.line + 1,
                        error.message
                    ));
                }
            }
        }
        Ok(report)
    }

    fn apply_state(
        &self,
        vault: &Vault,
        abs_path: &Path,
        local_id: &str,
        task: &SapTask,
        dry_run: bool,
        report: &mut Report,
    ) -> Result<()> {
        let mark = mark_for(task.checked);
        let done_date = if self.settings.write_done_date {
            Some(today())
        } else {
            None
        };
        let id = local_id.to_string();
        if dry_run {
            let (content, _) = fsops::read(abs_path)?;
            if let Some(raw) = content
                .split('\n')
                .find(|line| line_has_local_id(line, &id))
            {
                if with_mark(raw, mark, done_date.as_deref()) != raw {
                    count_state(report, mark);
                }
            }
            return Ok(());
        }
        let result = self.edit_line(
            vault,
            abs_path,
            move |lines| lines.iter().position(|line| line_has_local_id(line, &id)),
            |line| with_mark(line, mark, done_date.as_deref()),
        )?;
        match result {
            EditResult::NotFound => {
                report.orphaned.push(format!(
                    "{} — строка с 🆔 {local_id} исчезла",
                    vault.relative(abs_path).unwrap_or_default()
                ));
            }
            EditResult::Changed => count_state(report, mark),
            EditResult::Unchanged => {}
        }
        Ok(())
    }

    fn build_id_index(&self, vault: &Vault) -> Result<HashMap<String, PathBuf>> {
        let mut index = HashMap::new();
        for abs_path in vault::list_notes(vault)? {
            let Ok(relative) = vault.relative(&abs_path) else {
                continue;
            };
            if is_hidden(&relative) {
                continue;
            }
            let Ok((content, _)) = fsops::read(&abs_path) else {
                continue;
            };
            for raw in content.split('\n') {
                if let Some(local_id) = read_local_id(raw) {
                    index.insert(local_id, abs_path.clone());
                }
            }
        }
        Ok(index)
    }

    fn pull(&mut self, client: &mut Client, vault: &Vault, dry_run: bool) -> Result<Report> {
        let mut report = Report::default();
        let started_at = now_iso();
        let query: Vec<(&str, &str)> = match &self.last_pull {
            Some(since) => vec![("modifiedSince", since.as_str())],
            None => Vec::new(),
        };
        let tasks = client.list_tasks(&query)?;
        let mut index: Option<HashMap<String, PathBuf>> = None;
        for task in &tasks {
            let Some(local_id) = local_id_of(task) else {
                continue;
            };
            let mut file = self
                .entries
                .get(&local_id)
                .and_then(|entry| vault_file(vault, &entry.path));
            let has_id = match &file {
                Some(path) => fsops::read(path)
                    .map(|(content, _)| {
                        content
                            .split('\n')
                            .any(|line| line_has_local_id(line, &local_id))
                    })
                    .unwrap_or(false),
                None => false,
            };
            if !has_id {
                if index.is_none() {
                    index = Some(self.build_id_index(vault)?);
                }
                file = index.as_ref().and_then(|i| i.get(&local_id).cloned());
            }
            let Some(abs_path) = file else {
                report
                    .orphaned
                    .push(format!("{} — строка в заметке не найдена", task.title));
                continue;
            };
            if let Err(error) =
                self.apply_state(vault, &abs_path, &local_id, task, dry_run, &mut report)
            {
                report.failed.push(format!(
                    "{} — {}",
                    vault.relative(&abs_path).unwrap_or_default(),
                    error.message
                ));
            }
        }
        if !dry_run {
            self.last_pull = Some(started_at);
        }
        Ok(report)
    }

    fn find_orphans(&self, vault: &Vault) -> Result<Vec<String>> {
        let index = self.build_id_index(vault)?;
        Ok(self
            .entries
            .iter()
            .filter(|(local_id, _)| !index.contains_key(*local_id))
            .map(|(local_id, entry)| {
                format!("{} → задача {} ({local_id})", entry.path, entry.task_id)
            })
            .collect())
    }
}

fn line_has_local_id(raw: &str, local_id: &str) -> bool {
    if !checkbox_re().is_match(raw) {
        return false;
    }
    id_re()
        .captures(raw)
        .map(|c| &c[1] == local_id)
        .unwrap_or(false)
}

fn local_id_of(task: &SapTask) -> Option<String> {
    let external = task.external_id.as_deref()?;
    external.strip_prefix(EXTERNAL_PREFIX).map(str::to_string)
}

fn mark_for(checked: i64) -> &'static str {
    match checked {
        CHECKED_DONE => "x",
        CHECKED_CANCELLED => "-",
        _ => " ",
    }
}

fn count_state(report: &mut Report, mark: &str) {
    if mark == " " {
        report.reopened += 1;
    } else {
        report.closed += 1;
    }
}

/// Путь заметки из журнала → абсолютный путь внутри Vault
fn vault_file(vault: &Vault, relative: &str) -> Option<PathBuf> {
    let relative = vault::normalize_relative(relative).ok()?;
    let path = vault.path.join(relative);
    if path.is_file() { Some(path) } else { None }
}

// ---------------------------------------------------------------------------
// Headless-прогон
// ---------------------------------------------------------------------------

fn headless(context: &Context, op: SappOp, dry_run: bool) -> Result<Execution> {
    let vault = context.vault()?;
    let data = load_data(&vault)?;
    let settings = settings_of(&data);
    let (entries, last_pull) = journal_of(&data)?;
    let token = read_token(&settings.token_path)?;
    let mut client = Client::new(token);
    let mut engine = Engine {
        backup: context.backup,
        settings,
        entries,
        last_pull,
        project_ids: HashMap::new(),
        external_index: None,
    };

    let mut report = Report::default();
    if matches!(op, SappOp::Sync | SappOp::Push) {
        report.merge(engine.push(&mut client, &vault, dry_run)?);
    }
    if matches!(op, SappOp::Sync | SappOp::Pull) {
        report.merge(engine.pull(&mut client, &vault, dry_run)?);
    }
    if matches!(op, SappOp::Sync) {
        report.orphaned.extend(engine.find_orphans(&vault)?);
    }
    if !dry_run {
        save_journal(&vault, &engine.entries, engine.last_pull.as_deref())?;
    }

    let data = json!({
        "dryRun": dry_run,
        "vault": vault.name,
        "report": report,
    });
    Ok(Execution::routed(op.name(), data, WriteRoute::Headless))
}

// ---------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_checkbox_task() {
        let task = parse_task_line(
            "- [ ] Подобрать паузу для armtek 📅 2026-08-20 ⏫ #sapp 🆔 a1b2c3d4",
            "Projects/x.md",
            3,
            "sapp",
        )
        .expect("task");
        assert_eq!(task.title, "Подобрать паузу для armtek");
        assert_eq!(task.start.as_deref(), Some("2026-08-20"));
        assert_eq!(task.priority, PRIORITY_HIGH);
        assert_eq!(task.local_id.as_deref(), Some("a1b2c3d4"));
        assert!(!task.done);
        assert_eq!(task.line, 3);
    }

    #[test]
    fn skips_lines_without_opt_in() {
        assert!(parse_task_line("- [ ] Просто чекбокс", "a.md", 0, "sapp").is_none());
        assert!(parse_task_line("- [ ] Тег #sapp-later не считается", "a.md", 0, "sapp").is_none());
        assert!(parse_task_line("обычная строка #sapp", "a.md", 0, "sapp").is_none());
        assert!(parse_task_line("- [ ] #sapp", "a.md", 0, "sapp").is_none());
    }

    #[test]
    fn done_states() {
        let open = parse_task_line("- [ ] дело #sapp", "a.md", 0, "sapp").unwrap();
        let done = parse_task_line("- [x] дело #sapp", "a.md", 0, "sapp").unwrap();
        let cancelled = parse_task_line("- [-] дело #sapp", "a.md", 0, "sapp").unwrap();
        assert!(!open.done);
        assert!(done.done);
        assert!(cancelled.done);
    }

    #[test]
    fn with_local_id_before_block_ref() {
        let out = with_local_id("- [ ] дело #sapp ^block1", "abcd1234");
        assert_eq!(out, "- [ ] дело #sapp 🆔 abcd1234 ^block1");
        let plain = with_local_id("- [ ] дело #sapp", "abcd1234");
        assert_eq!(plain, "- [ ] дело #sapp 🆔 abcd1234");
    }

    #[test]
    fn with_mark_inserts_done_date_before_id() {
        let out = with_mark(
            "- [ ] дело 📅 2026-08-20 #sapp 🆔 a1b2c3d4",
            "x",
            Some("2026-08-21"),
        );
        assert_eq!(
            out,
            "- [x] дело 📅 2026-08-20 #sapp ✅ 2026-08-21 🆔 a1b2c3d4"
        );
        let again = with_mark(&out, "x", Some("2026-08-21"));
        assert_eq!(again, out);
    }

    #[test]
    fn with_mark_reopen_strips_done_date() {
        let out = with_mark(
            "- [x] дело #sapp ✅ 2026-08-21 🆔 a1b2c3d4",
            " ",
            Some("2026-08-22"),
        );
        assert_eq!(out, "- [ ] дело #sapp 🆔 a1b2c3d4");
    }

    #[test]
    fn fnv1a_matches_js_char_codes() {
        // FNV-1a по UTF-16 code units; вектор посчитан по формуле плагина
        assert_eq!(fnv1a(""), "811c9dc5");
        assert_eq!(fnv1a("a"), "e40c292c");
        assert_eq!(fnv1a("test"), "afd071e5");
    }

    #[test]
    fn content_hash_joins_with_spaces() {
        let task = VaultTask {
            local_id: None,
            path: "a.md".into(),
            line: 0,
            raw: String::new(),
            title: "дело".into(),
            done: false,
            start: Some("2026-12-01".into()),
            priority: PRIORITY_NORMAL,
        };
        assert_eq!(
            content_hash(&task, Some("P-1")),
            fnv1a("дело 2026-12-01 1 P-1")
        );
    }

    #[test]
    fn project_map_longest_prefix() {
        let rules = parse_project_map("Areas/ → Общее\nAreas/Учёба/ → Учёба\n# комментарий\n");
        assert_eq!(project_for_path("Areas/Учёба/x.md", &rules), Some("Учёба"));
        assert_eq!(project_for_path("Areas/Другое/x.md", &rules), Some("Общее"));
        assert_eq!(project_for_path("Inbox/x.md", &rules), None);
    }

    #[test]
    fn iso_date_has_timezone() {
        let iso = start_to_iso("2026-12-01").unwrap();
        assert!(iso.starts_with("2026-12-01T09:00:00"), "{iso}");
        assert!(iso.ends_with(":00"), "{iso}");
        assert!(iso.contains('+') || iso.contains('-'), "{iso}");
    }
}
