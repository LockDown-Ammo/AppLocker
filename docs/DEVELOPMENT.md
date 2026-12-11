# Development guide

## Prerequisites

- Windows 11 (x64) and an administrator account for installing/testing
- [Rust](https://rustup.rs) with the MSVC toolchain and Visual Studio Build Tools ("Desktop development with C++");
  `rust-toolchain.toml` pins the channel and components
- Python 3.10+ (GUI; the app itself needs only the standard library, build tools are in `gui/requirements-build.txt`)
- Optional: [Inno Setup 6](https://jrsoftware.org/isinfo.php) (installer), `pip install git-cliff` (changelog)

## Everyday commands

```powershell
.\scripts\test.ps1            # exactly what CI checks
.\scripts\test.ps1 -Fix       # auto-format + safe clippy fixes, then check
.\scripts\build.ps1           # release binaries + GUI bundle + installer
.\scripts\build.ps1 -Package  # + portable zip and SHA256SUMS in .\dist
.\scripts\build.ps1 -Diag     # release build WITH the debug log (troubleshooting)
cargo build                   # debug build
```

CI runs these same scripts, so "works on my machine" and "works in CI" mean the same thing.
`Cargo.lock` is committed and every command uses `--locked`: dependency changes are explicit.

## Debug vs release

Debug builds (and `--features diag`) log paths, command lines and PIDs to `%LOCALAPPDATA%\AppLocker\applocker-debug.log` and
accept `--dev` on the elevator. Release builds do neither. Never add logging that is not wrapped in `dlog!`, and wrap
technical detail in user-facing messages with `detail()`.

## Testing safely

Locking the wrong program is annoying; locking the wrong _system_ program can be worse. The denylist blocks the obvious ones.

1. Make a throw-away target: `copy C:\Windows\System32\charmap.exe C:\Temp\victim.exe`.
2. Use a debug build from `target\debug` with the elevator flag `--dev` (it skips the Program Files requirement
   and is **not secure**: that folder is user-writable) and `APPLOCKER_DIR=<that folder>` for the GUI.
3. Lock `victim.exe`, launch it, unlock, close it, confirm the IFEO entry returns:
   `reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\victim.exe"`.
4. For installer/service behaviour use a spare machine or a Windows Sandbox/VM when you can.

Automated tests cover the pure logic (`crates/applocker-core/tests`, `gui/tests`). The system behaviour (service, IFEO, UAC)
is checked by hand; the test list is in [RELEASING.md](RELEASING.md#pre-release-checklist).

## Recovery

If something goes wrong and a program will not start:

```powershell
# elevated PowerShell
& "C:\Program Files\AppLocker\AppLockerElevator.exe" remove-all    # needs the master password
.\scripts\ifeo.ps1 -Action List                                      # shows every IFEO Debugger entry
.\scripts\ifeo.ps1 -Action Remove -Name brave.exe                    # removes one (admin only, no AppLocker password)
```

Manual: `regedit` > `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\<app>.exe`, delete the
`Debugger` value (also under `WOW6432Node`). Stop the service with `sc stop AppLockerBroker` (it re-locks first).

## Adding things

- **New crate:** add it to `[workspace] members`, use `version.workspace = true`, and wire it into `scripts/build.ps1` if it ships.
- **New elevator command:** validate input, fail closed, ask the master password if it can weaken protection, add a README row.
- **New protocol message:** document it in `docs/ARCHITECTURE.md`, validate length/charset in the broker, add a negative test.
