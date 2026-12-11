# Architecture

## Goals and non-goals

- **Goal:** stop a program from starting until a password is given, without a kernel driver, without test-signing,
  and without a permanently running process.
- **Non-goal:** defend against administrators, kernel code, keyloggers or offline disk access (see README "Known limitations").

## Components

| Binary (crate) | Runs as | Lifetime | Responsibility |
|---|---|---|---|
| `AppLockerGate.exe` (`applocker-gate`) | the user, unelevated | one launch | Started by Windows instead of a locked app; asks for the password; launches the app |
| `AppLockerBroker.exe` (`applocker-broker`) | SYSTEM service, demand-start | while any app is unlocked, else ~45 s idle | Verifies passwords, enforces lockout, removes/restores IFEO entries, writes `open.dat` |
| `AppLockerElevator.exe` (`applocker-elevator`) | administrator (UAC) | one command | init/uninstall, passwords, apply rules, verify/repair |
| `AppLockerGUI.exe` (`gui/`) | the user | while open | Builds a request and calls the elevator; never touches secrets |
| `applocker-core` | library | | Paths, storage, Argon2id, protocol, name rules, native password dialog |
| `applocker-ifeo` | library | | IFEO registry sync/drift/set_entry for both registry views |

## Trust boundaries

```
 user session (unelevated)            |  privileged
 -------------------------------------+------------------------------------------
 GUI  --request.json--> Elevator (UAC + master password)  --> HKLM IFEO, Program Files, ProgramData\secure
 Gate --named pipe (\\.\pipe\AppLockerBroker)--> Broker (SYSTEM)  --> secure\*, state\open.dat, HKLM IFEO
```

- The pipe DACL gives normal users read/write only (no create-instance right); remote clients are rejected.
- The gate verifies the pipe server's PID equals the PID the Service Control Manager reports for the broker service
  before sending any password.
- The broker validates every field (name rules/denylist, line length, hex), serialises password checks, and learns an app's
  path from the PID (never from the client's word).

## Why Image File Execution Options (IFEO)?

IFEO's `Debugger` value makes Windows run `Debugger <original command line>` whenever a given image name is started: before
the program runs, for every caller (Explorer, shortcuts, scripts), with no resident process. Launching the real program
as a debuggee skips the redirect once (used only for pass-through cases).

**Trade-off:** matching is by file name only; renamed copies are not caught.

## Unlock sequence

1. IFEO starts the gate; the gate resolves the real target and reads `applocker.conf`.
2. Pass-through cases (no rule, `prompt_if` not matched, session 0, app already unlocked) launch the target under the debug trick.
3. Otherwise the gate prompts and sends `AUTH` to the broker; the broker verifies and applies the lockout.
4. `OPEN`: the broker removes the app's IFEO entry (both registry views) and records it in `state\open.dat`.
5. The gate starts the app with a plain `CreateProcess`, so helper processes, new windows and sandboxes start natively.
6. `RUN <pid>`: the broker learns the exe path and polls every 2 s; when no process from that path remains it restores IFEO.
7. If the broker stops it re-locks everything; if it crashes, service recovery restarts it and it reconciles from `open.dat`.
8. The logon task `verify --repair` re-adds missing locks and ignores apps that are running unlocked.

## Gate <-> broker protocol

One text line per message, TAB-separated, newline-terminated.

| Request | Reply |
|---|---|
| `AUTH <name> <hex(password)>` | `OK` / `BAD <wait_secs>` / `LOCKED <secs>` / `ERR` |
| `OPEN <name>` (after `AUTH` ok, same name) | `OK` / `ERR` |
| `RUN <name> <pid>` (after `OPEN`) | `OK` / `ERR` |

## Data

| Path | Content | Write access |
|---|---|---|
| `Program Files\AppLocker\applocker.conf` | `app=<name>[;wait][;prompt_if=<text>]` | Administrators |
| `ProgramData\AppLocker\secure\secrets.conf` | Argon2id PHC hashes: `global=`, `app.<name>=` | SYSTEM, Administrators (no user read) |
| `ProgramData\AppLocker\secure\fails.dat` | per-app lockout counters | SYSTEM, Administrators |
| `ProgramData\AppLocker\secure\audit.log` | security events (no paths/command lines) | SYSTEM, Administrators |
| `ProgramData\AppLocker\state\open.dat` | `name|path` of currently unlocked apps | SYSTEM, Administrators; users read |

## Build modes

| Mode | Logging | `--dev` | Messages |
|---|---|---|---|
| debug (`cargo build`) | `%LOCALAPPDATA%\AppLocker\applocker-debug.log` | yes | detailed |
| release | none (audit log only) | **no** | generic |
| release + `--features ...diag` | debug log | no | detailed |

## Platform support

x64 Windows only. The gate has to start 64-bit programs as a debuggee, which a 32-bit process cannot do; Windows 11 has no
32-bit edition. ARM64 is compile-checked in CI (informational) but untested at runtime.
