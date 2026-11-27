[CmdletBinding()]
param(
    [string]$InstallDir = $(if ($env:LOCALAPPDATA) { Join-Path $env:LOCALAPPDATA 'Programs\obsx' } else { Join-Path $HOME '.local\bin' }),
    [string]$Vault,
    [string]$Source,
    [ValidateSet('User', 'Process')]
    [string]$PathScope = 'User',
    [switch]$NoPath,
    [switch]$Uninstall
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$scriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$installDir = [IO.Path]::GetFullPath($InstallDir)
$target = Join-Path $installDir 'obsx.exe'

function Test-PathEntry {
    param([string]$PathValue, [string]$Entry)
    $wanted = $Entry.Trim().TrimEnd('\', '/')
    foreach ($item in ($PathValue -split ';')) {
        if ($item.Trim().TrimEnd('\', '/') -ieq $wanted) {
            return $true
        }
    }
    return $false
}

function Add-PathEntry {
    param([string]$Scope)
    $current = [Environment]::GetEnvironmentVariable('Path', $Scope)
    if (Test-PathEntry -PathValue $current -Entry $installDir) {
        return $false
    }
    $updated = if ([string]::IsNullOrWhiteSpace($current)) {
        $installDir
    } else {
        $current.TrimEnd(';') + ';' + $installDir
    }
    # .NET preserves the full value, unlike setx with its historical length limit.
    [Environment]::SetEnvironmentVariable('Path', $updated, $Scope)
    $verified = [Environment]::GetEnvironmentVariable('Path', $Scope)
    if (-not (Test-PathEntry -PathValue $verified -Entry $installDir)) {
        throw "PATH read-back failed for scope $Scope"
    }
    return $true
}

function Remove-PathEntry {
    param([string]$Scope)
    $current = [Environment]::GetEnvironmentVariable('Path', $Scope)
    if ([string]::IsNullOrWhiteSpace($current)) {
        return $false
    }
    $kept = @($current -split ';' | Where-Object {
        -not [string]::IsNullOrWhiteSpace($_) -and $_.Trim().TrimEnd('\', '/') -ine $installDir.Trim().TrimEnd('\', '/')
    })
    if ($kept.Count -eq @($current -split ';' | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }).Count) {
        return $false
    }
    [Environment]::SetEnvironmentVariable('Path', ($kept -join ';'), $Scope)
    if (Test-PathEntry -PathValue ([Environment]::GetEnvironmentVariable('Path', $Scope)) -Entry $installDir) {
        throw "PATH removal read-back failed for scope $Scope"
    }
    return $true
}

function Resolve-SourceBinary {
    if ($Source) {
        if (-not (Test-Path -LiteralPath $Source -PathType Leaf)) {
            throw "Source binary not found: $Source"
        }
        return (Resolve-Path -LiteralPath $Source).Path
    }
    $candidates = @(
        (Join-Path $scriptRoot 'obsx.exe'),
        (Join-Path $scriptRoot 'target\release\obsx.exe'),
        (Join-Path (Split-Path -Parent $scriptRoot) 'target\release\obsx.exe')
    )
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    throw 'obsx.exe was not found. Put it next to install.ps1 or pass -Source.'
}

if ($Uninstall) {
    if (Test-Path -LiteralPath $target -PathType Leaf) {
        Remove-Item -LiteralPath $target -Force
    }
    Get-ChildItem -LiteralPath $installDir -Filter 'obsx.*.tmp.exe' -ErrorAction SilentlyContinue |
        Remove-Item -Force -ErrorAction SilentlyContinue
    if ((Test-Path -LiteralPath $installDir -PathType Container) -and
        -not (Get-ChildItem -LiteralPath $installDir -Force -ErrorAction SilentlyContinue)) {
        Remove-Item -LiteralPath $installDir -Force
    }
    $removed = $false
    if (-not $NoPath) {
        $removed = Remove-PathEntry -Scope $PathScope
        if ($PathScope -eq 'User') {
            [void](Remove-PathEntry -Scope 'Process')
        }
    }
    [pscustomobject]@{
        ok = $true
        action = 'uninstalled'
        installDir = $installDir
        pathScope = $PathScope
        pathChanged = $removed
    } | ConvertTo-Json -Compress
    exit 0
}

$sourcePath = Resolve-SourceBinary
New-Item -ItemType Directory -Path $installDir -Force | Out-Null
$temporary = Join-Path $installDir "obsx.$PID.tmp.exe"
Copy-Item -LiteralPath $sourcePath -Destination $temporary -Force
& $temporary --version | Out-Null
if ($LASTEXITCODE -ne 0) {
    Remove-Item -LiteralPath $temporary -Force -ErrorAction SilentlyContinue
    throw "Downloaded binary failed --version: $sourcePath"
}
Move-Item -LiteralPath $temporary -Destination $target -Force

$pathAdded = $false
if (-not $NoPath) {
    $pathAdded = Add-PathEntry -Scope $PathScope
    if ($PathScope -eq 'User') {
        [void](Add-PathEntry -Scope 'Process')
    }
}

$vaultSet = $false
if ($Vault) {
    $resolvedVault = [IO.Path]::GetFullPath($Vault)
    if (-not (Test-Path -LiteralPath (Join-Path $resolvedVault '.obsidian') -PathType Container)) {
        throw "Not an Obsidian vault (missing .obsidian): $resolvedVault"
    }
    [Environment]::SetEnvironmentVariable('OBSX_VAULT', $resolvedVault, $PathScope)
    if ($PathScope -eq 'User') {
        $env:OBSX_VAULT = $resolvedVault
    }
    $vaultSet = $true
}

$version = (& $target --version)
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($version)) {
    throw 'Installed binary failed verification'
}

[pscustomobject]@{
    ok = $true
    action = 'installed'
    binary = $target
    version = ($version | Select-Object -First 1)
    installDir = $installDir
    pathScope = $PathScope
    pathAdded = $pathAdded
    vaultSet = $vaultSet
    note = $(if ($PathScope -eq 'User') { 'Open a new terminal to inherit the updated user PATH.' } else { 'PATH was changed only in the installer process.' })
} | ConvertTo-Json -Compress
