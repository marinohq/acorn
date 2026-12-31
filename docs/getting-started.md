# Getting Started

This application is a local-first SSH client and infrastructure manager. Your hosts, credentials, and trusted host keys stay on your device inside an encrypted vault—no cloud account is required.

## 1. Create a vault

On first launch, you are guided through creating a local vault:

1. Choose a **vault name** (for example, `Personal` or `Work`).
2. Set a strong **master password**. There is no password-reset service: if you lose your master password and do not have your recovery key, your vault cannot be decrypted.
3. Save your **recovery key** in a safe offline location (such as a password manager or printed sheet). It is displayed once at creation time.
4. Optionally enable **OS keychain unlock** (Secret Service on Linux, Keychain on macOS, Credential Manager on Windows) if you want faster unlock on this device.

## 2. Add or import hosts

You can fill your vault in several ways:

- **Import from `~/.ssh/config`**: Use the onboarding import button (or the Command Palette) to read your existing OpenSSH configuration. Supported directives (`Host`, `HostName`, `User`, `Port`, `IdentityFile`, `ProxyJump`, and `Include`) are imported into your vault; unsupported directives (such as `Match` or `ProxyCommand`) are reported as warnings so nothing is silently dropped. Your `~/.ssh/config` file is never modified.
- **From another app**: Reads sessions exported from PuTTY or KiTTY (`.reg`), MobaXterm (`.mxtsessions`), or a table with a host column (`.csv`, as Termius exports). Acorn shows what it found, what it skipped and which servers you already have. Folders become tags. Passwords and keys in the file are not imported, so delete the file afterwards.
- **Find devices**: Adds computers from your Tailscale or NetBird network. Acorn asks the program already on this computer and only reads its answer. You choose which devices to add; phones are left out.
- **Add a host manually**: Choose **+** in the server list to enter a label, hostname, port, username, environment (`dev`, `staging`, `prod`, or one you name yourself), and credential (password, private key, or system SSH agent).

### What a host can do when it connects

In the host editor, **Run after connecting** types a command into the new shell. It is not used together with tmux. A tunnel can start with its host too: choose that when you create the tunnel.

After the first connection Acorn asks the server which system it runs, to show the right icon. It only reads `/etc/os-release` and `uname`. A tag such as `debian` overrules the answer.

### The map

**Hosts** has three layouts: **Map**, **List** and **Grid**. The map sorts your servers by the way that leads to them:

- **A ring** is a jump host or a proxy that the connection goes through.
- **A dot** is only a name: a group, or **Straight there**. Nothing stands in between.

Click a stop to fold it. With more than 40 servers the ways start folded, except those you have a session on. The search box filters the map. Arrow up and down walk through it, arrow left and right fold and open a stop.

The map shows only what Acorn already knows: open sessions, when you last connected, and the delay of a slow connection you are typing on. It never contacts your servers to find out more.

## 3. Connect safely

Choose a server in the list and **Connect**, or press `Ctrl+Shift+P` (`⌘K` on macOS) to open the **Command Palette** and search by label, hostname, tag or kind of device. First letters are enough (`ppp` finds `prod-pg-primary`), and a typing mistake is forgiven. You can also type `user@host:port` directly into the palette for a quick connection.

- The first time you connect to a server, you are shown its **SHA-256 host-key fingerprint** to verify out-of-band before trusting it.
- Once trusted, a terminal tab opens. Tabs for `prod` hosts are highlighted with a distinct indicator to help prevent accidental commands.

### When a connection breaks

Acorn draws the way to the server and where it broke. A closed line means that the stop answered, a cross marks the stop that didn't work out, and a question mark means that Acorn can't tell.

After a connection drops, the same line stands above the terminal until you are back. Where a running session was cut nobody can tell, so the line shows question marks until a new try knows more.

## 4. Useful keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+K` | Open Command Palette / Quick Connect |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copy / Paste in terminal |
| `Ctrl+Shift+F` | Find in terminal output, and choose words that are always coloured |
| `Ctrl+Shift+K` | Clear the scrollback |
| `Ctrl` with `+`, `-` or `0` | Change the terminal font size |
| `Ctrl+L` (outside terminal) | Lock vault immediately |

## Old and small computers

Acorn runs on any 64-bit processor. Without a graphics chip, or with 2 GB of memory or less, it chooses a plainer way of drawing on Linux by itself: glass panels lose their blur, everything else stays. Set `WEBKIT_DISABLE_DMABUF_RENDERER=0` before starting it to refuse that, or `1` to always have it.

On a very old computer, **Appearance → Interface → Motion** set to **Off** helps most. `acorn-tui` needs no graphics at all.
