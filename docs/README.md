# Documentation

Local-first, cross-platform SSH client and infrastructure manager. Zero cloud accounts, zero telemetry, MIT OR Apache-2.0.

## User Guides

- [Getting Started](getting-started.md) — Create a vault, import `~/.ssh/config`, and connect safely
- [Vault & Recovery Key](vault-and-recovery.md) — Encryption, auto-lock, recovery keys, and `age` backups
- [How Acorn encrypts](encryption.md): the methods used for the vault, sync, SSH and Mosh, and how they compare
- [Host-Key Verification](host-key-verification.md) — Strict first-seen verification, mismatch blocking, and `known_hosts`
- [Port-Forwarding Tunnels & ProxyJump](tunnels-and-proxyjump.md) — Multi-hop bastions and `-L` / `-R` / `-D` SOCKS5 tunnels
- [SFTP Browser & Snippets](sftp-and-snippets.md) — Two-pane file transfers and `{{variable}}` command snippets
- [Themes, Contrast Guard & External Terminals](themes-and-external-terminals.md) — Looks, 13 presets, importers, WCAG 2.2 AA guard, and Kitty/Ghostty/WezTerm/tmux delegation
- [TUI & Built-in SSH Agent](tui-and-ssh-agent.md) — `acorn-tui` terminal app with themes and your own keys, CLI passthrough, and local `SSH_AUTH_SOCK`
- [Self-hosting your sync](self-hosting.md): through your own server, without any cloud
- [Sync and Mosh](sync-and-mosh.md): sync through your own folder, and sessions that survive sleep
- [Installers & Packaging](packaging.md) — Windows setup.exe, macOS universal dmg, Linux packages, signing, and mobile status
- [Privacy](privacy.md): what Acorn connects to, and what it keeps
- [Extensions](building-plugins.md): server tools next to the terminal, and how to write your own
- [Extension format](extension-format.md): every field and rule, for other apps that want to read them
