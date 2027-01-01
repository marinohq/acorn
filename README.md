<div align="center">

<img src="docs/assets/brand/banner.png" width="880" alt="The Acorn logo, with a padlock shaped like an acorn for the o, beside a chipmunk typing on a laptop">

# Acorn SSH

**A local-first, open-source SSH workspace.** Hosts, terminals, tunnels, files and snippets, encrypted on your device.
No account, no cloud, no subscription.

[![CI](https://github.com/marinohq/acorn/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/marinohq/acorn/actions/workflows/ci.yml)
[![Security](https://github.com/marinohq/acorn/actions/workflows/security.yml/badge.svg?branch=main)](https://github.com/marinohq/acorn/actions/workflows/security.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/marinohq/acorn/badge)](https://scorecard.dev/viewer/?uri=github.com/marinohq/acorn)

`MIT OR Apache-2.0` · Rust core · Tauri 2 desktop · pre-release

<img src="docs/assets/demo.webp" width="880" alt="Acorn demo: searching hosts, connecting through a jump host with a live connection timeline, opening a second session from the command palette, splitting panels, port forwarding and switching looks">

<sub>[Watch as MP4](docs/assets/demo.mp4) · recorded in browser preview mode with demo data</sub>

</div>

---

## Why

Termius set the bar for how an SSH client should feel. But its code is closed, its vault lives in their cloud, keeping your computers in sync needs a subscription, and the desktop app is Electron. The open-source alternatives each fix one of those and introduce another: heavy RAM, plaintext sync plugins, missing host-key UX, or no path to mobile. ([Research notes](#how-acorn-compares).)

Acorn aims for that same polish with a different foundation:

- **Your vault, your disk.** Argon2id + XChaCha20-Poly1305 per item, with a recovery key and `age`-encrypted backups. Secrets never reach the web view, logs or crash output.
- **Networking in Rust, not JavaScript.** SSH, tunnels, SFTP and crypto live in the `core-*` crates (russh, RustCrypto). The UI only draws.
- **Safe by default.** Changed host keys hard-fail with a full-screen block, and there is no "connect anyway". Agent forwarding is off. Multi-line pastes into production hosts ask first.
- **Free means free.** ProxyJump chains, `-L`/`-R`/`-D` tunnels, SFTP, snippets and sync are all in the open-source app.

## Tour

| | |
|---|---|
| <img src="docs/assets/hosts.webp" alt="Hosts as a table: real service and OS logos, environment pills, ProxyJump route and tags, grouped by Production, Staging, Development and Homelab"> | <img src="docs/assets/split-terminals.webp" alt="Three SSH sessions in panels, with the server list beside them"> |
| **Hosts.** Every host shows what it *is*: the service logo (Postgres, Kubernetes, Proxmox, Redis…) with its OS (Ubuntu, Debian, Fedora…) as a corner badge, inferred from tags and names. One box searches or connects (`user@host`), and Enter on a single match connects. Rows show when you last connected, and you can give a host a colour that follows it into its tab. | **Terminals.** Tabs you can drag (or move with <kbd>Alt+Shift+←/→</kbd>) and rename with a double-click, up to eight resizable panels, find, reconnect, broadcast input with confirmation, zen mode and `.cast` recording. The server list shows live sessions with status lights. Prefer more room? The Focus layout puts the tabs on top instead. |
| <img src="docs/assets/connecting.webp" alt="Connection timeline: this computer, then bastion-edge, then prod-api-eu1, with the current step and elapsed time"> | <img src="docs/assets/connect-failed.webp" alt="A failed connection kept on screen with the exact error and Try again, Edit host and Close buttons"> |
| **Connecting.** You see the route (through any jump hosts), what is happening now and how long it has taken. Afterwards a small receipt shows how long sign-in and the first output took. | **When it fails.** The error stays on screen in plain words, with *Try again* and *Edit host* right there instead of a toast that disappears. |
| <img src="docs/assets/command-palette.webp" alt="Command palette fuzzy-matching hosts, commands and views"> | <img src="docs/assets/port-forwarding.webp" alt="Port forwarding view drawing each tunnel as local → SSH host → target with live traffic"> |
| **Command palette.** <kbd>Ctrl+Shift+P</kbd> / <kbd>⌘K</kbd> finds hosts, open sessions, snippets and every command, including word-initial abbreviations (`ppp` → prod-pg-primary). | **Port forwarding.** Each tunnel is drawn as *this computer → SSH host → target*, with live connection and byte counters. Binding beyond localhost warns you. |
| <img src="docs/assets/sftp.webp" alt="Files on this computer and on a server side by side, with a list of transfers"> | <img src="docs/assets/snippets.webp" alt="Snippets with highlighted {{placeholders}}"> |
| **Files (SFTP).** This computer and the server side by side. Drag whole folders across, and follow each copy in the transfer list. | **Snippets.** `{{placeholder}}` commands open a fill-in form, then go to the focused session. |
| <img src="docs/assets/themes.webp" alt="Appearance page with ready-made looks, light and dark"> | <img src="docs/assets/vault.webp" alt="Vault & sync view: health audit, built-in SSH agent, ssh_config export, folder sync"> |
| **Appearance.** 27 ready-made looks, two of them in high contrast and two of glass. Catppuccin, Tokyo Night, Dracula, Nord, Gruvbox and more, with a WCAG contrast guard on imported themes. Fonts, cursor, scrollback and custom CSS. | **Vault & sync.** Health audit, a built-in SSH agent (Unix), `ssh_config` export and sync through [your own server](docs/self-hosting.md) or a folder you already have. |

Card layout, light mode, glass, the host editor and the lock screen:

<p>
<img src="docs/assets/hosts-cards.webp" width="49%" alt="Hosts in card layout, including a homelab group with Windows, TrueNAS, Raspberry Pi and Proxmox logos">
<img src="docs/assets/hosts-light.webp" width="49%" alt="Hosts view in light mode">
<img src="docs/assets/looks-glass.webp" width="49%" alt="Hosts in the Liquid glass look">
<img src="docs/assets/host-editor.webp" width="49%" alt="Host editor slide-over">
<img src="docs/assets/unlock.webp" width="49%" alt="Unlock screen">
</p>

### In the terminal

`acorn-tui` is the same vault without a window: search, themes with a live preview, your own keys, and a list of all keys on <kbd>?</kbd>. ([Guide](docs/tui-and-ssh-agent.md))

<img src="docs/assets/tui-demo.gif" width="880" alt="acorn-tui: unlocking, choosing a theme, searching, the list of keys, options, checking a new host key and a session">

<p>
<img src="docs/assets/tui-themes.webp" width="49%" alt="Choosing a theme in acorn-tui, with the colours of each">
<img src="docs/assets/tui-keys.webp" width="49%" alt="The list of keys in acorn-tui">
</p>

<sub>[Watch as MP4](docs/assets/tui-demo.mp4) · a made-up vault and a test server</sub>

### Design notes

The interface borrows proven ideas and credits them:

- **OS and service logos** like [Termius](https://docs.termius.com/) and [XPipe](https://docs.xpipe.io/guide/hub), drawn from [Simple Icons](https://simpleicons.org/) (CC0). Use tags to steer them, e.g. `postgres`, `k8s`, `proxmox`, `ubuntu`, `aws`.
- **Status lights** for sessions, after [herdr](https://herdr.dev/): blue while output streams, amber when a bell needs you, green when idle, hollow when disconnected.
- **A peer-table host list with chip filters and a reset**, after the [NetBird dashboard](https://netbird.io/knowledge-hub/dashboard-simplified-layout).
- **Motion that explains a change**, never decoration: the sidebar marker slides to where you went, tabs grow in and reorder under your pointer, filtered rows reflow, toasts spring in and themes cross-fade. Built with [Motion](https://motion.dev/) (MIT) and turned off by the system's reduce-motion setting or the *Motion* setting in Appearance.
- **One picture per screen.** The chipmunk appears where a page would otherwise be empty (first start, no hosts yet) and in About, never beside your work.
- **Keyboard-first, mouse-friendly**: every action has a visible shortcut, and focus rings are always on.
- **Colour means something.** The bark and terracotta come from the [brand sheet](docs/assets/brand/brand-sheet.jpg), and terracotta is the one accent. Red appears only where production risk is. Staging is violet so it never reads as a warning.

Type is IBM Plex Sans for the interface and JetBrains Mono for addresses, fingerprints and the terminal. Both are bundled (SIL OFL), so nothing loads from the network.

## Keyboard

App shortcuts never steal keys a shell needs. On Linux and Windows they all use <kbd>Ctrl</kbd>+<kbd>Shift</kbd>. Plain <kbd>Ctrl</kbd> combos (<kbd>Ctrl+K</kbd>, <kbd>Ctrl+1…9</kbd>) only work when focus is outside the terminal.

| Action | Linux / Windows | macOS |
|---|---|---|
| Command palette | <kbd>Ctrl+Shift+P</kbd> (or <kbd>Ctrl+K</kbd> outside a terminal) | <kbd>⌘K</kbd> / <kbd>⌘P</kbd> |
| New connection | <kbd>Ctrl+Shift+T</kbd> | <kbd>⌘T</kbd> |
| Close tab | <kbd>Ctrl+Shift+W</kbd> | <kbd>⌘W</kbd> |
| Next / previous tab | <kbd>Ctrl+Tab</kbd> / <kbd>Ctrl+Shift+Tab</kbd> | <kbd>⌘⇧]</kbd> / <kbd>⌘⇧[</kbd> |
| Split | <kbd>Ctrl+Shift+D</kbd> | <kbd>⌘D</kbd> |
| Find in terminal | <kbd>Ctrl+Shift+F</kbd> | <kbd>⌘F</kbd> |
| Copy / paste | <kbd>Ctrl+Shift+C</kbd> / <kbd>Ctrl+Shift+V</kbd> | <kbd>⌘C</kbd> / <kbd>⌘V</kbd> |
| Zen mode | <kbd>Ctrl+Shift+Z</kbd> | <kbd>⌘⇧Z</kbd> |
| Lock vault | <kbd>Ctrl+Shift+L</kbd> | <kbd>⌘⇧L</kbd> |

## Install

> **No release has been published yet.** The installers below are what the [release workflow](.github/workflows/release.yml) produces. Until the first release, [build from source](#build-from-source).

| Platform | Download | Notes |
|---|---|---|
| **Windows 10/11** | `Acorn.SSH_<version>_x64-setup.exe` | One installer, per-user (no admin prompt). Downloads WebView2 if it is missing (rare on Windows 10/11). |
| **macOS 10.15+** | `Acorn.SSH_<version>_universal.dmg` | One app for Apple silicon and Intel. Drag to Applications. |
| **Linux** | `.AppImage` · `.deb` · `.rpm` | For Intel/AMD and 64-bit ARM. AppImage is portable. Ubuntu 22.04, Debian 12, Fedora 37 or newer. |
| **Android / iOS** | Not yet | See [Mobile](#mobile). |

Unsigned builds trigger SmartScreen on Windows and Gatekeeper on macOS until code signing is set up. See [docs/packaging.md](docs/packaging.md).

## Build from source

You need Rust (the toolchain is pinned in `rust-toolchain.toml`), Node 22 and **pnpm**, plus the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS (WebView2 on Windows, Xcode Command Line Tools on macOS, WebKitGTK 4.1 on Linux).

```sh
cd apps/desktop
pnpm install
pnpm tauri dev          # run the app with hot reload
pnpm tauri build        # build the installer(s) for this OS into src-tauri/target/release/bundle/
```

Installers are built on the OS they target. CI builds all three on native runners ([release.yml](.github/workflows/release.yml)).

**Browser preview (no Rust needed):** `pnpm dev`, then open <http://127.0.0.1:1420/?demo=1>. It runs the full UI against demo data. No real connections are made and nothing is stored except UI preferences. This is how the screenshots above were taken.

**Core crates and tests** run in the dev container, so the host only needs podman or docker:

```sh
./dev test     # unit + integration tests against a real OpenSSH harness
./dev ci       # everything CI runs
```

Frontend checks: `pnpm run lint && pnpm run typecheck && pnpm test` in `apps/desktop`.

## Mobile

Android and iOS apps are planned but **not built yet**. Web-view terminals handle mobile keyboards badly (IME composition, viewport clipping, touch selection), so the decision ([ADR 0006](docs/packaging.md#mobile)) is to put native UI over the shared Rust core (`crates/core-ffi`) instead of using Tauri Mobile. App icons for both platforms are already generated in `apps/desktop/src-tauri/icons/android` and `…/ios`.

## How Acorn compares

| | Termius | Tabby | Acorn |
|---|---|---|---|
| License | Proprietary subscription | MIT | MIT OR Apache-2.0 |
| Where the vault lives | Their cloud | Local (optional encryption) | Local, always encrypted |
| Tunnels, SFTP | Free | Free | Free |
| Sync between computers | Subscription, through their cloud | Plugins | Free, through your own server or a folder |
| Engine | Electron | Electron + Angular | Rust core + Tauri (system web view) |
| Hand off to Kitty / Ghostty / WezTerm / tmux | No | No | Yes |
| Mobile | Yes | No | Planned (native) |

This draws on public reviews and issue trackers ([G2](https://www.g2.com/products/termius), Capterra, [Trustpilot](https://ca.trustpilot.com/review/termius.com)): the most common complaints are paywalls and forced accounts, sync conflicts, Electron memory use, and weak host-key UX. Acorn is designed against each of these.

## Documentation

User guides live in [`docs/`](docs/README.md): getting started, vault and recovery, host-key verification, tunnels and ProxyJump, SFTP and snippets, themes and external terminals, the TUI and SSH agent, sync and Mosh, [self-hosting](docs/self-hosting.md) and [how Acorn encrypts](docs/encryption.md).

## Security

Read [SECURITY.md](SECURITY.md) to report a vulnerability privately. In short: no custom crypto, `unsafe_code = "forbid"`, secrets in `secrecy` types, `cargo deny` on every dependency, and strict CSP in the desktop shell.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Contributions are accepted under the same terms.

The logo, app icon and mascot are not included: see [LICENSE-ARTWORK.md](LICENSE-ARTWORK.md).
