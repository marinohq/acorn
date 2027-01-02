# How Acorn is built

For people who want to change Acorn, check it, or decide whether to trust it. The diagrams go from far away to close up, in the order of the [C4 model](https://c4model.com).

**In three sentences:** Acorn is a program on your computer, with no server of ours behind it. Saved secrets are kept and used by the part written in Rust, and the window never gets them back. Both apps, desktop and terminal, share most of the Rust parts and the same encrypted file.

- [Around it](#1-around-it) · [Programs and files](#2-programs-and-files) · [Parts](#3-parts) · [Connecting](#4-what-happens-when-you-connect) · [Unlocking](#5-what-happens-when-you-unlock) · [Syncing](#6-what-happens-when-you-sync)
- [Who is trusted with what](#7-who-is-trusted-with-what) · [How a change gets in](#8-how-a-change-gets-in) · [Why it is built this way](#9-why-it-is-built-this-way) · [Where to look](#10-where-to-look)

## 1. Around it

```mermaid
flowchart LR
  you([You]) --> acorn[Acorn<br/>on your computer]
  acorn -- SSH, SFTP, Mosh --> servers[(Your servers)]
  acorn -- encrypted files --> meet[(A folder or server<br/>of yours, for sync)]
  acorn -. only if you use it .-> other[SSH agent, your own terminal,<br/>a shared look from the web]
```

There is no Acorn account and no Acorn cloud. [Privacy](privacy.md) lists every connection Acorn makes.

## 2. Programs and files

```mermaid
flowchart TB
  subgraph desktop [Desktop app]
    page[Page, in the web view<br/>TypeScript, React, xterm.js]
    back[Backend<br/>Rust, Tauri]
    page -- commands --> back
    back -- output, states --> page
  end
  tui[acorn-tui<br/>Rust, Ratatui]
  core[Shared Rust parts]
  back --> core
  tui --> core
  core --> vault[(Vault file<br/>every item encrypted)]
  core -- SSH, SFTP,<br/>Mosh from the desktop --> servers[(Your servers)]
```

The line between page and backend is the most important one in Acorn. The page shows text from servers, so we plan for the case that somebody takes it over.

- **It never gets** a saved password or private key back.
- **It does see** what you type or paste into it, such as your master password, and your recovery key when it is shown.
- **It could still do harm** while the vault is open: type into your sessions, have a saved password sent to a server of its choice by changing a host, or read and write your files through a transfer.

So the work goes into keeping it from being taken over: it loads nothing from the internet, and its content rules (CSP) allow only its own scripts.

Settings, recordings and files you are editing are on the disk without encryption. [Privacy](privacy.md#what-it-keeps) lists them.

## 3. Parts

Arrows mean "uses". Each `core-…` part is a crate in `crates/`. The desktop backend is in `apps/desktop/src-tauri`, `acorn-tui` in `apps/tui`.

```mermaid
flowchart TB
  desktop[Desktop backend] --> mosh[core-mosh<br/>sessions that survive sleep]
  desktop --> syncssh[core-sync-ssh<br/>sync through your server]
  desktop --> term[core-term<br/>your own terminal]
  tui[acorn-tui] --> syncssh
  tui --> term
  syncssh --> sync[core-sync<br/>sync through a folder]
  syncssh --> sftp[core-sftp<br/>files]
  sync --> store[core-store<br/>the vault file]
  store --> vault[core-vault<br/>encryption]
  mosh --> ssh[core-ssh<br/>connections, host keys]
  sftp --> ssh
```

Left out to keep it readable: arrows that only repeat a longer way, `core-domain` (hosts, names and their rules) and `core-platform` (what differs per system), which most parts use, `core-sshconfig` (import from OpenSSH and other apps), `core-theme` (themes) and `core-ffi` (a start for phones, used by no app yet).

**Two rules keep this in shape.** No `core-*` crate knows a window exists, so everything important is tested without one. And the rules for host names, addresses, ports and extensions live in `core-domain`, so both apps follow the same ones.

## 4. What happens when you connect

```mermaid
sequenceDiagram
  actor You
  participant Page
  participant Backend
  participant Server
  You->>Page: Connect to web1
  Page->>Backend: the id of the host
  Backend->>Server: agrees on encryption
  Server-->>Backend: proves its host key
  alt key is known
    Backend->>Server: signs in, with the key or password from the open vault
    Server-->>Backend: output
    Backend-->>Page: output
  else first time
    Backend--xServer: hangs up, nothing secret was sent
    Backend-->>Page: fingerprint, and a question. After yes, it connects again
  else key has changed or was revoked
    Backend--xServer: hangs up, nothing secret was sent
    Backend-->>Page: a warning. Acorn does not connect
  end
```

Jump hosts repeat these steps, each with its own host key check. More: [Host-key verification](host-key-verification.md).

## 5. What happens when you unlock

```mermaid
flowchart LR
  pw([Master password]) --> kdf[Argon2id<br/>slow on purpose] -- opens one copy --> key[Vault key<br/>256 random bits]
  rk([or recovery key]) -- opens another copy --> key
  key --> items[Every item<br/>encrypted by itself]
```

While the vault is open, its items are in memory. Locking removes them and the vault key, and ends the sessions in the window. Methods and sizes: [How Acorn encrypts](encryption.md).

## 6. What happens when you sync

```mermaid
sequenceDiagram
  participant A as Computer A
  participant M as Your folder or server
  participant B as Computer B
  A->>M: encrypted items, each with a seal
  A->>M: last: its counter, "I am at change 42"
  B->>M: fetches what is different
  Note over B: checks every seal<br/>and the counters
  Note over B: changed on one side: takes it<br/>changed on both: keeps both,<br/>one as a copy
```

The seal is an HMAC-SHA256 whose key comes from the vault key.

| Whoever carries the files | |
|---|---|
| can't read what is in them | It is encrypted. Visible are the vault's name; the number, kind, size and time of items; and how many computers there are, how often each wrote, and which one made a version, but not their names |
| can't change, swap or add any | The seal doesn't fit, and Acorn doesn't use the file |
| can't take a computer back behind what it already has | Each item knows which versions it replaces |
| **can** hold back news | Acorn notices when the number of a computer went back, and asks, at the latest once no other computer brings anything new; if its file is missing, it says so. It can't notice when only files of items are held back, or when a computer that joins gets an older state |
| **can** stop the sync | By deleting files, or writing ones that don't fit. Nothing on your computers is lost |
| **can** try master passwords | So choose a long one, and keep a [backup](vault-and-recovery.md#backups) |

More: [Self-hosting your sync](self-hosting.md).

## 7. Who is trusted with what

Everything on the left comes from outside and is **not trusted**.

```mermaid
flowchart LR
  srv[Servers] -- SSH --> rust[Rust parts<br/><b>trusted</b><br/>check, limit, decrypt]
  carrier[Whoever carries<br/>sync files] --> rust
  ext[Shared extensions] --> rust
  rust -- terminal output --> page[The page<br/><b>trusted with little</b><br/>draws]
  looks[Shared looks] -- checked there --> page
```

| If this happens | Then |
|---|---|
| Your laptop is stolen while Acorn is locked | To open the vault, the thief has to guess the master password. That is slow on purpose |
| Somebody sits between you and a server you know | The host key doesn't match, and Acorn stops |
| The same, the very first time | Only you can notice, by comparing the fingerprint |
| A server is taken over | It sees what you type there. It can't open channels you didn't ask for, and your SSH agent is not passed on to it. The desktop app doesn't let it read your clipboard. In `acorn-tui`, that is up to your terminal |
| Your sync server is taken over | See the table above |
| Malware runs under your user while the vault is open | **Acorn can't protect you.** Nor can any other program of its kind |

Found a hole? [SECURITY.md](../SECURITY.md) says how to tell us in private.

## 8. How a change gets in

```mermaid
flowchart TB
  test[A test that fails] --> code[The change]
  code --> pr[Pull request]
  pr --> checks{Checks on Linux,<br/>Windows, macOS}
  checks -- red --> code
  checks -- green --> main[Review, then main]
  main -- version tag --> draft[Draft release]
  draft --> publish([A maintainer publishes])
```

| Kind of check | What it covers | When |
|---|---|---|
| Unit tests | Rules and formats | Every pull request: the Rust ones on Linux, Windows and macOS, those of the window on Linux |
| Property tests | Thousands of random inputs, and random histories of synced computers | Every pull request, most of them on Linux |
| Real servers in containers | Sign-in, jump hosts, files and tunnels against OpenSSH | Every pull request, on Linux |
| A hostile server | Breaks rules that OpenSSH keeps | Every pull request, on Linux |
| Journeys | The real desktop app, clicked through, against real servers | Every pull request, on Linux |
| Supply chain | Known holes in dependencies, licences of the Rust ones, pinned actions | Every pull request. Known holes also every week |
| Fuzzing | Parsers for input from outside | Every week |

Setup and commands: [CONTRIBUTING.md](../CONTRIBUTING.md).

## 9. Why it is built this way

| Decision | Because | The price |
|---|---|---|
| No server of ours | Nobody can be forced to hand over, lose or shut down what we don't have | You bring the place where your computers meet |
| Rust for everything that matters | Our own code can't have most memory errors. SQLite and the web view are not Rust | Slower to write |
| The system's web view for the window | A small download, and no second browser to keep updated | It differs per system, so we test the real app, until now only on Linux |
| Own SSH connection, not the `ssh` program | Same behaviour everywhere, keys never touch the disk unencrypted | We have to follow holes in the library |
| One encrypted item per record | A change touches one small piece, and sync can merge | Names of vaults, and number, kind, size and time of items stay visible |

## 10. Where to look

| You want to change | Look in |
|---|---|
| What the window shows | [apps/desktop/src](../apps/desktop/src) |
| What the window may ask for | [apps/desktop/src-tauri](../apps/desktop/src-tauri), checked by `./dev desktop`, not by `./dev ci` |
| The terminal app | [apps/tui](../apps/tui) |
| Rules for hosts, names, extensions | [crates/core-domain](../crates/core-domain) |
| Connections and host keys | [crates/core-ssh](../crates/core-ssh) |
| Encryption | [crates/core-vault](../crates/core-vault). Read [How Acorn encrypts](encryption.md) first |
| Sync | [crates/core-sync](../crates/core-sync), and [crates/core-sync-ssh](../crates/core-sync-ssh) for your own server |
| Shared looks and extensions | [community](../community) |
| Tests against real servers | [tools/harness](../tools/harness), [tools/e2e](../tools/e2e) |
