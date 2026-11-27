<div align="center">

<img src="assets/obsx-logo.png" alt="obsx logo" width="144" />

### Your vault. Your rules. Any runtime.

**A safe, scriptable Obsidian CLI for humans and AI agents — with or without Electron.**

[Quick start](#quick-start) · [Features](#features) · [Safety](#safety-by-design) · [Documentation](README.ru.md) · [Contributing](CONTRIBUTING.md)

[![CI](https://github.com/Sagenza/obsx/actions/workflows/ci.yml/badge.svg)](https://github.com/Sagenza/obsx/actions/workflows/ci.yml)
[![Version](https://img.shields.io/github/v/release/Sagenza/obsx?display_name=tag&sort=semver&label=version&color=success)](https://github.com/Sagenza/obsx/releases/latest)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-orange?logo=rust)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Made for Obsidian](https://img.shields.io/badge/made%20for-Obsidian-7c3aed?logo=obsidian)](https://obsidian.md/)

**English** · [Русский](README.ru.md)

</div>

---

`obsx` is a single Rust binary for reading, searching, and safely modifying an Obsidian vault from a terminal, script, or AI agent. It uses the **official Obsidian CLI** when the app is running and a **conflict-safe headless engine** when it is closed — never a silent, unsafe fallback.

> [!NOTE]
> `obsx` is in early development. The safety model is deliberately strict, and unsupported operations fail explicitly. Keep an independent backup of important vaults.

<div align="center">
  <img src="assets/obsx-version.png" alt="Terminal running obsx version with the obsx ASCII logo" width="960" />
</div>

## Why obsx?

- **Works headlessly** — automate notes on a server, in CI, or from an agent without launching Electron.
- **Respects a running app** — routes individual writes through the official Obsidian CLI to protect unsaved buffers.
- **Built for machines and humans** — readable terminal output plus stable JSON envelopes and meaningful exit codes.
- **Protects concurrent edits** — SHA-256 preconditions, fingerprint re-checks, atomic writes, and read-back verification.
- **Understands your vault** — wikilinks, backlinks, properties, tags, daily notes, templates, Bases, and a safe Dataview subset.
- **One dependency-light binary** — no Node.js runtime, browser automation, or community-plugin JavaScript required for headless operations.

## Quick start

### Install on Windows — recommended

Download the latest [**Windows x64 installer**](https://github.com/Sagenza/obsx/releases/latest/download/obsx-windows-x86_64-setup.exe) and run it. The Inno Setup installer:

- requires no administrator rights;
- installs to `%LOCALAPPDATA%\Programs\obsx`;
- adds `obsx` to the current user's `PATH` without duplicating entries;
- supports upgrades and clean uninstall through Windows Settings.

Verify the download against [`SHA256SUMS.txt`](https://github.com/Sagenza/obsx/releases/latest/download/SHA256SUMS.txt), then open a new terminal:

```bash
obsx version
obsx --json vaults list
```

Select a vault explicitly, set `OBSX_VAULT`, or run from inside a vault:

```bash
obsx --json --vault "/path/to/Vault" vaults info
obsx --json --vault "/path/to/Vault" note read "Inbox/Welcome.md"
```

**AI agents and automated installers:** follow [docs/AI_INSTALLATION.md](docs/AI_INSTALLATION.md) or the machine-oriented [`llms.txt`](llms.txt). These include checksum verification, interactive and explicitly requested silent installation, vault discovery, and safety rules.

### Update from GitHub Releases

On Windows x64, `obsx` updates itself from the latest stable GitHub release. The installer is downloaded from this repository, its size and SHA-256 digest are verified, and the update finishes after the current command exits. No administrator rights are required for the standard per-user installation.

```bash
obsx update --check   # check only; never downloads or installs
obsx update           # download, verify, and update
obsx --json update --check
```

For private-repository testing, set `GH_TOKEN` or `OBSX_GITHUB_TOKEN`. Public releases need no token.

### Portable ZIP and script installer

The release also contains `obsx-windows-x86_64.zip` with the standalone binary and legacy installer. After extracting it, run from Command Prompt:

```bat
install.cmd
install.cmd -Vault "D:\Notes\My Vault"
install.cmd -Uninstall
```

The script installer also updates the user `PATH` without `setx` or administrator rights.

### Build from source

Requires [Rust 1.85+](https://www.rust-lang.org/tools/install).

```bash
git clone https://github.com/Sagenza/obsx.git
cd obsx
cargo install --path . --locked
obsx version
```

Releases use **release-please**: merges into `main` or `master` maintain a release PR, and merging that PR triggers the release and Windows packaging; see [docs/RELEASING.md](docs/RELEASING.md).

## A safe write in three steps

Read the note, keep its fingerprint, then make the change conditional on that exact version:

```bash
obsx --json --vault "/path/to/Vault" note read "Projects/obsx.md"

obsx --json --vault "/path/to/Vault" \
  --expected-sha256 "<sha256-from-read>" --backup \
  note append "Projects/obsx.md" --content "A new idea"
```

If another process changes the note first, `obsx` returns `CONFLICT` with HTTP-equivalent status `409` and exit code `9`. The old file is intentionally left untouched; read it again and retry with fresh context.

Use `--content -` to read multiline content from standard input.

## Features

| Capability | Commands | Notes |
|---|---|---|
| Notes | `note read/create/append/edit/delete` | Exact paths, safe writes, trash-based deletion |
| Search | `search` | Full-text search with path, tag, case, and limit filters |
| Knowledge graph | `links list`, `links backlinks` | Wikilinks without executing plugins |
| Metadata | `props get/set/remove`, `tags list/rename` | Typed YAML properties and real Markdown tags |
| Daily workflow | `daily today/open`, `template list/apply` | Reads Obsidian core-plugin configuration |
| Bulk refactor | `rename`, `tags rename` | Link-aware plans, mandatory backups, `--dry-run` |
| Queries | `bases query`, `dataview query` | Explicitly supported read-only subsets |
| Events | `watch` | Debounced JSONL create/modify/remove/access events |
| Self-update | `update`, `update --check` | Stable GitHub Releases with SHA-256 verification |
| Branding | `version` | ASCII logo, package version, and project link |
| Integration | `--json`, exit codes | Stable automation contract for scripts and agents |

## One router, two safe paths

```mermaid
flowchart LR
    A[Human · Script · AI agent] --> B[obsx]
    B --> C{Obsidian running?}
    C -->|Yes| D[Official Obsidian CLI]
    C -->|No| E[Rust headless engine]
    D --> F[(Your vault)]
    E --> F
```

| Operation | `auto` | `app` | `headless` |
|---|---|---|---|
| Obsidian closed, single write | Headless | Error — never launches the app implicitly | Headless |
| Obsidian running, single write | Official CLI | Official CLI | Error — protects dirty buffers |
| Bulk mutation while Obsidian runs | Error | Error | Error |
| Read-only operation | Direct read | Direct read | Direct read |

APP mode requires **Obsidian 1.12.7+** with **Settings → General → Command line interface** enabled. Calls are bounded by a 15-second timeout and verified by reading the file afterwards.

## Safety by design

- **Vault confinement:** absolute selectors, `..`, symlink escapes, and protected directories such as `.obsidian`, `.obsx`, and `.trash` are rejected.
- **Optimistic concurrency:** fingerprints include size, nanosecond mtime, and SHA-256; `--expected-sha256` binds a write to the version you read.
- **Atomic verified writes:** temporary file in the destination directory, `sync_all`, fingerprint re-check, rename, and read-back verification.
- **Recoverable mutations:** `--backup` keeps up to ten rotating copies per note; bulk renames always enable backups.
- **Safe deletion:** headless deletion moves notes to `.obsx/trash`; APP mode uses Obsidian's trash behavior.
- **No silent downgrade:** when the required route is unavailable or unsafe, the command stops with a structured error.

## Command tour

<details>
<summary><strong>Explore the command surface</strong></summary>

```text
obsx app status
obsx vaults list
obsx vaults info

obsx note read note.md
obsx note create note.md --content "Hello"
obsx note append note.md --content "More context"
obsx note edit note.md --find "old" --replace "new" --all
obsx note delete note.md --yes

obsx search "query" --tag project --path Projects --limit 100
obsx links list [note.md]
obsx links backlinks note.md

obsx props get note.md [name]
obsx props set note.md status active
obsx props remove note.md status --yes
obsx tags list
obsx tags rename old new --dry-run

obsx daily today
obsx daily open YYYY-MM-DD
obsx template list
obsx template apply Template note.md --title Title --yes

obsx rename old.md --to new.md --dry-run
obsx bases query file.base --view Name --limit 100
obsx dataview query "TABLE status FROM \"Projects\" WHERE status = active LIMIT 20"
obsx watch --debounce-ms 250

obsx version
obsx update --check
obsx update
```

Run `obsx <command> --help` for complete, version-specific options.

</details>

## Machine-readable output

Every command supports `--json`:

```json
{
  "ok": true,
  "schemaVersion": 1,
  "command": "note.read",
  "data": {},
  "route": null,
  "warnings": []
}
```

Errors use the same predictable envelope:

```json
{
  "ok": false,
  "schemaVersion": 1,
  "error": {
    "code": "CONFLICT",
    "message": "The note changed after it was read",
    "httpStatus": 409,
    "details": {}
  }
}
```

| Exit | Meaning |
|---:|---|
| 0 | Success |
| 2 | Argument parsing error |
| 3 | Object not found |
| 4 | Invalid or unsafe input |
| 5 | Obsidian state does not permit the operation |
| 6 | Official CLI unavailable, failed, or timed out |
| 7 | I/O or verification failure |
| 9 | Optimistic concurrency conflict |
| 10 | Unsupported construct |

## Plugin boundaries

Headless mode does **not** execute community-plugin JavaScript.

- **Dataview:** read-only `TABLE` / `LIST`, `FROM`, simple `WHERE` with `AND`, `SORT`, and `LIMIT`.
- **Bases:** read-only YAML subset with `and` / `or` / `not` groups, string comparisons, `file.hasTag()`, the first `order`, and a view `limit`.
- **Templates:** core `{{date}}`, `{{time}}`, and `{{title}}` variables, including common Moment-style formats.

Unknown or unsupported constructs produce warnings or explicit errors — never pretend to be full Dataview, Bases, or Templater.

## AI integrations

`obsx` provides one stable JSON interface for scripts and AI agents. Start with [`llms.txt`](llms.txt), the [AI installation guide](docs/AI_INSTALLATION.md), and the shared [AI integration contract](integrations/ai/README.md). Adapters stay thin and never bypass `obsx` safety checks or implement a second router.

### Kimi

The `obsidian-headless` adapter lives under [`integrations/ai/kimi/obsidian-headless`](integrations/ai/kimi/obsidian-headless). Its [integration notes](integrations/ai/kimi/README.md) cover installation, vault selection, and safe agent behavior.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for fixtures, safety invariants, and pull-request guidelines.

## Roadmap

- [x] Safe APP/HEADLESS routing and structured JSON
- [x] Notes, search, links, metadata, daily notes, and templates
- [x] Link-aware rename, Bases subset, Dataview subset, and watch mode
- [x] Windows installation and release packaging
- [ ] Additional installation options and release platforms
- [ ] Broader real-vault compatibility fixtures
- [ ] Carefully expanded query support without unsafe evaluation

Ideas and feedback are welcome through [GitHub Issues](https://github.com/Sagenza/obsx/issues).

## Star history

<div align="center">
  <a href="https://star-history.com/#Sagenza/obsx&Date">
    <img src="https://api.star-history.com/svg?repos=Sagenza/obsx&type=Date" alt="obsx star history chart" />
  </a>
</div>

## Contributors

<div align="center">
  <a href="https://github.com/Sagenza/obsx/graphs/contributors">
    <img src="https://contrib.rocks/image?repo=Sagenza/obsx" alt="obsx contributors" />
  </a>
</div>

## Contributing

Bug reports, thoughtful feature proposals, documentation improvements, and well-tested code are all welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md), and please follow the [Code of Conduct](CODE_OF_CONDUCT.md) and [Security Policy](SECURITY.md).

If `obsx` makes your vault easier to automate, **a star helps others discover the project**.

## License

Released under the [MIT License](LICENSE).

`obsx` is an independent project and is not affiliated with or endorsed by Obsidian.
