# Self-hosting your sync

Acorn has no cloud and no account. To keep several computers in step, it can use **any server you reach over SSH**: a NAS, a Raspberry Pi, a rented server. Nothing of Acorn is installed there, and there is no database, web page or certificate to look after.

## With a server you already have

### On the first computer

1. Save the server in Acorn, connect to it once and check its key.
2. Open **Vault & sync**, choose **My own server** and pick it.
3. Choose **Sync now**, then turn on **Sync by itself**.

The files go to `acorn-sync` in your home folder there, unless you name another folder.

### On another computer

1. Start Acorn and choose **I already use Acorn on another computer**.
2. Enter the server as `you@address`, and your password there. Leave the password empty if your SSH agent has the key.
3. Compare the server's key with the real one, then enter your master password.

In the terminal:

```sh
acorn-tui sync --server nas              # a server saved in the vault, or user@host[:port]
acorn-tui join --server you@nas.local    # on a new computer
```

Sync by itself never asks anything. The server's key has to be known, and the vault has to hold the password or key, or your SSH agent has to have it. A server that asks for a one-time code at every sign-in doesn't work for this.

## Without a server: a tiny one in a container

The folder [`selfhost`](../selfhost) has one that only keeps files. It takes keys but no passwords, gives no shell and no tunnels, and needed about 2 MB of memory in our test.

1. In Acorn, open **Keychain**, make a key and copy its public half.
2. Put it into `selfhost/compose.yaml` under `ACORN_KEYS`, one line per computer.
3. Run `docker compose up -d` in that folder, or `podman compose up -d`.
4. `docker compose logs` shows the server's fingerprint. Compare it at the first connection.
5. In Acorn, save the server with the user `acorn` and port `2222`, and go on as above.

A new computer needs its own key on that list before it can join.

At home, you don't have to open it to the internet: a private network such as WireGuard, Tailscale or NetBird is enough.

## What the server can and can't do

- It **can't read** your hosts, keys, passwords or snippets. They are encrypted before they leave your computer. See [How Acorn encrypts](encryption.md).
- It **can't change** anything unnoticed, because every file is signed. If it puts back an older state, Acorn stops and asks.
- It **can see** the vault's name, how many items there are, their ids, and how often and when they change.
- It **can try passwords** against your vault, as anyone with a copy of the vault file can. Choose a long master password.
- It **can delete** the files. Your computers keep everything and write it again.

Files there can only be read by your own user. Syncing is not a backup: a deletion reaches every computer. Make one now and then under **Vault & sync**.

## Without any server

A folder that Syncthing, Nextcloud, iCloud Drive or Git keeps in step works as well. See [Sync and Mosh](sync-and-mosh.md).
