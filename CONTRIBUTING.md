# Contributing to obsx

Thank you for helping make Obsidian automation safer and more useful.

## Start here

1. Search existing issues before opening a new one.
2. For bugs, include your OS, Obsidian version, `obsx --version`, the command you ran, and the JSON error envelope.
3. Remove note contents, tokens, paths, and other private data before sharing logs.
4. For substantial changes, open an issue first so the design can be discussed.

## Development setup

Requires Rust **1.85 or newer**.

```bash
git clone https://github.com/Sagenza/obsx.git
cd obsx
cargo test --locked
```

Run the complete local quality gate before opening a pull request:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

On Windows, also run the installer tests when changing `install.ps1` or `install.cmd`:

```powershell
pwsh -File tests/installer.ps1
```

## Project principles

- **Never trade safety for convenience.** Do not silently fall back from the official Obsidian CLI to direct writes.
- **Preserve user data.** Mutations need path confinement, optimistic concurrency checks where applicable, atomic writes, and read-back verification.
- **Keep automation predictable.** Preserve the stable JSON envelope and documented exit codes.
- **Fail explicitly.** Unsupported Dataview, Bases, plugin, or JavaScript behavior must return a clear error instead of an approximation.
- **Keep the router in Rust.** Integrations should call `obsx`, not implement a second APP/HEADLESS router.

## Tests

Add or update tests for every behavior change. Useful areas include:

- path traversal, absolute paths, symlinks, and protected directories;
- external edits and `CONFLICT` responses;
- write verification and backup rotation;
- APP/HEADLESS routing decisions;
- Markdown links, tags, properties, and templates;
- malformed or unsupported query syntax.

Do not use a personal vault as a test fixture. Tests must use temporary or repository-local fixtures and must not require real credentials.

## Pull requests

- Keep each pull request focused on one logical change.
- Update documentation and `CHANGELOG.md` for user-visible changes.
- Follow `cargo fmt`; keep Clippy warning-free.
- Explain what you tested and call out platform-specific limitations.
- Do not commit credentials, vault contents, build artifacts, or local toolchains.

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
