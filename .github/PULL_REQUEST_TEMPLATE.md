## What and why

<!-- One concern per PR. Link the issue: Closes #123 -->

## How it was tested

<!-- Tests added or changed. For UI: platforms tried + screenshots. -->

## Checklist

- [ ] A failing test came first (bug fixes include a regression test)
- [ ] `./dev ci` passes (and `pnpm test && pnpm lint && pnpm typecheck` in `apps/desktop` for frontend changes)
- [ ] Cross-platform impact considered (Linux / macOS / Windows)
- [ ] PR title and commit messages follow Conventional Commits (enforced by CI)
- [ ] `CHANGELOG.md` updated under `[Unreleased]` for user-visible changes
- [ ] `docs/` updated if behaviour changed
- [ ] New dependencies are justified below and pass `cargo deny`
- [ ] No build artifacts, caches, logs or `localspace/` files added

## Security checklist (if this touches secrets, SSH, crypto, IPC or sync)

- [ ] Secrets never reach the webview, logs, panics or `Debug` output
- [ ] No custom crypto. Only constructions from the threat model
- [ ] Host-key policy unchanged, or the change is reviewed (no auto-accept of changed keys)
- [ ] New IPC commands return no secrets and validate their inputs
