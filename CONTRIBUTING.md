# Contributing to Acorn

Thanks for helping. Acorn is free for everyone, with no paid tiers, and contributions keep it that way.

## Ground rules

- **License:** by contributing you agree your work is dual-licensed under `MIT OR Apache-2.0`, the same as the project. There is no CLA. The [artwork](LICENSE-ARTWORK.md) is separate. No GPL code may be vendored or linked.
- **Security issues:** never open a public issue. Follow [SECURITY.md](SECURITY.md).
- **Code of conduct:** see [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- **AI coding agents** follow [AGENTS.md](AGENTS.md). Humans should read it too: it is the short version of every rule below.

New to the code? [How Acorn is built](docs/architecture.md) shows the parts in pictures.

## Setup

You need podman (default) or docker. Everything else runs in the dev container.

```sh
./dev hooks        # enable git hooks
./dev up           # start the OpenSSH test harness
./dev test         # unit + integration tests
./dev ci           # exactly what CI runs: run it before opening a PR
```

`make test` works too: every target is passed to `./dev`.

Desktop frontend (needs Node 22 and pnpm. Never npm or yarn):

```sh
cd apps/desktop
pnpm install
pnpm dev           # open http://127.0.0.1:1420/?demo=1 for the demo backend
pnpm test && pnpm lint && pnpm typecheck
```

Low on disk? Run `./dev disk` to see what the project uses and `./dev prune` to remove regenerable build caches.

## How we work

1. **Test first.** Write a failing test, make it pass, then refactor. Every bug fix comes with a regression test that reproduces it.
2. **Small PRs, one concern each**, from a short-lived branch (`feat/…`, `fix/…`, `docs/…`, `chore/…`). Never push to `main`.
3. **Conventional Commits:** `type(scope): subject`, for example `fix(sftp): mark directories in list results`. Scopes are crate or app names. The `commit-msg` hook checks this.
4. **Changelog:** add a line under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md) for anything users will notice.
5. **New dependencies** need a one-line justification in the PR and must pass `cargo deny` (permissive licences only).
6. **Secrets** never go into logs, `Debug` output, panics or the webview. Use `secrecy::SecretString`.
7. **Docs:** `docs/` is for users. Update it when behaviour changes.

## Pull request checklist

The PR template has the full checklist. In short: `./dev ci` is green, tests cover the change, the changelog is updated, and the security checklist is ticked if you touched secrets, networking, IPC or crypto.

## Reporting bugs and asking for features

Use the issue forms. For bugs, include the OS, the app (desktop, TUI or mobile), the version and the steps to reproduce. Never paste private keys, passwords or real hostnames you don't want public.
