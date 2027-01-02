# Sync and Mosh

## Folder sync

Acorn can keep several computers in step through a folder that something else already syncs: Syncthing, iCloud Drive, a Git repository or a network drive. Acorn writes encrypted files into it, and the other program carries them.

If you have a server you reach over SSH, you don't need another program: see [Self-hosting your sync](self-hosting.md). The rest of this page is true for both.

**On the first computer:** open **Vault & sync**, choose **A folder**, pick it with **Choose…** or type its path, and choose **Sync now**.

**On another computer:** start Acorn, choose **I already use Acorn on another computer**, then **A folder**, pick the same folder and enter your master password. In the terminal: `acorn-tui join /path/to/folder`.

After that, choose **Sync now** on either side, or turn on **Sync by itself** on each computer. Acorn then syncs at unlock, a few seconds after a change, and every minute while it is open and unlocked.

### What is synced

Hosts, groups, snippets, tunnels, trusted host keys, and **your keys and passwords**. Icons chosen from the list sync with their host. Looks, your own images and fonts, layout and other interface settings stay on each computer.

### Which computers take part

Under **Vault & sync → Sync**, **Computers** lists every computer that has written to the folder, with its name and when it last sent a change. `acorn-tui sync` prints the same list. A computer that only receives changes looks older than it is.

The name is the one your system has for the computer. It is stored encrypted, so only your own computers can read it. The list doesn't lock anybody out: if a computer was stolen, change the passwords and replace the keys that were in its vault.

If the file of a computer that synced before is not in the folder, Acorn says so below the list. That is normal after moving the folder, or while files still arrive. Otherwise somebody may have taken it away, to hide that they hold back changes. If you don't use that computer any more, choose **I don't use it any more** (`acorn-tui sync --forget-missing`), and Acorn stops mentioning it.

### What someone with access to the folder can see

- Every item is encrypted with your vault key. Your master password is needed to read any of it, so choose a strong one: the folder contains what is needed to try passwords against.
- The vault's name, the number of items, their ids, how often and when they changed, and how many computers write are readable. The names of the computers are not.
- Changed, swapped or added files are noticed and skipped.

### When things differ

- **Changed on both computers:** the later version keeps the item, and the other is put next to it as "… (other device)". It doesn't matter in which order the computers sync.
- **Deleted on one, changed on the other:** the change stays, unless whoever deleted it had already seen it.
- **Much deleted on another computer:** if at least five items and half of the vault would go, Acorn stops and asks first.
- **New master password or recovery key:** the other computers take it over with their next sync, and the old one stops opening the vault there. An old copy of the folder can still be opened with the old password.
- **The folder went back in time**, for example after restoring a backup: nothing is synced, automatic sync stops, and Acorn waits until you choose **Sync anyway** (`acorn-tui sync --accept-older`). Nothing on this computer is lost by that.

You can rename or move the folder. Folders written by a version of Acorn from before 24 December 2026 use an older format and are refused. Use an empty folder.

## Mosh

Mosh is another way to carry a terminal. It keeps it alive through sleep, Wi-Fi changes and packet loss. Turn on **Use Mosh** in the host editor.

On a Debian or Ubuntu server, this sets it up:

```sh
sudo apt install mosh
sudo ufw allow 60000:61000/udp    # only if you use ufw
```

- The server needs `mosh-server` installed and UDP ports 60000 to 61000 open.
- Acorn signs in over SSH first, with the same host-key check, then moves the terminal to encrypted UDP.
- If Mosh can't start, the session uses SSH and Acorn tells you why.
- Files and tunnels always use the SSH connection. If that drops, they stop, but the terminal continues.

Not supported yet: jump hosts, proxies, `acorn-tui`, and showing your typing before the server answers. As with any Mosh client, only the visible screen is kept in sync. Use tmux on the server for scrollback.
