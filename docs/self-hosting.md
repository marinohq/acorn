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

The same with `acorn-tui`:

```sh
acorn-tui sync --server nas              # a server saved in the vault, or user@host[:port]
acorn-tui join --server you@nas.local    # on a new computer
```

Sync by itself never asks anything. The server's key has to be known, and the vault has to hold the password or key, or your SSH agent has to have it. A server that asks for a one-time code at every sign-in doesn't work for this.

## Example: a Raspberry Pi at home

You have a Raspberry Pi with the name `pi.home.example.net`, and you sign in as `alex`. A laptop and a desktop computer should share one vault.

1. **On the laptop,** save the host `pi` with the username `alex` and your key as credential. Connect once and check the fingerprint.
2. Open **Vault & sync → My own server**, choose `pi`, then **Sync now**. Turn on **Sync by itself**.
3. Look at what arrived, if you are curious. The files are encrypted:

   ```sh
   ssh alex@pi.home.example.net ls acorn-sync
   ```

4. **On the desktop computer,** start Acorn and choose **I already use Acorn on another computer → My own server**. Enter `alex@pi.home.example.net` and your password there.
5. Compare the fingerprint, then enter the master password of your vault. All hosts are there.
6. Turn on **Sync by itself** here too.

Outside your home, the Pi has to be reachable, for example through WireGuard, Tailscale or NetBird. Until then each computer works on its own and catches up later.

A copy of the Pi's files doesn't replace a backup. Make an [encrypted backup](vault-and-recovery.md#backups) now and then.

## Without a server: a tiny one in a container

The folder [`selfhost`](../selfhost) has one that only keeps files. It takes keys but no passwords, gives no shell and no tunnels, and needed about 2 MB of memory in our test.

1. In Acorn, open **Keychain**, choose **Create SSH key** and copy the public key.
2. Put it into `selfhost/compose.yaml` under `ACORN_KEYS`, one line per computer:

   ```yaml
   environment:
     ACORN_KEYS: |
       ssh-ed25519 AAAA... laptop
       ssh-ed25519 AAAA... desktop
   ```

3. Run `docker compose up -d` in that folder, or `podman compose up -d`.
4. `docker compose logs` shows the server's fingerprint. Compare it at the first connection.
5. In Acorn, save the server with the user `acorn` and port `2222`, and go on as above.

A new computer needs its own key on that list before it can join.

At home, you don't have to open it to the internet: a private network such as WireGuard, Tailscale or NetBird is enough.

## What the server can and can't do

- It **can't read** your hosts, keys, passwords or snippets. They are encrypted before they leave your computer. See [How Acorn encrypts](encryption.md).
- It **can't change** anything unnoticed, because every file is signed. If it puts the folder back to an older state, Acorn notices that the number of a computer went back, stops and asks, at the latest once no other computer brings anything new. If the file with that number is missing, Acorn says so.
- It **can hold back** news: some changes may not reach a computer, and one that joins could get an older state. It can't take a computer back behind what it already has.
- It **can see** the vault's name, how many items there are, their ids, kinds and sizes, and how often and when they change. It also sees how many computers sync, how often each wrote, and which one made a version, but not their names.
- It **can try passwords** against your vault, as anyone with a copy of the vault file can. Choose a long master password.
- It **can delete** the files or stop the sync. Your computers keep everything, and write it again.

Files there can only be read by your own user. Syncing is not a backup: a deletion reaches every computer. Make a [backup](vault-and-recovery.md#backups) now and then.

## Without any server

A folder that Syncthing, Nextcloud, iCloud Drive or Git keeps in step works as well. See [Sync and Mosh](sync-and-mosh.md).
