# Releasing (maintainer runbook)

## Rules

- **SemVer.** While `0.x`, breaking changes bump MINOR. Pre-releases: `-alpha.N`, `-beta.N`, `-rc.N`.
- The version lives **only** in `[workspace.package]` of `Cargo.toml`. A tag `vX.Y.Z[-pre]` must equal it (CI enforces this).
- Tags are immutable: never move or reuse one. A bad release is superseded by the next patch version.
- Release notes come from Conventional Commit messages (squash-merged PR titles).

## Cut a release

```powershell
# 1. prepare: branch release/vX.Y.Z with version bump + changelog, then open a PR and merge it
git switch main; git pull
.\scripts\release.ps1 -Version 0.5.0 -Push          # add -rc.1 for a pre-release: -Version 0.5.0-rc.1

# 2. tag the merged commit on main; pushing the tag starts the pipeline
git switch main; git pull
.\scripts\release.ps1 -Version 0.5.0 -Tag -Push
```

The **Release** workflow then: validates tag == Cargo version (stable tags must be on `main`) -> runs the tests ->
builds the x64 binaries, GUI bundle and installer -> writes `SHA256SUMS.txt` -> creates signed build-provenance
attestations -> publishes the GitHub Release (marked **Pre-release** automatically if the tag has a `-suffix`).

Assets: `AppLockerSetup-<v>-x64.exe`, `AppLocker-<v>-x64-portable.zip`, `SHA256SUMS.txt`.

**Dry run:** Actions > Release > _Run workflow_ > pick an existing tag, leave _publish_ off; download the artifacts.

## Which tag for what

| Tag | Meaning | GitHub shows |
|---|---|---|
| `v0.5.0-alpha.1` | experimental, may break | Pre-release |
| `v0.5.0-beta.1` | feature-complete, testing | Pre-release |
| `v0.5.0-rc.1` | release candidate, only blockers get fixed | Pre-release |
| `v0.5.0` | stable | Latest |

Rehearse every release with an `-rc.N` first until the pipeline is boring.

## Pre-release checklist (manual, on a real machine)

Automated CI cannot exercise the service/IFEO/UAC. Before promoting an `-rc` to stable, install it and check:

- [ ] Install, set password; GUI opens; lock a throw-away app and a Chromium app
- [ ] Wrong password x5: lockout holds after killing the gate; per-app password differs from master
- [ ] Unlocked Chromium app keeps working; IFEO entry absent while running, restored ~5 s after the last process exits
- [ ] `sc stop AppLockerBroker` while unlocked restores IFEO; the logon task repairs a deleted entry
- [ ] Normal user cannot write `ProgramData\AppLocker\state` or read `secure`
- [ ] Uninstall asks for the password; wrong password aborts; correct one removes locks, service and task

## Hotfix

Branch from the release tag if `main` has moved on, fix with `fix:` commits, bump PATCH, tag. Do not rewrite published tags.

## Pulling a bad release

Edit the release to **Pre-release** (so it stops being "Latest"), add a warning to the notes, and ship the fixed patch version.
Delete a release/tag only if it contains something that must not be public (secrets).
