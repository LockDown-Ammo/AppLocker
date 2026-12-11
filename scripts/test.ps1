<#
 .SYNOPSIS
  Runs the same checks as CI: format, lint, tests, build checks and GUI tests.
 .EXAMPLE
  .\scripts\test.ps1            # check everything (what CI does)
  .\scripts\test.ps1 -Fix       # auto-format and apply safe clippy fixes first
  .\scripts\test.ps1 -SkipGui   # Rust only
#>
[CmdletBinding()]
param([switch]$Fix, [switch]$SkipGui)
. "$PSScriptRoot\_common.ps1"

Push-Location $script:Root
try {
    if ($Fix) {
        Invoke-Native 'cargo fmt (apply)' { cargo fmt --all }
        Invoke-Native 'cargo clippy --fix' { cargo clippy --workspace --all-targets --locked --fix --allow-dirty --allow-staged }
    }
    Invoke-Native 'cargo fmt --check'  { cargo fmt --all -- --check }
    Invoke-Native 'cargo clippy'       { cargo clippy --workspace --all-targets --locked -- -D warnings }
    Invoke-Native 'cargo test'         { cargo test --workspace --locked }
    Invoke-Native 'cargo check (release + diag feature)' {
        cargo check --workspace --release --locked --features $script:DiagFeatures
    }

    if (-not $SkipGui) {
        Invoke-Native 'GUI byte-compile' { python -m compileall -q gui/applocker_gui gui/run_gui.py }
        Push-Location (Join-Path $script:Root 'gui')
        try {
            Invoke-Native 'GUI unit tests' { python -m unittest discover -s tests -t . -v }
        } finally { Pop-Location }
    }
    Write-Host "`nAll checks passed." -ForegroundColor Green
} finally { Pop-Location }
