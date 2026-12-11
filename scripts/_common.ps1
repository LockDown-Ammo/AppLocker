# Shared helpers, dot-sourced by the other scripts:  . "$PSScriptRoot\_common.ps1"
$ErrorActionPreference = 'Stop'
$script:Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

function Invoke-Native {
    param([Parameter(Mandatory)][string]$What, [Parameter(Mandatory)][scriptblock]$Cmd)
    Write-Host "==> $What" -ForegroundColor Cyan
    $global:LASTEXITCODE = 0
    & $Cmd
    if ($LASTEXITCODE -ne 0) { throw "$What failed (exit code $LASTEXITCODE)" }
}

function Get-WorkspaceVersion {
    $inSection = $false
    foreach ($line in Get-Content (Join-Path $script:Root 'Cargo.toml')) {
        if ($line -match '^\s*\[workspace\.package\]') { $inSection = $true; continue }
        if ($inSection -and $line -match '^\s*\[') { break }
        if ($inSection -and $line -match '^\s*version\s*=\s*"([^"]+)"') { return $Matches[1] }
    }
    throw 'Could not read the [workspace.package] version from Cargo.toml'
}

$script:DiagFeatures = 'applocker-gate/diag,applocker-broker/diag,applocker-elevator/diag'
