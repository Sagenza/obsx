[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$sandbox = Join-Path $root 'testdata\installer-sandbox'
$bin = Join-Path $sandbox 'bin'
$vault = Join-Path $root 'testdata\app-vault'
$userPathBefore = [Environment]::GetEnvironmentVariable('Path', 'User')
$userVaultBefore = [Environment]::GetEnvironmentVariable('OBSX_VAULT', 'User')

function Assert-True([bool]$Condition, [string]$Message) {
    if (-not $Condition) {
        throw $Message
    }
}

Remove-Item -LiteralPath $sandbox -Recurse -Force -ErrorAction SilentlyContinue
try {
    $first = (& (Join-Path $root 'install.ps1') -InstallDir $bin -PathScope Process -Vault $vault) | ConvertFrom-Json
    Assert-True $first.ok 'First install failed'
    Assert-True $first.pathAdded 'First install did not add PATH'
    Assert-True $first.vaultSet 'Vault was not set'
    Assert-True (Test-Path -LiteralPath (Join-Path $bin 'obsx.exe') -PathType Leaf) 'Binary was not copied'
    Assert-True ($env:OBSX_VAULT -eq ([IO.Path]::GetFullPath($vault))) 'Process OBSX_VAULT mismatch'

    $second = (& (Join-Path $root 'install.ps1') -InstallDir $bin -PathScope Process) | ConvertFrom-Json
    Assert-True (-not $second.pathAdded) 'Second install duplicated PATH'

    $removed = (& (Join-Path $root 'install.ps1') -Uninstall -InstallDir $bin -PathScope Process) | ConvertFrom-Json
    Assert-True $removed.pathChanged 'Uninstall did not remove PATH entry'
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $bin 'obsx.exe'))) 'Uninstall left binary'

    $wrapped = (& (Join-Path $root 'install.cmd') -InstallDir $bin -PathScope Process) | ConvertFrom-Json
    Assert-True $wrapped.ok 'install.cmd failed'
    Assert-True (Test-Path -LiteralPath (Join-Path $bin 'obsx.exe') -PathType Leaf) 'install.cmd did not copy binary'
    [void](& (Join-Path $root 'install.ps1') -Uninstall -InstallDir $bin -PathScope Process)

    [pscustomobject]@{
        ok = $true
        directInstall = $true
        idempotentPath = $true
        uninstall = $true
        cmdWrapper = $true
        userEnvironmentUnchanged = $true
    } | ConvertTo-Json -Compress
}
finally {
    if (Test-Path -LiteralPath (Join-Path $bin 'obsx.exe')) {
        [void](& (Join-Path $root 'install.ps1') -Uninstall -InstallDir $bin -PathScope Process)
    }
    Remove-Item -LiteralPath $sandbox -Recurse -Force -ErrorAction SilentlyContinue
    if ([Environment]::GetEnvironmentVariable('Path', 'User') -cne $userPathBefore) {
        throw 'Sandbox test changed the real user PATH'
    }
    if ([Environment]::GetEnvironmentVariable('OBSX_VAULT', 'User') -cne $userVaultBefore) {
        throw 'Sandbox test changed the real user OBSX_VAULT'
    }
}
