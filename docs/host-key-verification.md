# Host-Key Verification

SSH host-key verification protects you against man-in-the-middle (MITM) attacks and server impersonation. This client enforces strict verification on every connection, including every hop in a `ProxyJump` chain.

## First-seen hosts

When connecting to a host whose key is not yet in your vault or `~/.ssh/known_hosts`:

1. The connection pauses before authentication and displays the server's **key algorithm** and **SHA-256 fingerprint** (in OpenSSH `SHA256:...` format).
2. Verify the fingerprint out-of-band (for example, from your cloud console or by running `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` on the server).
3. Confirming saves the key into your encrypted vault and completes the connection.

## Host-key mismatch (hard block)

If a server presents a key that **does not match** the key recorded for that host and port:

- **The connection is immediately aborted.** There is no "connect anyway" button and no silent trust-on-first-use (TOFU) overwrite.
- A full-pane warning shows both the expected fingerprint(s) and the newly presented fingerprint.
- If the key change is unexpected, treat it as a potential attack and investigate before connecting.
- If you know the server was legitimately rebuilt or re-keyed, explicitly remove the old host-key entry from your vault (or `~/.ssh/known_hosts`), then reconnect and verify the new fingerprint.

## OpenSSH `known_hosts` interoperability

The client reads your existing `~/.ssh/known_hosts` file (read-only), including:

- Plain hostnames, wildcards (`*`, `?`), negations (`!`), and `[host]:port` entries
- Hashed entries (`|1|...`)
- `@revoked` markers (revoked keys are always rejected, even if listed elsewhere)
- `@cert-authority` markers

You can also import non-hashed entries from `~/.ssh/known_hosts` directly into your encrypted vault.

## Cryptographic defaults

- **Strict-KEX** (Terrapin mitigation) is enabled by default.
- Post-quantum hybrid key exchange (`mlkem768x25519-sha256`) is preferred when supported by the server.
- Legacy SHA-1 `ssh-rsa` signatures are disabled by default (`rsa-sha2-512` and `rsa-sha2-256` remain enabled).
- **SSH agent forwarding is off by default.** Prefer `ProxyJump` over agent forwarding so jump hosts never gain access to your agent.
