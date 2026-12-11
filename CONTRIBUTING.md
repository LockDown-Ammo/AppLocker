# Contributing to AppLocker

Thanks for helping. This guide is short on purpose; details are in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Quick start

```powershell
git clone https://github.com/LockDown-Ammo/AppLocker.git
cd REPO
.\scripts\test.ps1 -Fix     # format, lint, test (what CI runs)
```

## Workflow

1. **Open an issue first** for anything bigger than a small fix, so we agree on the approach.
2. Branch from `main`: `feat/short-name`, `fix/short-name`, `docs/...`.
3. Keep PRs focused. Add or update tests for logic changes (`crates/*/tests`, `gui/tests`).
4. Run `.\scripts\test.ps1` before pushing. CI must be green (**CI OK**).
5. PRs are **squash-merged**; the **PR title becomes the commit message**, so it must follow Conventional Commits.

## Commit / PR title format ([Conventional Commits](https://www.conventionalcommits.org))

`<type>(<optional scope>): <summary>`

| Type | Use for | Release notes |
|---|---|---|
| `feat` | new user-visible capability | Features |
| `fix` | bug fix | Bug fixes |
| `perf` | performance | Performance |
| `refactor` | no behaviour change | Refactoring |
| `docs` | documentation only | Documentation |
| `test`, `ci`, `build`, `chore`, `style` | internal | not listed |

Scopes: `gate`, `broker`, `elevator`, `core`, `ifeo`, `gui`, `installer`, `ci`.
Breaking change: add `!` (`feat(broker)!: ...`) and explain in the body.

## Security-sensitive changes

Anything touching the elevator, the broker pipe/protocol, ACLs, IFEO handling or stored secrets needs extra care:
validate every input as hostile, fail closed, and describe the security impact in the PR. Never log passwords, hashes or
user paths in release builds. Report vulnerabilities privately ([SECURITY.md](SECURITY.md)).

## Style

`cargo fmt` and `cargo clippy -- -D warnings` for Rust; standard-library-only Python for the GUI (keep the bundle small).
