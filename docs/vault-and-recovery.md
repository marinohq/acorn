# Vault Security and Recovery Keys

## How your vault is encrypted

Every vault is encrypted locally using modern, vetted cryptographic primitives. [How Acorn encrypts](encryption.md) has the whole picture, connections included.

- **Key derivation:** Your master password is stretched with **Argon2id** using a random salt for each vault. The desktop app uses 64 MiB of memory and 3 rounds. Vaults below 19 MiB and 2 rounds are refused.
- **Key hierarchy:** The derived key is separated via **HKDF-SHA256** into a Key Encryption Key (KEK) that wraps a random 256-bit **Vault Key (VK)** using **XChaCha20-Poly1305**.
- **Item-level encryption:** Each item (host, credential, group, known host) is individually encrypted with **XChaCha20-Poly1305** using a fresh random 192-bit nonce and Associated Data (AAD) bound to the vault ID, item ID, item kind, schema version, and revision. Even hostnames and usernames are encrypted on disk—only IDs, item types, and timestamps remain plaintext for storage.
- **No password hash stored:** A wrong master password fails authenticated decryption when unwrapping the Vault Key.

## Recovery key

When you create a vault, a random 256-bit **recovery key** is generated and shown in Crockford Base32 format. It wraps the same Vault Key in an independent slot.

- Store it offline in a secure place.
- If you forget your master password, you can unlock the vault with the recovery key and set a new master password.
- You can change the master password and make a new recovery key at any time under **Vault & sync**. A new recovery key makes the old one useless for this vault. Your other computers take both over at their next sync.
- Copies made earlier, such as an old backup of the vault or of the sync folder, still open with the old password or recovery key. Delete the ones you don't need.
- **Important:** If you lose both your master password and your recovery key, your vault data cannot be recovered.
- You can rotate your recovery key at any time while the vault is unlocked.

## Auto-lock and threat boundaries

- The vault locks by itself after 15 minutes without use. Change the time in **Vault & sync → Lock by itself**, from 1 minute to 8 hours. Locking closes every open session.
- It also locks when the computer sleeps. On Linux (with systemd) it locks when the screen locks too. Windows and macOS don't tell Acorn about the screen yet. One switch turns this off.
- Secrets are kept in the Rust core and are not exposed to the UI webview or written to logs.
- **Limitation:** Once a vault is unlocked, malware running as your OS user account can read process memory or capture keystrokes. Keep your OS patched, use full-disk encryption, and lock your vault when stepping away.

## Encrypted backups

You can export a vault backup at any time. Backups are encrypted by default using the **age** format with a passphrase you choose.

- Exporting asks for your master password, because a backup holds every key and password. If you forgot it, set a new one with the recovery key first.
- Empty passphrases are never accepted for encrypted backups.
- Store the backup file and its passphrase separately.
- Plaintext export is disabled by default and requires explicit confirmation because it writes decrypted secrets to disk.

## SSH certificates

If your organisation signs SSH keys, add the private key in **Keychain** and paste the text of its `-cert.pub` file under **Certificate**. Acorn checks that the two belong together. An expired certificate has to be replaced with a new credential.
