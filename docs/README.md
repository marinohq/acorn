# Documentation

Acorn is a free SSH client that keeps your hosts, keys and passwords in an encrypted file on your own computer. It has a desktop app and a terminal app, `acorn-tui`. Both use the same vault.

New here? Read [Getting started](getting-started.md). Something doesn't work? See [Troubleshooting](troubleshooting.md).

## Start

- [Getting started](getting-started.md): create a vault, add a server and connect
- [Coming from another app](importing.md): OpenSSH, PuTTY, KiTTY, MobaXterm, WindTerm, Termius, Tailscale and NetBird

## Every day

- [Hosts and groups](hosts-and-groups.md): every field of a host, shared settings, environments and search
- [Draw your network](network-map.md): routers, switches and what is plugged into them
- [The terminal](terminal.md): find, panels, past commands, pasted pictures, production hosts and reconnecting
- [Files and snippets](sftp-and-snippets.md): copy and edit files, save commands with placeholders
- [Tunnels and jump hosts](tunnels-and-proxyjump.md): reach a database behind a bastion, browse through a server
- [Looks, layout and your own terminal](themes-and-external-terminals.md): themes, fonts, icons, and Kitty, WezTerm or tmux
- [The terminal app and the SSH agent](tui-and-ssh-agent.md): `acorn-tui`, its themes and keys, and keys for `git`

## Sync and self-hosting

- [Self-hosting your sync](self-hosting.md): through your own server, with a Raspberry Pi as an example
- [Sync through a folder, and Mosh](sync-and-mosh.md): Syncthing and others, what happens in a conflict, and sessions that survive sleep

## Security

- [Vault and recovery](vault-and-recovery.md): master password, recovery key, Keychain, locking and backups
- [Host-key verification](host-key-verification.md): what a fingerprint is, and what to do when it changes
- [How Acorn encrypts](encryption.md): the methods used for the vault, sync, SSH and Mosh
- [Privacy](privacy.md): what Acorn connects to, and what it keeps

## Extend

- [Extensions](building-plugins.md): tools for a server next to the terminal, and how to write your own
- [Extension format](extension-format.md): every field and rule
- [How Acorn is built](architecture.md): the parts, what happens when you connect or sync, and who is trusted with what

## Reference

- [Keyboard shortcuts](keyboard-shortcuts.md): desktop and terminal app, on Linux, Windows and macOS
- [Command line](command-line.md): every `acorn-tui` command with an example
- [Troubleshooting](troubleshooting.md): error messages, forgotten password, slow computers, reporting a bug, common questions
- [Installers and packaging](packaging.md): what is built for each system, and where your vault is stored
