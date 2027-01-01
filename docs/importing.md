# Coming from another app

You can bring your servers from OpenSSH, PuTTY, KiTTY, MobaXterm, WindTerm, Termius, Tailscale and NetBird, or from any table. Open **Hosts → Import hosts** in the desktop app.

| You come from | Choose | What Acorn reads |
|---|---|---|
| OpenSSH | **From ~/.ssh/config** | Your existing configuration |
| PuTTY, KiTTY | **From another app** | A `.reg` file |
| MobaXterm | **From another app** | A `.mxtsessions` file |
| WindTerm | **From another app** | Its `user.sessions` file |
| Termius, or a spreadsheet | **From another app** | A `.csv` file |
| Tailscale, NetBird | **From Tailscale or NetBird** | The program on this computer |

Acorn shows what it found before it saves anything. Hosts you already have, with the same address, port and username, are skipped.

## OpenSSH

Acorn reads `Host`, `HostName`, `User`, `Port`, `IdentityFile`, `ProxyJump` and `Include`. Your file is never changed.

For example, this becomes two hosts, and `db1` goes through `bastion`:

```text
Host bastion
    HostName bastion.example.com
    User alex

Host db1
    HostName 10.0.0.12
    User dba
    ProxyJump bastion
```

- **Keys:** if the file names private keys, Acorn offers to add them to the vault afterwards. Keys with a passphrase are not imported this way. Add them under **Keychain → New credential**, where you can enter the passphrase.
- **Skipped:** `Match` blocks and options that Acorn doesn't use, such as `ProxyCommand`. You get a list of them.
- **Trusted servers:** the keys in `~/.ssh/known_hosts` are imported at the same time. See [Host-key verification](host-key-verification.md#openssh-known_hosts).

## PuTTY and KiTTY

PuTTY keeps its sessions in the Windows registry. Export them in a command prompt on that computer:

```bat
reg export HKCU\Software\SimonTatham\PuTTY\Sessions putty.reg
```

For KiTTY, export `HKCU\Software\9bis.com\KiTTY\Sessions` instead. Then choose the file under **From another app**. Sessions that aren't SSH are skipped.

**Keychain** takes private keys in the OpenSSH or PEM format. If yours is a `.ppk` file, open it in PuTTYgen, choose **Conversions → Export OpenSSH key**, and add the result.

## MobaXterm

Export your sessions from MobaXterm to a `.mxtsessions` file, then choose it under **From another app**.

## WindTerm

WindTerm keeps its sessions in `.wind/profiles/default.v10/terminal/user.sessions`, inside the folder where its profiles are. Choose that file under **From another app**. It is only read, never changed.

Shells of the computer itself are left out, and so are sessions that aren't SSH. WindTerm stores sign-in details encrypted for itself, so add usernames and passwords in Acorn.

## Termius, or any table

Export your hosts as CSV, or make a table yourself. The only column you need is the host:

```csv
label,hostname,port,username,group,tags
Web 1,web1.example.com,22,deploy,Production,"web,ubuntu"
NAS,192.0.2.20,2222,admin,Home,storage
```

Commas, semicolons and tabs work as separators. Acorn also understands other common column names, such as `address` or `ip` for the host and `user` for the username.

## What happens to folders, passwords and keys

- **Folders and groups become tags**, in small letters and with dashes for spaces. To share settings between hosts, put them in a [group](hosts-and-groups.md#groups) afterwards.
- **Passwords and keys in these files are not imported.** Acorn says how many it left out. Add them in the Keychain, or let Acorn save a password when you first sign in.
- **Delete the export file** when you are done, because it may hold passwords that anyone can read.

Acorn looks for such files in Downloads, Desktop, Documents and your home folder. For any other place, use **Choose…** or type the path. A file can be up to 8 MB.

## A message somebody sent you

Your provider or a colleague sent you the login in an email or a chat, for example:

```text
IP: 192.0.2.10
User: root
Password: Xk9#mQ2v
```

1. Copy the whole message.
2. Choose **Hosts → Import hosts → From a copied message**.
3. Check what Acorn found, give the server a **Label**, and choose **Add 1 host**.

- Acorn never connects by itself. Check that you know who sent the message: a server gets the password you sign in with.
- A password is taken only if it is clearly one: after `Password:` or a similar word, with nothing behind it. Otherwise Acorn asks when you connect. It isn't shown in the window.
- **Clear the clipboard afterwards** empties the clipboard. Your clipboard history and the chat may still have the password. So [make a key](vault-and-recovery.md#make-a-new-key) soon, install it on the server, and change the password there.

English and Arabic messages are understood, also several servers in one message.

## Tailscale and NetBird

**From Tailscale or NetBird** asks the Tailscale or NetBird program on this computer for the other computers in your network. You choose which ones to add. Phones are left out.

## Go back

**Vault & sync → Generate ssh_config** writes your hosts in the format of OpenSSH, without secrets. In a terminal, use [`acorn-tui export-config`](command-line.md#import-and-export-hosts).
