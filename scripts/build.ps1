<#
 .SYNOPSIS
  Builds AppLocker: Rust binaries, GUI bundle, installer and (optionally) release packages.
 .DESCRIPTION
  Used by developers AND by CI/release workflows, so a local build matches what is released.
  Requires: Rust (MSVC toolchain), Python 3.10+, Inno Setup 6 (for the installer).
 .PARAMETER Version      Override the version (default: [workspace.package] in Cargo.toml).
 .PARAMETER Diag         Release build WITH diagnostics (debug log). For troubleshooting only.
 .PARAMETER SkipGui      Skip the PyInstaller GUI bundle (and therefore the installer).
 .PARAMETER SkipInstaller Skip Inno Setup.
 .PARAMETER Package      Also create dist\ release assets: installer, portable zip, SHA256SUMS.txt.
 .EXAMPLE
  .\scripts\build.ps1                 # Rust + GUI + installer
  .\scripts\build.ps1 -Package        # + portable zip and checksums (what a release uploads)
  .\scripts\build.ps1 -SkipGui        # just the Rust binaries
#>
[CmdletBinding()]
param(
    [string]$Version,
    [switch]$Diag,
    [switch]$SkipGui,
    [switch]$SkipInstaller,
    [switch]$Package
)
. "$PSScriptRoot\_common.ps1"

if (-not $Version) { $Version = Get-WorkspaceVersion }
if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.-]+)?$') { throw "Version '$Version' is not valid SemVer" }
$Numeric = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"
$Dist = Join-Path $script:Root 'dist'
if ($Package) { $SkipInstaller = $false; $SkipGui = $false }
Write-Host "AppLocker $Version  (file version $Numeric)" -ForegroundColor Green

Push-Location $script:Root
try {
    # Rust build
    $features = @()
    if ($Diag) { $features = @('--features', $script:DiagFeatures) }
    Invoke-Native 'cargo build --release' { cargo build --release --workspace --locked @features }

    # GUI bundle
    if (-not $SkipGui) {
        Push-Location (Join-Path $script:Root 'gui')
        try {
            Invoke-Native 'pip install build tools' {
                python -m pip install --quiet --disable-pip-version-check -r requirements-build.txt
            }
            if (Test-Path 'dist')  { Remove-Item -Recurse -Force 'dist' }
            if (Test-Path 'build') { Remove-Item -Recurse -Force 'build' }
            Invoke-Native 'PyInstaller (GUI bundle)' {
                python -m PyInstaller --noconfirm --clean --onedir --windowed `
                    --name AppLockerGUI --paths . `
                    --specpath build --workpath build --distpath dist `
                    --exclude-module unittest --exclude-module pydoc --exclude-module doctest `
                    run_gui.py
            }
        } finally { Pop-Location }
    }

    # Installer
    if (-not $SkipInstaller -and -not $SkipGui) {
        $iscc = (Get-Command iscc -ErrorAction SilentlyContinue).Source
        if (-not $iscc) {
            foreach ($p in @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "${env:ProgramFiles}\Inno Setup 6\ISCC.exe")) {
                if (Test-Path $p) { $iscc = $p; break }
            }
        }
        if (-not $iscc -and $env:CI) {
            Invoke-Native 'choco install innosetup' { choco install innosetup -y --no-progress }
            $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
        }
        if ($iscc -and (Test-Path $iscc)) {
            Invoke-Native 'Inno Setup' {
                & $iscc "/DAppVersion=$Version" "/DAppVersionNumeric=$Numeric" (Join-Path $script:Root 'installer\AppLocker.iss')
            }
        } elseif ($Package) {
            throw 'Inno Setup (ISCC.exe) not found; install it from https://jrsoftware.org/isinfo.php'
        } else {
            Write-Warning 'Inno Setup not found: skipped the installer (binaries are in target\release).'
        }
    }

    # Release assets
    if ($Package) {
        $setup = Join-Path $Dist "AppLockerSetup-$Version-x64.exe"
        if (-not (Test-Path $setup)) { throw "Installer was not produced: $setup" }

        $stageRoot = Join-Path $Dist 'stage'
        $stage = Join-Path $stageRoot "AppLocker-$Version-x64"
        if (Test-Path $stageRoot) { Remove-Item -Recurse -Force $stageRoot }
        New-Item -ItemType Directory -Force $stage | Out-Null
        foreach ($exe in 'AppLockerGate.exe', 'AppLockerBroker.exe', 'AppLockerElevator.exe') {
            Copy-Item (Join-Path $script:Root "target\release\$exe") $stage
        }
        Copy-Item (Join-Path $script:Root 'gui\dist\AppLockerGUI') (Join-Path $stage 'gui') -Recurse
        foreach ($doc in 'LICENSE', 'README.md', 'CHANGELOG.md') {
            $p = Join-Path $script:Root $doc
            if (Test-Path $p) { Copy-Item $p $stage }
        }
        $zip = Join-Path $Dist "AppLocker-$Version-x64-portable.zip"
        Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -Force
        Remove-Item -Recurse -Force $stageRoot

        $sums = Get-ChildItem $Dist -File | Where-Object { $_.Name -ne 'SHA256SUMS.txt' } | Sort-Object Name | ForEach-Object {
            '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name
        }
        [IO.File]::WriteAllText((Join-Path $Dist 'SHA256SUMS.txt'), (($sums -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
        Write-Host "`nRelease assets in ${Dist}:" -ForegroundColor Green
        Get-ChildItem $Dist -File | ForEach-Object { '  {0}  ({1:N1} MB)' -f $_.Name, ($_.Length / 1MB) }
    }
} finally { Pop-Location }
