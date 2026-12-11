# Changelog

All notable changes to AppLocker. From the first tagged release on, this file is generated from
Conventional Commits by [git-cliff](https://git-cliff.org) (see `cliff.toml` and `scripts/release.ps1`);
the format follows [Keep a Changelog](https://keepachangelog.com) and the project uses [SemVer](https://semver.org).

## [Unreleased]

## [0.4.2]

Initial public baseline (earlier development versions were not tagged).

### Features
- Pre-launch locking through Image File Execution Options with an unelevated gate
- On-demand broker service: password verification, escalating lockout, protected unlock state
- Per-app passwords and a master password (Argon2id)
- Elevated configuration tool, tkinter GUI and Inno Setup installer with password-gated uninstall
- Logon verifier that restores missing locks

### Bug fixes
- Chromium/Electron apps (Brave, Spotify, ...) no longer close right after unlock: an unlocked app is launched natively
  and its lock is restored when its last process exits
