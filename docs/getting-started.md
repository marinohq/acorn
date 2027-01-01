# Getting started

Acorn is an SSH client: it opens terminals on other computers, copies files and forwards ports. Your hosts, keys and passwords stay on your computer in an encrypted file, the **vault**. There is no account.

This page takes you from the first start to the first connection.

## 1. Create a vault

1. Enter a **vault name**, for example `Personal` or `Work`.
2. Choose a **master password** and type it twice. It needs at least 8 characters. Four or more random words are a good choice.
3. Choose **Create vault**. Acorn shows your **recovery key** once. Save it outside this computer, for example on paper.
4. Confirm that you saved it, and continue.

Nobody can reset the password for you. If you lose both the password and the recovery key, the vault can't be opened. More in [Vault and recovery](vault-and-recovery.md).

**You use Acorn on another computer already?** Choose **I already use Acorn on another computer** instead. See [Self-hosting your sync](self-hosting.md#on-another-computer).

## 2. Add your servers

If you use OpenSSH, choose **Import ~/.ssh/config & known_hosts** during the first start, or later under **Hosts → Import hosts**. Your files are only read.

To add one by hand, choose **New host** on the Hosts page, or **+** in the sidebar:

| Field | Example |
|---|---|
| Hostname | `web1.example.com` |
| Username | `alex` |
| Credential | **System SSH agent**, or **New credential** for a key or password |
| Environment | `prod`, if a mistake there would hurt |

- [Hosts and groups](hosts-and-groups.md) explains every field.
- [Coming from another app](importing.md) covers PuTTY, KiTTY, MobaXterm, WindTerm, Termius, Tailscale and NetBird.

### What a host can do when it connects

In the host editor, **Run after connecting** types a command into the new shell. It is not used together with tmux. A tunnel can start with its host too: choose that when you create the tunnel.

After the first connection Acorn asks the server which system it runs, to show the right icon. It only reads `/etc/os-release` and `uname`. A tag such as `debian` overrules the answer.

### The map

**Hosts** has four layouts: **Map**, **Network**, **List** and **Grid**. The map sorts your servers by the way that leads to them:

- **A ring** is a jump host or a proxy that the connection goes through.
- **A dot** is only a name: a group, or **Direct**. Nothing stands in between.

Click a stop to fold it. With more than 40 servers the ways start folded, except those you have a session on. The search box filters the map. Arrow up and down walk through it, arrow left and right fold and open a stop.

The map shows only what Acorn already knows: open sessions, when you last connected, and the delay of a slow connection you are typing on. It never contacts your servers to find out more.

## 3. Connect

Choose a server and **Connect**. Or press `Ctrl+Shift+P` (`⌘K` on macOS) for the **command palette**, type part of its name and press `Enter`. You can also type an address there, such as `alex@192.0.2.10:2222`, without saving a host.

**The first time**, Acorn shows the server's **fingerprint**, a short code that identifies it. Compare it with the real one, then choose **Trust and connect**. [Host-key verification](host-key-verification.md) says where to find the real one.

**If the server asks** for a password or a one-time code, a window opens for it. You can save the password in your vault there.

![Connecting through a jump host](assets/connecting.webp)

### When a connection breaks

Acorn draws the way to the server and where it broke. A closed line means that the stop answered, a cross marks the stop that didn't work out, and a question mark means that Acorn can't tell.

After a connection drops, the same line stands above the terminal until you are back. Where a running session was cut nobody can tell, so the line shows question marks until a new try knows more.

[Troubleshooting](troubleshooting.md#a-connection-fails) explains each message.

## 4. Useful keyboard shortcuts

| Action | Linux, Windows | macOS |
|---|---|---|
| Command palette | `Ctrl+Shift+P` | `⌘K` |
| Copy, paste in the terminal | `Ctrl+Shift+C`, `Ctrl+Shift+V` | `⌘C`, `⌘V` |
| Find in the terminal | `Ctrl+Shift+F` | `⌘F` |
| Split to the right | `Ctrl+Shift+D` | `⌘D` |
| Next tab | `Ctrl+Tab` | `⌘⇧]` |
| Lock the vault | `Ctrl+Shift+L` | `⌘⇧L` |

All of them are in [Keyboard shortcuts](keyboard-shortcuts.md).

**The command palette finds nearly everything**, so it is the one to remember. Type a few letters of:

| You want | For example |
|---|---|
| A server, or an address you haven't saved | `web1`, `alex@192.0.2.10` |
| To change a server, or see its files | `edit nas`, `files nas` |
| A setting | `font size`, `backup`, `auto-lock` |
| A snippet, or a command you typed earlier on this server | `journalctl` |
| A closed tab | `reopen` |

## 5. Where to go next

- Reach a database behind another server: [Tunnels and jump hosts](tunnels-and-proxyjump.md)
- Copy files and save commands: [Files and snippets](sftp-and-snippets.md)
- Get more out of the terminal: [The terminal](terminal.md)
- Use a second computer: [Self-hosting your sync](self-hosting.md)

## Old and small computers

Acorn runs on any 64-bit processor. Without a graphics chip, or with 2 GB of memory or less, it chooses a plainer way of drawing on Linux by itself: glass panels lose their blur, everything else stays. Set `WEBKIT_DISABLE_DMABUF_RENDERER=0` before starting it to refuse that, or `1` to always have it.

On a very old computer, **Appearance → Interface → Motion** set to **Off** helps most. `acorn-tui` needs no graphics at all.
