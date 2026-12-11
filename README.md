<div align="center">

# AppLocker

**Password-protect any Windows application _before_ it launches. No kernel driver, no always-running background process.**

[![CI](https://github.com/LockDown-Ammo/AppLocker/actions/workflows/ci.yml/badge.svg)](https://github.com/LockDown-Ammo/AppLocker/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/LockDown-Ammo/AppLocker?include_prereleases&sort=semver)](https://github.com/LockDown-Ammo/AppLocker/releases)
![Platform](https://img.shields.io/badge/platform-Windows%2011%20x64-0078D4)

<!--[![License](https://img.shields.io/github/license/LockDown-Ammo/AppLocker)](LICENSE)-->
</div>

> **Status: pre-1.0.** Interfaces and on-disk formats may change between `0.x` releases. This is a deterrent against
> casual access, not a substitute for OS security. Read [Known limitations](#known-limitations) before relying on it.
> It is **not** affiliated with Microsoft's built-in "AppLocker" feature.

<!-- Add a screenshot: docs/img/gui.png -->

## Why

Most "app lockers" poll the process list and kill windows after they appear. AppLocker stops the program **before it
starts**:

- **Pre-launch:** a tiny gate runs _instead of_ the program (Image File Execution Options). Close the prompt and the app never starts.
- **No driver, no test-signing:** works on a normal, Secure-Boot-enabled Windows 11.
- **Nothing resident while idle:** the gate lives for the duration of a launch; the password service starts on demand and stops itself.
- **Secrets are not in your user profile:** hashes, lockout counters and unlock state live in protected folders written only by a small service, so same-user malware cannot forge an unlock.
- **Per-app passwords** (or one master password), Argon2id hashing, escalating lockout.
- **Helper-process friendly:** Chromium/Electron apps (Chrome, Spotify, Discord, ...) work because an unlocked app is launched natively.

## How it works

```mermaid
sequenceDiagram
    participant U as You
    participant W as Windows
    participant G as AppLockerGate (user)
    participant B as AppLockerBroker (service, on demand)
    participant A as The app

    U->>W: launch target.exe
    W->>G: IFEO runs the gate instead
    G->>U: password prompt
    G->>B: AUTH (named pipe)
    B-->>G: OK (hash verified, lockout enforced)
    G->>B: OPEN
    B->>W: remove target.exe IFEO entry
    G->>A: plain launch (helpers start natively)
    G->>B: RUN pid
    Note over B,A: broker watches the app
    A-->>B: last process exits
    B->>W: restore IFEO entry (locked again)
```

More detail: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Requirements

| | |
|---|---|
| OS | Windows 11, **64-bit (x64)**. Developed and tested on Windows 11 Home. |
| Rights | Administrator to install/configure. Everyday launches need no elevation. |
| Not supported | 32-bit Windows; Windows on ARM (not tested); locking system tools (hard denylist). |

32-bit **applications** are fully supported. 32-bit _builds of AppLocker_ are not: the gate must start 64-bit programs under
the debugger API, which a 32-bit process cannot do.

## Install

1. Download `AppLockerSetup-<version>-x64.exe` from the [latest release](https://github.com/LockDown-Ammo/AppLocker/releases/latest)
   (pre-releases are marked and listed separately).
2. **Verify it** (recommended):
   ```powershell
   Get-FileHash .\AppLockerSetup-*.exe -Algorithm SHA256        # compare with SHA256SUMS.txt
   gh attestation verify .\AppLockerSetup-*-x64.exe --repo LockDown-Ammo/AppLocker   # proves it was built by this repo's CI
   ```
3. Run it as administrator and choose your master password when asked.

> Builds are currently **not Authenticode-signed**, so SmartScreen may show a warning. Use the checksum/attestation above.
> A `portable.zip` (binaries only, no installer) is also attached to each release for inspection.

**Uninstall:** _Settings > Apps_. It asks for the AppLocker password first, then removes every lock and the service.

## Quick start

1. Start **AppLocker** from the Start menu.
2. Pick programs on the left, press **Lock selected →**.
3. Optional: select a locked program and set **its own password**; otherwise the master password applies.
4. Press **Apply changes** (UAC + password prompt).

Launch a locked program the normal way. You will be asked for its password.

### Command line (`AppLockerElevator.exe`)

| Command | Purpose |
|---|---|
| `init` | Create data folders/ACLs and register the on-demand service (installer runs this). |
| `set-password` | Set or change the master password. |
| `set-app-password <app.exe>` / `clear-app-password <app.exe>` | Give an app its own password / return to the master one. |
| `apply <request.json>` | Replace the locked-app list. `{"apps":[{"name":"chrome.exe","wait":false,"prompt_if":null}]}` |
| `remove-all` | Remove every lock. |
| `verify [--repair] [--show]` | Compare the registry with the rules; `--repair` re-adds missing locks (runs at logon). |
| `uninstall [--purge]` | Remove locks and service (the uninstaller calls this). |

Every command that could weaken protection asks for the master password.

### Rules

`wait` keeps the launcher alive until the app exits (useful for launchers/installers). `prompt_if=<text>` prompts only when
the command line contains the text. **Do not use `prompt_if` with multi-process apps** such as Chrome (see limitations).

## Where things live

| Location | Contents | Who can write |
|---|---|---|
| `C:\Program Files\AppLocker\` | binaries, `applocker.conf` (rules only), `gui\` | Administrators |
| `C:\ProgramData\AppLocker\secure\` | password hashes, lockout counters, `audit.log` | SYSTEM + Administrators (users cannot read) |
| `C:\ProgramData\AppLocker\state\` | `open.dat` (which apps are unlocked right now) | the broker only; readable by users |

## Security model

- The gate runs **unelevated**; only the elevator and the on-demand broker service are privileged.
- Passwords are verified by the broker (Argon2id). Wrong guesses are rate-limited in the broker (1, 2, 4 ... 300 s), so killing the gate does not reset them.
- Before sending a password, the gate checks that the pipe server is exactly the installed broker service process.
- Changing locks or passwords always needs the master password, not just a UAC click.
- Release builds write no debug logs and show generic messages; a minimal admin-only audit log records auth results and changes.

Report vulnerabilities privately: see [SECURITY.md](SECURITY.md).

### Known limitations

- **Name-based matching:** IFEO matches the executable's _file name_. A renamed copy of a locked program is not caught. (A kernel driver would be needed to close this completely.)
- **Elevated attackers win:** anyone with administrator rights can edit the registry directly. Use a standard account day-to-day.
- **While an app is unlocked**, any launch of that executable runs without a prompt; it relocks when the last process exits.
- Keyloggers/screen scrapers that capture the password defeat it. Physical/offline attacks need disk encryption (BitLocker/Device Encryption).
- `prompt_if` + Chromium/Electron apps do not mix (their helper processes would be redirected again).
- Apps that keep background processes alive stay unlocked until those exit.
- Misconfiguring IFEO can block a program from starting; recovery steps are in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#recovery).

## Build from source

Prerequisites: Windows 11, [Rust](https://rustup.rs) (MSVC toolchain + _Visual Studio Build Tools_ with "Desktop development with C++"),
Python 3.10+, and optionally [Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer.

```powershell
git clone https://github.com/LockDown-Ammo/AppLocker.git
cd REPO
.\scripts\test.ps1                 # fmt + clippy + tests + GUI tests (same as CI)
.\scripts\build.ps1                # Rust release binaries + GUI bundle + installer
.\scripts\build.ps1 -Package       # + portable zip and SHA256SUMS in .\dist  (what a release uploads)
cargo build                        # debug build: verbose diagnostics, --dev flag
```

Full developer guide (debug vs release, safe testing, recovery): [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Project layout

```
crates/applocker-core      shared library: paths, storage, Argon2id, UI, protocol, name rules
crates/applocker-ifeo      IFEO registry access (shared by broker + elevator)
crates/applocker-gate      AppLockerGate.exe      runs per locked launch (unelevated)
crates/applocker-broker    AppLockerBroker.exe    on-demand SYSTEM service
crates/applocker-elevator  AppLockerElevator.exe  elevated configuration tool
gui/                       Python (tkinter) configuration GUI
installer/                 Inno Setup script
scripts/                   build / test / release helpers (CI runs the same scripts)
docs/                      architecture, development and release guides
.github/                   CI, release and security workflows, issue/PR templates
```

## Versioning and releases

[SemVer](https://semver.org): `vMAJOR.MINOR.PATCH`, with `-alpha.N`, `-beta.N`, `-rc.N` for pre-releases. Commit messages follow
[Conventional Commits](https://www.conventionalcommits.org) and become the release notes. Pushing a tag builds, tests,
packages and publishes the release automatically ([docs/RELEASING.md](docs/RELEASING.md)). See [CHANGELOG.md](CHANGELOG.md).

## Contributing

Issues and pull requests are welcome: read [CONTRIBUTING.md](CONTRIBUTING.md) first. For anything security-sensitive, use the private channel in [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE) (placeholder choice: change it before publishing if you prefer another license).

## Disclaimer

Provided "as is", without warranty. Test on a non-critical machine first. This tool changes system-wide process-launch
behaviour; keep the recovery steps handy.
