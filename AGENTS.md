# AGENTS.md

Acorn: a local-first, cross-platform SSH client and infrastructure manager (desktop, TUI, mobile).
`CLAUDE.md` is a symlink to this file. Edit `AGENTS.md` only. On Windows, clone with `git config core.symlinks true` and enable Developer Mode. Otherwise the symlink becomes a text file containing `AGENTS.md`.

## Status: pre-release, public repository

The core crates, the desktop app (`apps/desktop`) and the TUI (`apps/tui`) exist and pass their tests, with known bugs listed in `localspace/research/e2e-test-report-2026-12-17.md`. Do not invent commands, crates, or directories. Everything marked **(proposed)** is undecided until there's a record in `localspace/decisions/`.

## Names

Product, logo, window and commands: **Acorn**. Installed app, store listing and README title: **Acorn SSH**. App ID: `io.github.marinohq.Acorn`. Repository: `marinohq/acorn`, checked out at `~/projects/marino/acorn` beside its siblings.

## License

`MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`). Every crate and package must declare `license = "MIT OR Apache-2.0"`. Contributions are dual-licensed under the same terms. No GPL code may be vendored or linked.

## Commands

Everything goes through `./dev`, which runs in the dev container. The host needs only podman or docker (`DEV_ENGINE=docker` to switch). `./dev help` lists all commands.
```sh
./dev test            # unit + integration (OpenSSH harness) in the container
./dev test --unit     # fast, no harness
./dev fmt             # format everything
./dev lint            # all linters, check-only
./dev ci              # core crates + TUI: exactly what CI runs. Run before saying "done".
./dev desktop         # desktop app: frontend checks + backend tests. NOT covered by ./dev ci (runs on the host)
./dev e2e             # drives the real desktop app against real sshd (host: Xvfb, WebKitWebDriver)
python3 tools/e2e/bench.py --app <bin> --image <sshd image> [--gpu]  # typing latency, output, memory of a built desktop app
python3 tools/e2e/smooth.py …same… --gpu   # late frames, drawn by the real graphics chip on a hidden sway screen
python3 tools/e2e/switches.py …same… --gpu --limit 34   # click-to-screen time of every page and tab, memory after many switches
python3 tools/e2e/many.py …same… --gpu --limit 50   # 300 servers: every layout, its memory, and how fast a search answers
python3 tools/e2e/first.py …same… --gpu     # slow frames the first time something is used after a start
python3 tools/e2e/leaks.py --app <bin> --image <sshd image> --gpu   # sidebar, splits, palette, pages hundreds of times: fails when memory keeps growing (8 min)
python3 tools/e2e/squeeze.py …same… --gpu   # ten sessions while the memory is taken away and given back: fails when one is lost (4 min)
                      # --weak on any of these: as on a slow computer (one core at 45 %)
python3 tools/e2e/oldpc.py --app <bin> [--memory 512] [--exact]  # the app on a virtual old computer: 1 GB, one slow core, no graphics chip
./dev windows         # lint the core crates, acorn-tui and the desktop backend for Windows, as strictly as CI (nothing is run)
./dev shell           # shell inside the dev container
./dev up | down       # OpenSSH test harness (proj-pw, proj-key, proj-both = password or key, proj-otp = password + TOTP, proj-legacy = SHA-1 only, proj-bastion -> proj-internal)
./dev coverage        # lines of the vault and SSH crates that no test reaches (fails under 90%)
./dev bench           # timings of the core crates (criterion). Memory limits run in ./dev test (tools/bench)
./dev scan            # known holes in the two container images (Trivy)
tools/version.sh      # the version, if it is the same in Cargo.toml, src-tauri/Cargo.toml and package.json
./dev metrics         # sizes of images, app and bundle; load of the running test servers
./dev disk            # free space + what this project uses
./dev prune [--deep]  # delete regenerable build output only (see Disk and cleanup)
```
Package manager: **pnpm** (never npm or yarn). Git hooks: `.githooks/`, enabled via `./dev hooks`.
Local toolchain observed: rustc 1.100, pnpm 12.5, node 22, kitty 0.47, tmux 3.8.

## Stack (proposed, see localspace/research/architecture.md)

Rust core crates (russh, russh-sftp, rusqlite, RustCrypto), Tauri 2 + React/TS + xterm.js (desktop), Ratatui (TUI), mobile TBD after a spike.

## Layout

```text
AGENTS.md            # this router
docs/                # assets/brand = brand sheet + logo, icon, mascot traced from it. User-facing docs only: how the app works, future API/MCP reference (builder TBD)
localspace/          # gitignored: research/, engineering/, roadmap.md, handoff.md, notes.md, scripts/, scraps/
crates/core-*        # Rust core libraries (ssh, sftp, vault, store, sync, mosh, term, theme, platform = paths and programs per OS, …)
apps/desktop         # Tauri 2 + React. Its Rust crate (src-tauri) is NOT in the Cargo workspace yet
apps/tui             # Ratatui TUI + CLI (acorn-tui)
apps/desktop/src-tauri/vendor/wry  # wry with one change, see its README
tools/               # dev container, SSH test harness, e2e/ (desktop journeys), bench/ (memory limits, timings), tasks.sh (runs inside the container)
.githooks/ .github/  # hooks, CI (calls ./dev ci), issue forms, PR template, dependabot
selfhost/             # tiny SFTP-only server in a container, for sync
community/            # shareable looks and extensions, bundled into the app (`pnpm community` checks them)
Makefile             # passes every target to ./dev, holds no logic
CONTRIBUTING.md CODE_OF_CONDUCT.md SUPPORT.md CHANGELOG.md SECURITY.md  # community health files
(proposed) apps/mobile
```

## Read before working on… (planning docs live in gitignored `localspace/`. If they're missing, ask the user.)

| Area | Doc |
|---|---|
| Anything storing or handling secrets, SSH, IPC | [security-and-threat-model.md](localspace/research/security-and-threat-model.md) |
| Crate boundaries, Kitty/terminal backends, sync, plugins | [architecture.md](localspace/research/architecture.md) |
| UI work | [ux-and-design.md](localspace/research/ux-and-design.md) |
| Tests, commits, PRs | [workflow.md](localspace/engineering/workflow.md) |
| Scope questions | [roadmap.md](localspace/roadmap.md) |
| Repo files, templates, changelog | [repo-standards.md](localspace/engineering/repo-standards.md) |
| Strategy, priorities vs competitors | [free-forever-master-plan.md](localspace/research/free-forever-master-plan.md) |
| Known bugs, how to run real E2E | [e2e-test-report-2026-12-17.md](localspace/research/e2e-test-report-2026-12-17.md) |
| **What to do next** | [plan.md](localspace/plan.md), the execution plan we follow |

## Guardrails

- TDD: a failing test comes first, and every bug fix gets a regression test.
- `core-*` crates never depend on `tauri` or UI code.
- Desktop pages use `Form` and `Marker`, never `<form>` or Motion's `layoutId`: WebKitGTK keeps removed forms and cut-off animations, with the page around them.
- Desktop pages load with `later()`, never `React.lazy` (it holds a spinner for 300 ms). Work that takes most of a frame goes through `inTurn()` / `InTurn`.
- Secrets never enter the webview, logs, panics, or `Debug` output.
- No custom crypto. Only the documented constructions in the security doc.
- Never auto-accept changed host keys, enable agent forwarding by default, or enable Kitty `allow_remote_control=yes`.
- New dependencies need a justification in the PR and must pass `cargo deny`.
- No AI attribution anywhere: no `Co-Authored-By` for an assistant, no "Generated with" line in commits, PRs or files.
- Conventional Commits on short-lived branches. Never commit to `main` directly, and never commit `localspace/`.
- No cloud accounts, deploys, or publishing without the user's explicit approval.
- `docs/` holds user-facing documentation only. Research, planning, and internal notes go in `localspace/`.
- At the end of a substantial task, update `localspace/handoff.md`: what was done, the decisions, and the next steps.
- Everything is free for everyone: never add paywalls, license checks, accounts, feature tiers, or telemetry.
- Add a line to `CHANGELOG.md` under `[Unreleased]` for every user-visible change. PRs follow `.github/PULL_REQUEST_TEMPLATE.md`.

## Disk and cleanup (agents and humans)

The dev machine's disk has been full before. Leave it no worse than you found it.
- Check `./dev disk` before big builds. Under about 5 GB free, build into tmpfs (`CARGO_TARGET_DIR=/tmp/...`) or run `./dev prune` first.
- Put temporary files, logs, screenshots and throwaway builds in the session scratchpad or `/tmp`, never in the repo or `$HOME`. Install one-off tools with `cargo install --root <scratch>`, not globally.
- Before you finish, stop what you started: containers (`./dev down`, your own `podman rm`), background processes, agents, Xvfb, tmux servers. Delete your scratch builds when you're done.
- Allowed without asking: anything `./dev prune` removes (regenerable build output of this project) and files you created this session. Ask first for everything else: other projects' images or volumes, `node_modules` (`--deep`), the cargo registry, harness keys, anything in `localspace/`, and anything you didn't create.
- Never commit build output, caches, logs, `.env` files, keys, or `localspace/`.

## Examples

```rust
// Bad: secret leaks via Debug/logs
#[derive(Debug)] struct Cred { password: String }
tracing::info!(?cred, "auth");

// Correct
struct Cred { password: secrecy::SecretString } // Debug prints [REDACTED]
tracing::info!(host_id = %id, method = "password", "auth");
```
```rust
// Bad: TOFU on mismatch
if known != presented { known_hosts.replace(host, presented); }
// Correct: hard fail; the UI requires explicit removal
if known != presented { return Err(HostKeyError::Mismatch { known, presented }); }
```
```text
Bad:     "fixed stuff"
Correct: "fix(vault): reject items whose AAD vault_id mismatches"
```
