# Vault and recovery

Your **vault** is one encrypted file on your computer. It holds your hosts, keys, passwords, snippets, tunnels and trusted server keys. The **master password** opens it. The **recovery key** opens it when you forgot the password.

## Forgot your password?

1. Choose **Forgot your password?** on the lock screen.
2. Enter the recovery key.
3. Choose a new master password, or **Not now**.

The recovery key stays valid. In the terminal, `acorn-tui change-password` accepts it too.

## How your vault is encrypted

The vault is encrypted on your computer with published, widely reviewed methods. [How Acorn encrypts](encryption.md) has the whole picture, connections included.

- **Key derivation:** Your master password is stretched with **Argon2id** using a random salt for each vault. The desktop app uses 64 MiB of memory and 3 rounds. Vaults below 19 MiB and 2 rounds are refused.
- **Key hierarchy:** The derived key is separated via **HKDF-SHA256** into a Key Encryption Key (KEK) that wraps a random 256-bit **Vault Key (VK)** using **XChaCha20-Poly1305**.
- **Item-level encryption:** Each item (host, credential, group, known host) is individually encrypted with **XChaCha20-Poly1305** using a fresh random 192-bit nonce and Associated Data (AAD) bound to the vault ID, item ID, item kind, schema version, and revision. Hostnames and usernames are encrypted too. Only ids, item types and timestamps stay readable.
- **No password hash stored:** A wrong master password fails authenticated decryption when unwrapping the Vault Key.

## Recovery key

When you create a vault, a random 256-bit **recovery key** is generated and shown in Crockford Base32 format. It wraps the same Vault Key in an independent slot.

- Store it offline in a secure place.
- If you forget your master password, you can unlock the vault with the recovery key and set a new master password.
- You can change the master password and make a new recovery key at any time under **Vault & sync → Master password and recovery key**. A new recovery key makes the old one useless for this vault. Your other computers take both over at their next sync.
- Copies made earlier, such as an old backup of the vault or of the sync folder, still open with the old password or recovery key. Delete the ones you don't need.
- **If you lose both the master password and the recovery key, nobody can open your vault.**

## Locking

- Lock it yourself with `Ctrl+Shift+L` (`⌘⇧L` on macOS).
- The vault locks by itself after 15 minutes without use. Change the time in **Vault & sync → Lock by itself**, from 1 minute to 8 hours. Locking closes every open session. After you unlock, **Open again** brings them back as new shells.
- It also locks when the computer sleeps. On Linux (with systemd) it locks when the screen locks too. Windows and macOS don't tell Acorn about the screen yet. One switch turns this off.
- Saved secrets stay in the part of Acorn written in Rust. They are not handed to the part that draws the window, and not written to logs.
- **What this can't do:** once the vault is open, malware that runs as your user can read memory or record your keys. Keep your system updated, encrypt your disk, and lock the vault when you step away.

## Separate vaults

Keep work and home apart, each with its own password. Work can stay locked while home is open.

1. Open **Vault & sync → Separate vaults → Other vaults**, or choose **Other vaults** on the lock screen.
2. Type a name under **New vault**, for example `Work`, and choose **Create in a new window**.
3. Choose a master password there. Save its recovery key too: every vault has its own.

- Next time, open it from the same place, or with `acorn --vault work`.
- Hosts, keys, snippets, trusted servers, workspaces and settings are separate. A host can't use a jump host or a key of another vault. On macOS, workspaces and settings are separate from macOS 14 on.
- Every open vault is an Acorn of its own and needs its own memory.
- Turn on [sync](sync-and-mosh.md) in each vault, with a different folder for each.
- To delete a vault, close its window and delete its folder: `~/.local/share/acorn-ssh/vaults/Work` on Linux and macOS, `%APPDATA%\acorn-ssh\vaults\Work` on Windows. This can't be undone.

## Keychain

**Keychain** holds what you sign in with, and the servers you trust. There are three kinds of credentials:

| Kind | What you enter |
|---|---|
| Private key | The key in the OpenSSH or PEM format, its passphrase if it has one, and a certificate if you have one |
| Password | The password |
| SSH agent | Nothing. The agent on your computer holds the key. It can be [your password manager's](tui-and-ssh-agent.md#sign-in-with-the-agent-of-your-password-manager) |

Each has a label, and a username if you want one. A credential can be used by many hosts, and its details list them under **Used by**.

Acorn checks a key before it saves it: whether the file is complete, and whether the passphrase opens it.

### Use a hardware security key

A security key such as a YubiKey keeps the secret part inside itself, so it can't be copied into the vault. Acorn signs in with it through the SSH agent of your computer:

1. Give the key to the agent: `ssh-add ~/.ssh/id_ed25519_sk`.
2. Edit the host and choose **System SSH agent** as its **Credential**.
3. Connect, and touch the security key when it blinks.

Both kinds work, `ed25519-sk` and `ecdsa-sk`. This is tested against OpenSSH with a simulated key, not yet with real hardware.

### Make a new key

1. Choose **Create SSH key** and give it a name. Acorn makes an Ed25519 key in your vault.
2. Copy the public key. This half is safe to share.
3. If you are connected to a server, choose it and then **Install on server**. Otherwise add the line to `~/.ssh/authorized_keys` there yourself.
4. Edit the host and choose the new key as its **Credential**.

To see the public half again, select the key and choose **Show public key**.

### From a password to a key

A key can't be guessed, and the server never sees its secret half. Acorn can move a server over for you:

1. Open **Vault & sync**. Under **Vault health** you find the servers that sign in with a saved password.
2. Choose **Switch to a key** beside one, and again in the dialog.

Acorn makes a key, adds its public half to `~/.ssh/authorized_keys` on the server, and signs in a second time with nothing but the key. Only if that works does the server use the key from now on. If anything fails, it keeps its password.

- Servers that share a password also share the new key. Each switches only when you say so.
- The password stays in your vault, and still works on the server. You may need it for `sudo`. To turn off password sign-in, set `PasswordAuthentication no` in the server's `/etc/ssh/sshd_config`. Before that, connect with the key and keep the session open, so you can't lock yourself out.
- To go back, edit the host and choose the password as its **Credential**.

| Acorn says | What it means |
|---|---|
| The server ignores the key because others may change your home folder | Run the `chmod` line that Acorn shows, on the server, and try again |
| The server doesn't accept the key by itself | It wants a second factor too, or its administrator keeps keys elsewhere or doesn't allow them |
| The key couldn't be put on the server | There is no normal shell, as on many routers, or the disk is full or read-only. Copy the public key from **Keychain** and add it in the way the device wants |

**An encrypted home folder** that only your password opens, such as with ecryptfs or systemd-homed, hides the key until you are signed in. Keep the password for such a server.

### Change or delete a credential

You can rename a credential, replace its secret, or delete it.

- **Replace the secret** when a password or key changed. Every host that uses the credential gets the new one.
- **Before deleting**, Acorn names the hosts that use the credential. They need another way to sign in afterwards.
- Removing a key here doesn't remove it from your servers. Delete its line from `~/.ssh/authorized_keys` there.

### SSH certificates

If your organisation signs SSH keys, add the private key and paste the text of its `-cert.pub` file under **Certificate**. Acorn checks that the two belong together. When a certificate expires, you need the new one from whoever signs them.

## Vault health

**Vault & sync → Vault health** looks for weak spots, such as:

- servers that sign in with a password and could [use a key](#from-a-password-to-a-key), and passwords that no server uses any more
- a weak password, or a private key without a passphrase
- a production host with its paste question off, or with clipboard access on
- a credential or jump host that no longer exists, and jump hosts that lead in a circle

`acorn-tui health` does the same in the terminal.

## Backups

A backup is one file, encrypted in the [age](https://age-encryption.org) format with a passphrase you choose. Syncing doesn't replace it, because a deletion reaches every computer.

**Make one:** open **Vault & sync → Encrypted backup → Export**, enter where to keep it or pick the place with **Choose…**, then the passphrase twice and your master password.

**Get it back:** choose **Restore**, pick the file with **Choose…**, and enter the passphrase. Items that are newer in your vault stay. If both sides differ, the older version is put next to the newer one as "… (from backup)".

- The passphrase needs at least 8 characters. Without it nobody can open the backup, so don't keep it only in this vault.
- The master password is asked because a backup holds every key and password. If you forgot it, set a new one with the recovery key first.
- Keep the file and its passphrase in different places.
- A backup can be up to 64 MB.

To write your hosts to a readable file without any secrets, [export an ssh_config](command-line.md#import-and-export-hosts).
