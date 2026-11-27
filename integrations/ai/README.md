# AI integrations

`obsx` gives AI agents one stable, machine-readable interface to Obsidian vaults. Every integration should call `obsx` with `--json` and preserve its routing, path-confinement, concurrency, backup, and verification rules.

## Shared agent resources

- [`llms.txt`](../../llms.txt) — concise machine-oriented project and installation information.
- [AI installation guide](../../docs/AI_INSTALLATION.md) — verified Windows installation, vault discovery, and safe usage.
- [Security Policy](../../SECURITY.md) — reporting and the core safety model.

## Available adapters

- [Kimi](kimi/) — the `obsidian-headless` plugin adapter.

An adapter must stay thin. Do not reimplement APP/HEADLESS routing or bypass `obsx` with direct note writes.
