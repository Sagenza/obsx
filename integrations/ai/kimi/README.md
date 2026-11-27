# Kimi integration

The [`obsidian-headless`](obsidian-headless/) plugin teaches Kimi to use the `obsx` binary for Obsidian operations.

The adapter deliberately contains no separate APP/HEADLESS router. It follows the same safe read → fingerprint → conditional write → verify cycle as every other integration.

Before vault operations:

1. Check `obsx --version`.
2. If installation is needed, ask for permission and follow the [AI installation guide](../../../docs/AI_INSTALLATION.md), including SHA-256 verification.
3. Run `obsx --json vaults list` and use a user-selected vault.
4. Always pass `--json` and preserve structured errors and exit codes.

The full agent contract is in [`obsidian-headless/skills/obsidian-headless/SKILL.md`](obsidian-headless/skills/obsidian-headless/SKILL.md).
