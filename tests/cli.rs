use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_obsx")
}

fn fixture() -> TempDir {
    let temp = TempDir::new().unwrap();
    fs::create_dir(temp.path().join(".obsidian")).unwrap();
    temp
}

fn run(vault: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .args(["--json", "--mode", "headless", "--vault"])
        .arg(vault)
        .args(args)
        .output()
        .unwrap()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "invalid JSON: {error}; stdout={}; stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn ok(output: &Output) -> Value {
    let value = json(output);
    assert!(
        output.status.success(),
        "status={}; value={value}; stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(value["ok"], true);
    value
}

fn obsidian_running(vault: &Path) -> bool {
    ok(&run(vault, &["app", "status"]))["data"]["running"]
        .as_bool()
        .unwrap()
}

#[test]
fn rejects_path_traversal_without_touching_disk() {
    let temp = fixture();
    let output = run(temp.path(), &["note", "read", "../outside.md"]);
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(json(&output)["error"]["code"], "PATH_TRAVERSAL");
}

#[test]
fn headless_crud_queries_and_conflicts() {
    if obsidian_running(Path::new(".")) {
        // Avoid routing test writes into a real running application. Pure router tests cover this branch.
        return;
    }
    let temp = fixture();
    let vault = temp.path();
    fs::write(
        vault.join(".obsidian/templates.json"),
        r#"{"folder":"Templates","dateFormat":"YYYY-MM-DD","timeFormat":"HH:mm"}"#,
    )
    .unwrap();
    fs::create_dir(vault.join("Templates")).unwrap();
    fs::write(
        vault.join("Templates/Meeting.md"),
        "# {{title}}\n{{date}} {{time}}\n",
    )
    .unwrap();

    ok(&run(
        vault,
        &[
            "note",
            "create",
            "Projects/B.md",
            "--content",
            "---\nstatus: active\n---\nold text\n",
        ],
    ));
    let created = ok(&run(
        vault,
        &[
            "note",
            "create",
            "Projects/A.md",
            "--content",
            "---\nstatus: active\npriority: 2\ntags: [project]\n---\nBody [[B]] #old\n",
        ],
    ));
    let hash = created["data"]["write"]["after"]["sha256"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(created["data"]["write"]["verified"], true);

    ok(&run(
        vault,
        &[
            "--expected-sha256",
            &hash,
            "note",
            "append",
            "Projects/A.md",
            "--content",
            "next",
        ],
    ));
    let read = ok(&run(vault, &["note", "read", "Projects/A.md"]));
    assert!(
        read["data"]["content"]
            .as_str()
            .unwrap()
            .contains("Body [[B]] #old\nnext")
    );

    ok(&run(
        vault,
        &[
            "note",
            "edit",
            "Projects/B.md",
            "--find",
            "old",
            "--replace",
            "new",
        ],
    ));
    assert!(
        ok(&run(vault, &["note", "read", "Projects/B.md"]))["data"]["content"]
            .as_str()
            .unwrap()
            .contains("new text")
    );

    ok(&run(
        vault,
        &["props", "set", "Projects/A.md", "priority", "3"],
    ));
    assert_eq!(
        ok(&run(vault, &["props", "get", "Projects/A.md", "priority"]))["data"]["value"],
        3
    );
    assert_eq!(
        ok(&run(vault, &["props", "get", "Projects/A.md", "status"]))["data"]["value"],
        "active"
    );

    let search = ok(&run(vault, &["search", "Body", "--tag", "project"]));
    assert_eq!(search["data"]["matches"].as_array().unwrap().len(), 1);
    let backlinks = ok(&run(vault, &["links", "backlinks", "Projects/B.md"]));
    assert_eq!(backlinks["data"]["count"], 1);
    assert_eq!(backlinks["data"]["backlinks"][0]["source"], "Projects/A.md");

    let daily = ok(&run(vault, &["daily", "open", "2026-11-26"]));
    assert_eq!(daily["data"]["created"], true);
    assert!(vault.join("2026-11-26.md").is_file());

    let template = ok(&run(
        vault,
        &[
            "template",
            "apply",
            "Meeting",
            "Projects/Meeting.md",
            "--title",
            "Weekly",
        ],
    ));
    assert_eq!(template["data"]["write"]["verified"], true);
    assert!(
        fs::read_to_string(vault.join("Projects/Meeting.md"))
            .unwrap()
            .contains("# Weekly\n2026-")
    );

    let dql = ok(&run(
        vault,
        &[
            "dataview",
            "query",
            "TABLE status, priority FROM \"Projects\" WHERE status = active SORT priority DESC LIMIT 20",
        ],
    ));
    assert!(dql["data"]["returned"].as_u64().unwrap() >= 2);
    assert_eq!(dql["data"]["rows"][0]["status"], "active");

    fs::write(
        vault.join("Projects.base"),
        "filters:\n  and:\n    - status = active\nviews:\n  - type: table\n    name: Active\n    order:\n      - priority DESC\n    limit: 10\n",
    )
    .unwrap();
    let bases = ok(&run(
        vault,
        &["bases", "query", "Projects.base", "--view", "Active"],
    ));
    assert_eq!(bases["data"]["readOnly"], true);
    assert!(bases["data"]["totalMatched"].as_u64().unwrap() >= 2);

    let dry_run = ok(&run(
        vault,
        &[
            "rename",
            "Projects/B.md",
            "--to",
            "Projects/C.md",
            "--dry-run",
        ],
    ));
    assert_eq!(dry_run["data"]["dryRun"], true);
    assert!(vault.join("Projects/B.md").is_file());
    ok(&run(
        vault,
        &["rename", "Projects/B.md", "--to", "Projects/C.md", "--yes"],
    ));
    assert!(vault.join("Projects/C.md").is_file());
    assert!(
        fs::read_to_string(vault.join("Projects/A.md"))
            .unwrap()
            .contains("[[C]]")
    );

    let tags = ok(&run(vault, &["tags", "rename", "old", "new", "--dry-run"]));
    assert_eq!(tags["data"]["dryRun"], true);
    ok(&run(vault, &["tags", "rename", "old", "new", "--yes"]));
    assert!(
        fs::read_to_string(vault.join("Projects/A.md"))
            .unwrap()
            .contains("#new")
    );

    let stale = ok(&run(vault, &["note", "read", "Projects/A.md"]))["data"]["sha256"]
        .as_str()
        .unwrap()
        .to_string();
    fs::write(vault.join("Projects/A.md"), "external edit\n").unwrap();
    let conflict = run(
        vault,
        &[
            "--expected-sha256",
            &stale,
            "note",
            "append",
            "Projects/A.md",
            "--content",
            "blind",
        ],
    );
    assert_eq!(conflict.status.code(), Some(9));
    assert_eq!(json(&conflict)["error"]["code"], "CONFLICT");
    assert_eq!(
        fs::read_to_string(vault.join("Projects/A.md")).unwrap(),
        "external edit\n"
    );

    ok(&run(vault, &["note", "delete", "Projects/C.md", "--yes"]));
    assert!(!vault.join("Projects/C.md").exists());
    let trash = vault.join(".obsx/trash");
    assert!(fs::read_dir(trash).unwrap().count() == 1);
}

#[test]
fn json_usage_errors_have_stable_envelope() {
    let output = Command::new(binary())
        .args(["--json", "unknown"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(json(&output)["error"]["code"], "USAGE_ERROR");
}

#[test]
fn test_vault_fixture_is_local() {
    let temp = fixture();
    let path: PathBuf = temp.path().join(".obsidian");
    assert!(path.is_dir());
}

#[test]
fn help_and_version_succeed() {
    for argument in ["--help", "--version"] {
        let output = Command::new(binary()).arg(argument).output().unwrap();
        assert!(
            output.status.success(),
            "{argument} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!output.stdout.is_empty());
    }
}

#[test]
fn branded_version_supports_text_and_json() {
    let text = Command::new(binary()).arg("version").output().unwrap();
    assert!(text.status.success());
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("██████╗"));
    assert!(stdout.contains(&format!("obsx v{}", env!("CARGO_PKG_VERSION"))));

    let output = Command::new(binary())
        .args(["--json", "version"])
        .output()
        .unwrap();
    let value = ok(&output);
    assert_eq!(value["command"], "version");
    assert_eq!(value["data"]["version"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn update_help_does_not_touch_the_network() {
    let output = Command::new(binary())
        .args(["update", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("--check"));
}
