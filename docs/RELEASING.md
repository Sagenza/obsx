# Releases

## Release-please flow

The `Release Please` workflow runs after every push to `main` or `master`, including merged pull requests.

1. A normal feature or fix merge creates or updates a **release pull request**.
2. `release-please` calculates the next semantic version from Conventional Commits and updates `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md` in that PR.
3. Merging the release PR creates the version tag and GitHub Release automatically.
4. The Windows job then runs tests, builds the Rust binary and Inno Setup installer, packages the portable ZIP, calculates SHA-256 hashes, and attaches all assets to that release.

No package is published if tests or either package build fails. Earlier releases and their tags are never overwritten.

## Commit conventions

Use [Conventional Commits](https://www.conventionalcommits.org/) so release-please can determine the version:

- `fix: ...` — patch release;
- `feat: ...` — feature release;
- `feat!: ...` or a `BREAKING CHANGE:` footer — breaking change;
- `docs:`, `ci:`, `chore:`, and `refactor:` — maintenance; these normally do not require a release by themselves.

Do not bump versions manually for an ordinary change. Review the generated release PR, its version, and its changelog before merging it.

Configuration lives in `release-please-config.json`; the last released version is tracked in `.release-please-manifest.json`.

## Assets

| Asset | Purpose |
|---|---|
| `obsx-windows-x86_64-setup.exe` | Preferred per-user Inno Setup installer |
| `obsx-windows-x86_64.zip` | Portable binary and legacy script installer |
| `SHA256SUMS.txt` | SHA-256 hashes for both packages |
| `obsx-ai-install.md` | Installation and safety instructions for AI agents |

## Local installer build

Install Inno Setup 6, then run from the repository root after building the Rust release binary:

```powershell
cargo build --release --locked
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" `
  /DMyAppVersion=0.2.0 /DSourceDir=. installer/windows/obsx.iss
```

The setup executable appears under `dist/`. Test installation, upgrade, PATH idempotency, and uninstall in an isolated Windows account or VM before publishing manually.
