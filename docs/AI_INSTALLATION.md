# obsx installation guide for AI agents

Use this document when a user asks an AI agent to install or configure `obsx`. It is written for Windows x64 and autonomous or semi-autonomous tools.

## Non-negotiable rules

1. **Ask before installing software or changing user environment variables.** Silent installation requires an explicit request for silent installation.
2. Download only from `https://github.com/Sagenza/obsx/releases/latest` or build the checked-out source. Never use an unofficial mirror.
3. Verify the setup executable against the release's `SHA256SUMS.txt` before running it.
4. Never disable antivirus, SmartScreen, PowerShell execution policy, or other operating-system protections.
5. Never edit vault notes directly to work around a missing `obsx` binary.
6. Do not invent a vault path. Discover vaults with `obsx --json vaults list` or ask the user to choose one.
7. Use `--json` for all automation. Preserve `obsx` safety checks and routing.

## 1. Check for an existing installation

```powershell
obsx --version
```

If this succeeds, do not reinstall unless the user requested an upgrade. An older terminal may have a stale `PATH`; after installation, also test the exact binary:

```powershell
& "$env:LOCALAPPDATA\Programs\obsx\obsx.exe" --version
```

## 2. Download and verify the latest Windows release

The following PowerShell downloads the Inno Setup installer and verifies its SHA-256 hash. It does **not** start the installer.

```powershell
$ErrorActionPreference = 'Stop'
$repo = 'Sagenza/obsx'
$headers = @{ 'User-Agent' = 'obsx-ai-installer' }
$release = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases/latest" -Headers $headers
$setup = $release.assets | Where-Object name -eq 'obsx-windows-x86_64-setup.exe' | Select-Object -First 1
$sums = $release.assets | Where-Object name -eq 'SHA256SUMS.txt' | Select-Object -First 1
if (-not $setup -or -not $sums) { throw 'The latest release has no Windows setup or checksum asset.' }

$downloadDir = Join-Path $env:TEMP 'obsx-install'
New-Item -ItemType Directory -Path $downloadDir -Force | Out-Null
$setupPath = Join-Path $downloadDir $setup.name
Invoke-WebRequest -Uri $setup.browser_download_url -Headers $headers -OutFile $setupPath
$sumText = (Invoke-WebRequest -Uri $sums.browser_download_url -Headers $headers).Content
$sumLine = $sumText -split "\r?\n" | Where-Object { $_ -match 'obsx-windows-x86_64-setup\.exe$' } | Select-Object -First 1
if (-not $sumLine) { throw 'The setup checksum is missing from SHA256SUMS.txt.' }
$expected = ($sumLine -split '\s+')[0].ToLowerInvariant()
$actual = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actual -ne $expected) { throw "SHA-256 mismatch. Do not run $setupPath" }
Write-Host "Verified obsx setup: $setupPath"
```

Stable direct-download URLs are also available:

```text
https://github.com/Sagenza/obsx/releases/latest/download/obsx-windows-x86_64-setup.exe
https://github.com/Sagenza/obsx/releases/latest/download/SHA256SUMS.txt
```

The direct URL is convenient, but it does not replace checksum verification.

## 3. Install

For normal interactive installation, with the user's permission:

```powershell
Start-Process -FilePath "$env:TEMP\obsx-install\obsx-windows-x86_64-setup.exe" -Wait
```

Only when the user explicitly requests unattended installation:

```powershell
Start-Process -FilePath "$env:TEMP\obsx-install\obsx-windows-x86_64-setup.exe" `
  -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/TASKS=envPath' -Wait
```

The installer is per-user and requires no administrator rights. It installs to `%LOCALAPPDATA%\Programs\obsx`, adds that exact directory to the user's `PATH` once, and removes its own `PATH` entry on uninstall.

Open a new terminal after installation so it inherits the updated `PATH`.

## 4. Update from GitHub Releases

Only update when the user requested an upgrade. The built-in updater downloads the official Windows installer, checks its expected size and GitHub SHA-256 digest, and runs the per-user installer after the current command exits.

```powershell
obsx --json update --check
obsx --json update
```

`--check` is read-only and never downloads or installs anything. `update` installs the latest stable release and requires no administrator rights for the standard per-user installation. Public repositories need no token; for private-repository testing, use `GH_TOKEN` or `OBSX_GITHUB_TOKEN`.

## 5. Verify and discover vaults

```powershell
obsx version
obsx --json vaults list
obsx --json app status
```

Choose a vault explicitly. Replace the placeholder only with a user-selected path:

```powershell
obsx --json --vault "C:\path\to\user-selected-vault" vaults info
```

To set a default vault, ask for permission before changing `OBSX_VAULT`:

```powershell
[Environment]::SetEnvironmentVariable('OBSX_VAULT', 'C:\path\to\user-selected-vault', 'User')
```

For APP-mode writes, Obsidian **1.12.7+** must be running and **Settings → General → Command line interface** must be enabled. `obsx` does not launch Obsidian implicitly.

## 6. Safe agent usage

Always use JSON and exact vault-relative note paths:

```powershell
obsx --json --vault "C:\path\to\vault" note read "Projects/example.md"
```

For mutations:

1. Read the note and preserve `data.sha256`.
2. Pass that value as `--expected-sha256`.
3. Consider `--backup` for overwriting operations.
4. Require `--dry-run` before bulk renames or tag renames.
5. Treat `CONFLICT`, HTTP-equivalent `409`, or exit code `9` as a signal to re-read and recompute — never retry blindly.
6. Require explicit user confirmation before destructive operations.

Example:

```powershell
obsx --json --vault "C:\path\to\vault" --expected-sha256 "<sha256-from-read>" --backup `
  note append "Projects/example.md" --content "New line"
```

## Portable alternative

Download `obsx-windows-x86_64.zip`, verify it against `SHA256SUMS.txt`, and extract it to a user-writable directory. The ZIP contains `obsx.exe` and the legacy `install.cmd` / `install.ps1` script installer. The Inno Setup installer is preferred for normal Windows installation.

## Build from source

Use this path for development or when no suitable release asset exists:

```powershell
git clone https://github.com/Sagenza/obsx.git
cd obsx
cargo install --path . --locked
obsx --version
```

Requires Rust 1.85 or newer. Do not install Rust automatically without the user's permission.

## Uninstall

Use **Windows Settings → Apps → Installed apps → obsx → Uninstall**, or run `unins000.exe` from `%LOCALAPPDATA%\Programs\obsx`. Do not remove the entire user `PATH` value during cleanup; the official uninstaller removes only its own entry.
