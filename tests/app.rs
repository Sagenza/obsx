use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(vault: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_obsx"))
        .args(["--json", "--mode", "app", "--vault"])
        .arg(vault)
        .args(args)
        .output()
        .unwrap()
}

fn ok(output: &Output) -> Value {
    let value: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "invalid JSON {error}: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    assert!(
        output.status.success(),
        "status={} value={value}",
        output.status
    );
    assert_eq!(value["ok"], true);
    value
}

#[test]
fn live_app_roundtrip_on_explicit_test_vault() {
    let Some(vault) = std::env::var_os("OBSX_APP_TEST_VAULT") else {
        return;
    };
    let vault = PathBuf::from(vault);
    assert!(vault.join(".obsidian").is_dir());
    let note = format!("OBSX-APP-{}.md", std::process::id());

    let created = ok(&run(
        &vault,
        &[
            "note",
            "create",
            &note,
            "--content",
            "---\nsource: obsx\n---\nAPP write",
        ],
    ));
    assert_eq!(created["route"], "app");
    assert_eq!(created["data"]["verified"], true);

    ok(&run(
        &vault,
        &["note", "append", &note, "--content", "\\nnext", "--inline"],
    ));
    ok(&run(
        &vault,
        &["note", "edit", &note, "--find", "next", "--replace", "done"],
    ));
    let read = ok(&run(&vault, &["note", "read", &note]));
    assert!(
        read["data"]["content"]
            .as_str()
            .unwrap()
            .contains("APP write\ndone")
    );

    ok(&run(&vault, &["props", "set", &note, "priority", "2"]));
    assert_eq!(
        ok(&run(&vault, &["props", "get", &note, "priority"]))["data"]["value"],
        2
    );
    ok(&run(
        &vault,
        &["props", "remove", &note, "priority", "--yes"],
    ));
    let missing = run(&vault, &["props", "get", &note, "priority"]);
    assert_eq!(missing.status.code(), Some(3));
    let missing: Value = serde_json::from_slice(&missing.stdout).unwrap();
    assert_eq!(missing["error"]["code"], "NOT_FOUND");

    fs::write(
        vault.join(".obsidian/templates.json"),
        r#"{"folder":"Templates","dateFormat":"YYYY-MM-DD","timeFormat":"HH:mm"}"#,
    )
    .unwrap();
    fs::create_dir_all(vault.join("Templates")).unwrap();
    fs::write(vault.join("Templates/App.md"), "# {{title}}\n{{date}}\n").unwrap();
    ok(&run(
        &vault,
        &[
            "template",
            "apply",
            "App",
            "Template APP.md",
            "--title",
            "Isolated",
        ],
    ));
    assert!(
        fs::read_to_string(vault.join("Template APP.md"))
            .unwrap()
            .contains("# Isolated")
    );

    ok(&run(&vault, &["daily", "open", "2030-01-02"]));
    assert!(vault.join("2030-01-02.md").is_file());

    for target in [&note, "Template APP.md", "2030-01-02.md"] {
        ok(&run(&vault, &["note", "delete", target, "--yes"]));
        assert!(!vault.join(target).exists());
    }
}
