# Security Policy

`obsx` is designed to modify personal knowledge bases safely. Please treat potential data-loss, path-escape, credential-disclosure, and unsafe-routing issues as security-sensitive.

## Supported versions

Security fixes are applied to the latest released version and the `main` branch. Older versions may not receive backports.

## Reporting a vulnerability

Please **do not open a public issue** for a suspected vulnerability.

Use GitHub's **Private vulnerability reporting** on the repository's Security tab when available. Otherwise, contact the repository owner through the contact options on [the owner's GitHub profile](https://github.com/k0te1ch) before sharing sensitive details.

Include:

- the affected version and operating system;
- a minimal reproduction using synthetic notes, never a real vault;
- the expected and actual behavior;
- the potential impact, especially data loss or access outside a vault;
- relevant JSON errors with paths, tokens, and note contents redacted.

You should receive an acknowledgement as soon as reasonably possible. Please allow time for investigation and a fix before public disclosure.

## Safety model

The core protections include exact vault-relative selectors, protected internal directories, symlink/traversal rejection, SHA-256 preconditions, atomic writes with read-back verification, rotating backups, and explicit APP/HEADLESS routing. Headless mode does not execute community-plugin JavaScript.

No tool can replace independent backups. Test destructive or bulk operations with `--dry-run` and keep a separate backup of important vaults.
