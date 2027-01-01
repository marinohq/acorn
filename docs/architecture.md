# How Acorn is built

For people who want to change Acorn, check it, or decide whether to trust it. The diagrams go from far away to close up, in the order of the [C4 model](https://c4model.com).

**In three sentences:** Acorn is a program on your computer, with no server of ours behind it. Everything that touches a secret is written in Rust; the window only draws. Both apps, desktop and terminal, share the same Rust parts and the same encrypted file.

- [Around it](#1-around-it) · [Programs and files](#2-programs-and-files) · [Parts](#3-parts) · [Connecting](#4-what-happens-when-you-connect) · [Unlocking](#5-what-happens-when-you-unlock) · [Syncing](#6-what-happens-when-you-sync)
- [Who is trusted with what](#7-who-is-trusted-with-what) · [How a change gets in](#8-how-a-change-gets-in) · [Why it is built this way](#9-why-it-is-built-this-way) · [Where to look](#10-where-to-look)

## 1. Around it

```mermaid
flowchart LR
  you([You]) --> acorn[Acorn<br/>on your computer]
  acorn -- SSH, SFTP, Mosh --> servers[(Your servers)]
  acorn -- encrypted files --> meet[(A folder or server<br/>of yours, for sync)]
  acorn -. only if you use it .-> agent[SSH agent, system keychain,<br/>your own terminal]
```

There is no Acorn account and no Acorn cloud. [Privacy](privacy.md) lists every connection Acorn makes.

## 2. Programs and files

```mermaid
flowchart TB
  subgraph computer [Your computer]
    subgraph desktop [Desktop app, one process with its web view]
      page[Page<br/>TypeScript, React, xterm.js]
      back[Backend<br/>Rust, Tauri]
      page -- "commands" --> back
      back -- "terminal output, states" --> page
    end
    tui[acorn-tui<br/>Rust, Ratatui]
    core[Shared Rust parts]
    vault[(Vault file<br/>SQLite, every item encrypted)]
    back --> core
    tui --> core
    core --> vault
  end
  core -- SSH --> servers[(Your servers)]
```

The line between page and backend is the most important one in Acorn. The page shows text from servers, so we treat it as if it could be taken over. It gets names and states, never a saved password or private key. Some do pass through it, because you have to enter or see them: a password or key while you type or paste it, and your recovery key when it is shown.

## 3. Parts

Arrows mean "uses". Each part is a crate in `crates/`.

```mermaid
flowchart TB
  apps[Desktop backend and acorn-tui]
  apps --> syncssh[core-sync-ssh<br/>sync through your server]
  apps --> mosh[core-mosh<br/>sessions that survive sleep]
  apps --> term[core-term<br/>your own terminal]
  syncssh --> sync[core-sync<br/>sync through a folder, pairing]
  syncssh --> sftp[core-sftp<br/>files]
  sync --> store[core-store<br/>the vault file]
  store --> vault[core-vault<br/>encryption]
  mosh --> ssh[core-ssh<br/>connections, host keys]
  sftp --> ssh
  vault --> domain[core-domain<br/>hosts, names, rules]
  ssh --> domain
  term --> platform[core-platform<br/>what differs per system]
  sync --> platform
```

Left out to keep it readable: `core-sshconfig` (import from OpenSSH), `core-theme` (themes, desktop only) and `core-ffi` (a start for phones, used by no app yet).

**Two rules keep this in shape.** No `core-*` crate knows a window exists, so everything important is tested without one. And checks on names, ports and addresses live in `core-domain`, so no app can skip them.

## 4. What happens when you connect

```mermaid
sequenceDiagram
  actor You
  participant Page
  participant Backend
  participant Server
  You->>Page: Connect to web
  Page->>Backend: the id of the host
  Backend->>Backend: opens its key from the vault
  Backend->>Server: agrees on encryption
  Server-->>Backend: proves its host key
  alt key is known
    Backend->>Server: signs in
    Server-->>Page: terminal output, through the backend
  else first time
    Backend-->>Page: fingerprint, and a question
  else key has changed
    Backend--xServer: stops, before any password or key is used
  end
```

Jump hosts repeat these steps, each with its own host key check. More: [Host-key verification](host-key-verification.md).

## 5. What happens when you unlock

```mermaid
flowchart LR
  pw([Master password]) --> kdf[Argon2id<br/>slow on purpose]
  rk([Recovery key]) --> wrap
  kdf --> wrap[opens]
  wrap --> key[Vault key<br/>256 random bits]
  key --> items[Every item<br/>encrypted by itself]
```

Locking wipes the vault key from memory and ends the sessions. Methods and sizes: [How Acorn encrypts](encryption.md).

## 6. What happens when you sync

```mermaid
sequenceDiagram
  participant A as Computer A
  participant M as Your folder or server
  participant B as Computer B
  A->>M: encrypted items, each file signed
  A->>M: last: its counter, "I am at change 42"
  B->>M: reads the counters
  M-->>B: what is new
  Note over M,B: B checks every signature,<br/>and that no counter went back
  Note over M,B: Changed on one side: B takes it.<br/>Changed on both: B keeps both versions
```

Whoever carries the files can't read them or change them unnoticed. They can withhold them. More: [Self-hosting your sync](self-hosting.md).

## 7. Who is trusted with what

Everything on the left comes from outside and is **not trusted**.

```mermaid
flowchart LR
  srv[Servers and<br/>what they print] --> rust
  carrier[Whoever carries<br/>sync files] --> rust
  shared[Shared<br/>extensions] --> rust
  rust[Rust parts<br/><b>trusted</b><br/>check, limit, decrypt] --> page[The page<br/><b>trusted with little</b><br/>draws]
```

| If this happens | Then |
|---|---|
| Your laptop is stolen while Acorn is locked | The thief has to guess the master password. That is slow on purpose |
| Somebody sits between you and a server | The host key doesn't match, and Acorn stops |
| A server is taken over | It sees what you type there. It can't open channels you didn't ask for, read your clipboard, or use your other keys |
| Your sync server is taken over | It gets encrypted files. An old copy put back is noticed |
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

| Kind of check | What it covers |
|---|---|
| Unit and property tests | Rules, formats, thousands of random inputs |
| Real servers in containers | Sign-in, jump hosts, files, tunnels against OpenSSH |
| A hostile server | Breaks rules that OpenSSH keeps |
| Journeys | The real desktop app, clicked through, against real servers |
| Fuzzing | Parsers for input from outside |
| Supply chain | Known holes and licences of every dependency, pinned actions |

Setup and commands: [CONTRIBUTING.md](../CONTRIBUTING.md).

## 9. Why it is built this way

| Decision | Because | The price |
|---|---|---|
| No server of ours | Nobody can be forced to hand over, lose or shut down what we don't have | You bring the place where your computers meet |
| Rust for everything that matters | No memory errors in code that reads input from strangers | Slower to write |
| The system's web view for the window | A small download, and no second browser to keep updated | It differs per system, so there are tests in the real app |
| Own SSH connection, not the `ssh` program | Same behaviour everywhere, keys never touch the disk | We have to follow holes in the library |
| One encrypted item per record | A change touches one small piece, and sync can merge | Item counts and times stay visible |

## 10. Where to look

| You want to change | Look in |
|---|---|
| What the window shows | `apps/desktop/src` |
| What the window may ask for | `apps/desktop/src-tauri/src` |
| The terminal app | `apps/tui` |
| Connections and host keys | `crates/core-ssh` |
| Encryption | `crates/core-vault`. Read [How Acorn encrypts](encryption.md) first |
| Sync | `crates/core-sync` |
| Tests against real servers | `tools/harness`, `tools/e2e` |
