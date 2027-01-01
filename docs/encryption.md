# How Acorn encrypts

Every method here is published and widely reviewed. Acorn invents none of its own.

## At a glance

| Where | What protects it |
|---|---|
| Everything in the vault | XChaCha20-Poly1305, 256-bit key, a new random 192-bit nonce every time |
| Master password to key | Argon2id: 64 MiB of memory, 3 rounds, 4 lanes, a random salt per vault |
| Separate keys for separate jobs | HKDF-SHA256 |
| Sync, through a folder or your server | The items stay encrypted as in the vault, and every file is signed with HMAC-SHA256 |
| Backups | The [age](https://age-encryption.org) format, with a passphrase |
| SSH connections | Agreed with each server, see below |
| Mosh sessions | AES-128-OCB3, which the Mosh protocol fixes. The key travels over SSH |

## The vault

1. Argon2id turns your master password into a key. It needs a lot of memory on purpose, which makes guessing on graphics cards expensive. A vault made with less than 19 MiB and 2 rounds is refused.
2. That key opens the **vault key**, 256 random bits. The recovery key opens the same one.
3. The vault key encrypts every item by itself. Each one is tied to its vault, its id, its kind and its revision, so nobody can swap two of them or put an old one back in place of a new one without being noticed.

There is no password hash. A wrong password simply opens nothing.

[Vault and recovery](vault-and-recovery.md) says what stays readable, and what this can't protect against.

## SSH connections

Acorn offers these, best first, and the server picks from them:

| | Offered |
|---|---|
| Key exchange | ML-KEM-768 with X25519, then sntrup761 with X25519, then X25519, then Diffie-Hellman with SHA-256 |
| Encryption | AES-256-GCM, AES-256/192/128-CTR, ChaCha20-Poly1305 |
| Integrity, for AES-CTR | HMAC-SHA2-512 and HMAC-SHA2-256, encrypt-then-MAC first |

- **Against future quantum computers:** ML-KEM-768 with X25519 protects recorded traffic from being opened later. It needs OpenSSH 9.9 or newer. OpenSSH 9.0 to 9.8, as in Debian 12 and Ubuntu 24.04, protects it with sntrup761 instead. Older servers get X25519.
- **See it yourself:** click **Host key verified** at the bottom of the window while connected. Acorn shows how this connection is protected.
- **Refused:** host keys signed with SHA-1 (`ssh-rsa`). RSA keys with SHA-2 work.
- **Terrapin:** strict key exchange is offered, which closes that attack when the server has it too. For older servers, AES comes first, as the attack needs ChaCha20-Poly1305. Only an older server that offers nothing else is still open to it: somebody on the line could remove the first message, a list of extensions. Acorn says so under **Host key verified**.

## Is there something better?

We looked at this on 31 December 2026, and at what NordVPN uses.

| | What it is good at | Why the vault doesn't use it |
|---|---|---|
| **XChaCha20-Poly1305** | Random nonces are safe, and it is fast without special hardware, so also on old computers and small boards | *This is what we use* |
| AES-256-GCM | Very fast on processors with AES instructions | Its 96-bit nonce is short for random choice, and a repeated one is a disaster. Slow or leaky without those instructions |
| AES-256-GCM-SIV | Forgives a repeated nonce | Solves a problem that 192-bit random nonces don't have |
| AEGIS-256 | Faster still with AES instructions. [RFC 10032](https://www.rfc-editor.org/info/rfc10032/), September 2026, informational | New, few reviewed Rust versions, and no gain for items of a few kilobytes |

All of them use 256-bit keys, which nobody can try out, quantum computers included. The weakest point of any vault is the master password, and there Argon2id matters far more than the cipher.

**NordVPN** describes ChaCha20-Poly1305 for NordLynx, which builds on WireGuard, and AES-256 for its other protocols. Reports say that it has added ML-KEM for post-quantum protection. Acorn uses ML-KEM for connections as well, and the same cipher family for storage, in the variant with the longer nonce. A VPN protects traffic on its way, while a vault protects data at rest, so the two don't replace each other.
