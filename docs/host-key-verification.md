# Host-key verification

Every SSH server has a **host key** that proves which server it is. Its short form is the **fingerprint**, such as `SHA256:` followed by 43 characters. Acorn checks the key at every connection and for every jump host on the way. That is how you notice when somebody pretends to be your server.

## The first connection

When Acorn doesn't know the server's key yet, it stops before you sign in and shows the key's type and fingerprint.

1. Get the real fingerprint another way, for example from the console of your cloud provider, or from whoever runs the server. On the server itself:

   ```sh
   ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
   ```

2. Compare the two. If Acorn shows another type of key, such as RSA, look at the file for that type.
3. If they are the same, choose **Trust and connect**. The key is saved in your vault.

## The key changed

If a server shows a key that **does not match** the one saved for its address and port:

- **The connection ends at once.** There is no "connect anyway" button, and the saved key is never replaced silently.
- A warning shows the expected fingerprint and the new one.
- If you didn't expect this, treat it as a possible attack and find out why first.
- If you know that the server was reinstalled, choose **Remove old key from vault**, connect again and check the new fingerprint.

In the terminal:

```sh
acorn-tui known-hosts rm web1.example.com
```

If the old key is in `~/.ssh/known_hosts`, the block stays until you remove it there too: `ssh-keygen -R web1.example.com`.

You find all trusted keys in **Keychain**, with **Forget this key** for each.

### When the server tells Acorn first

Servers with OpenSSH can announce a new host key while they still use the old one. In the desktop app you then see, for example:

> web1 is getting a new host key, and proved that it is its own.

- **Remember key** saves it. When the server changes over, Acorn already knows it and nothing stops you.
- Close the message if you aren't sure. Acorn asks again at the next connection.
- Once the server no longer has the old key, Acorn offers **Forget old key**. That matters if somebody may have a copy of it.

Acorn never adds or removes a key by itself. It asks only if the saved key opened this connection and the server proved that it has the new one. It doesn't ask for servers that you trust through a certificate authority or a wildcard. If a server still has a key that you revoked, Acorn warns you.

**If you run the server:** add the new key as a second `HostKey` line in `/etc/ssh/sshd_config` **below** the old one and reload `sshd`. Remove the old line once everybody has connected.

`acorn-tui` doesn't ask about announced keys yet, but uses those that you saved in the app.

## OpenSSH `known_hosts`

Acorn and `acorn-tui` also read your `~/.ssh/known_hosts` at every connection and never change it.

The desktop app understands:

- Plain hostnames, wildcards (`*`, `?`), negations (`!`), and `[host]:port` entries
- Hashed entries (`|1|...`)
- `@revoked` markers (revoked keys are always rejected, even if listed elsewhere)
- `@cert-authority` markers: a server with a valid certificate from that authority is accepted

**From ~/.ssh/config** under **Hosts → Import hosts** copies the entries into your vault. Hashed and negated entries can't be copied. The desktop app still checks them in the file.

## Other defaults

- Strict key exchange is offered, which closes the Terrapin attack when the server has it too. With older servers, AES comes first, because the attack needs ChaCha20-Poly1305.
- The post-quantum key exchange `mlkem768x25519-sha256` comes first when the server has it.
- Old `ssh-rsa` signatures with SHA-1 are refused. RSA keys with SHA-2 work.
- **SSH agent forwarding is off.** Use a [jump host](tunnels-and-proxyjump.md#jump-hosts) instead, so that the server in between never gets access to your agent.

[How Acorn encrypts](encryption.md#ssh-connections) has the full list.
