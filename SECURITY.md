# Security policy

AppLocker is a security tool; reports are taken seriously.

## Reporting a vulnerability

**Please do not open a public issue.** Use GitHub's private reporting:
**Security tab > "Report a vulnerability"** (https://github.com/LockDown-Ammo/AppLocker/security/advisories/new).

Include: affected version, Windows version, what you can do (and what privileges you start with), and a minimal reproduction.
You can expect an acknowledgement within about 7 days and a coordinated fix and disclosure; reporters are credited unless they prefer otherwise.

## Supported versions

Only the **latest release** (and latest pre-release, if newer) receives fixes while the project is `0.x`.

## In scope

- Privilege escalation through `AppLockerElevator.exe`, `AppLockerBroker.exe` (named pipe, service), the installer or the GUI
- Bypassing the password, the lockout or the unlock state **without** administrator rights
- Forging or tampering with protected state (`secure\`, `state\`, service/pipe ACLs)
- Cases where a lock is not restored, or an unlock outlives the app

## Out of scope (documented limitations)

- Renamed or copied executables (IFEO matches file names), see README "Known limitations"
- Attackers who already have administrator rights, a kernel driver, a keylogger or physical access to an unencrypted disk
- Denial of service by a local user who can already stop or disable the service as administrator
