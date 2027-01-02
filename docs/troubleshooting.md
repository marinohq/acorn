# Troubleshooting

## A connection fails

Acorn keeps the error on the screen and draws the way to the server. A cross marks the place that failed, and a question mark means that Acorn can't tell. **Try again** and **Edit host** are right there.

![A failed connection with the route, the error and what to do](assets/connect-failed.webp)

| The message says | What it means | What to do |
|---|---|---|
| Name lookup failed, no such host | No server has this name | Check the hostname for typos. Connect to the VPN if the name only exists there |
| Connection refused | The computer answered, but nothing listens on this port | Check the port. Check that the SSH server runs |
| Timed out | Nothing answered | Check that the server is on and the address is right. Look for a firewall or a missing VPN |
| No route, unreachable, network is down | Your computer can't reach that network | Check your own connection or VPN |
| Authentication failed, permission denied | The server didn't accept the sign-in | Check the username first, then the key or password |
| Agent keys were tried | The server gave up before the right key came up | Choose one key or password for this host instead of **System SSH agent** |
| Invalid key material | The saved key can't be used | Add the key again in **Keychain**, or choose another one |
| No common algorithm | The server only offers encryption that is no longer safe | Update the SSH server. Acorn doesn't connect |
| Connection reset or closed | The server hung up | Wait a few minutes. It may be busy, or block you after too many tries |
| ProxyJump cycle detected | Two hosts are each other's jump host | Remove one of them in the host editor |

To check the server's side, sign in another way, such as its console, and run:

```sh
systemctl status ssh        # sshd on Fedora, RHEL and Arch
sudo ss -tlnp | grep ssh    # the port it listens on
sudo journalctl -u ssh -n 50
```

### Permission denied, but the key is right

1. In **Keychain**, choose the key and then **Show public key**.
2. Check that this line is in `~/.ssh/authorized_keys` on the server, for the user you sign in as.
3. Check the permissions there. OpenSSH ignores the file if others can write to it:

```sh
chmod 700 ~/.ssh
chmod 600 ~/.ssh/authorized_keys
```

### Host key verification failed

The server showed another key than the one Acorn knows. It was reinstalled, the address now belongs to another machine, or somebody is in between. Acorn doesn't connect until you decide.

1. Find out why the key changed. Ask whoever runs the server if you don't know.
2. Compare the new fingerprint with the real one. On the server's console:

   ```sh
   ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
   ```

3. If it is right, choose **Remove old key from vault** and connect again.

If the block comes back, the old key is in the file of OpenSSH, which Acorn reads but never changes. Remove it there:

```sh
ssh-keygen -R web1.example.com
ssh-keygen -R '[web1.example.com]:2222'    # with another port
```

## The vault

### I forgot the master password

1. Choose **Forgot your password?** on the lock screen and enter your recovery key.
2. Choose a new master password.

The recovery key stays valid. Without the password and without the recovery key, nobody can open the vault.

### Newer version of Acorn

"This vault was last used by a newer version of Acorn" means that another copy of Acorn, or `acorn-tui`, is newer than this one. Update this one.

## Updates

**Appearance → About → Look for an update** asks GitHub for a newer version. Acorn never does that by itself.

| What it says | What to do |
|---|---|
| This Acorn can't replace itself | You installed a `.deb` or `.rpm`, or built it yourself. Update it the same way, or download the new package from the [releases page](https://github.com/marinohq/acorn/releases) |
| This build can't update itself | It was built without the key that updates are checked with. Use the releases page |
| This file was not signed by Acorn's maintainers as this version | The download was damaged or changed on the way. Nothing was installed. Try once more; if it says so again, please [report it](../SECURITY.md) |
| Acorn could not replace itself | Your user may not write where Acorn is, or the disk is full. The old version stays. Move Acorn to a folder of your own, or install the new version by hand |
| Nothing, but Acorn doesn't start after an update | The computer stopped in the middle of it. Download Acorn again from the releases page. Your vault is not part of it, and is safe |
| Acorn is open in another window or terminal too | Close the other windows of Acorn, and `acorn-tui` in every terminal. They would lose their program |

### The vault keeps locking

It locks after 15 minutes without use, and when the computer sleeps. Change this under **Vault & sync → Lock by itself**.

## Sync

| What happens | What to do |
|---|---|
| The folder is older than last time | Somebody restored an old copy, or your sync program is behind. Wait for it. If the old state is meant, choose **Sync anyway** |
| Many items would be deleted | Check on the other computer whether that was meant. If so, choose **Delete them here too** |
| The folder has another format | Use the same version of Acorn everywhere, and an empty folder |
| The folder belongs to a different vault | Choose another folder. Two vaults can't share one |
| It couldn't be written | Check the free space and permissions. Acorn tries again at the next sync |
| Your own server refuses to sync by itself | Connect to it once and check its key. Save its password or key in the vault. A server that always asks for a one-time code doesn't work for this |

Nothing on this computer is lost while Acorn waits for you. More in [Sync](sync-and-mosh.md#when-things-differ).

## The terminal

- **No jumps between commands, no notices for long commands:** the shell on the server has to mark its prompt. Fish does. See [Commands](terminal.md#commands).
- **An environment variable doesn't arrive:** the server has to allow it with `AcceptEnv` in `/etc/ssh/sshd_config`.
- **Mosh falls back to SSH:** the message says why. Most often `mosh-server` is missing or UDP ports 60000 to 61000 are closed. Mosh doesn't work with jump hosts or a proxy.
- **Programs end when the connection drops:** turn on **Keep programs running in tmux** for the host.

## Tunnels

- **The tunnel doesn't start:** another program may use the port on this computer. Make a new tunnel with another **Port here**.
- **It starts, but nothing answers:** the target is seen from the server, not from you. `127.0.0.1` there means the server itself.

## Slow computers

1. Set **Appearance → Interface → Motion** to **Off**.
2. In **Appearance → Terminal**, lower the **Scrollback**, and try with **Draw with the graphics chip** off.
3. Choose a look without glass.
4. Use [`acorn-tui`](tui-and-ssh-agent.md), which needs no graphics at all.

On Linux, Acorn chooses a plainer way of drawing by itself when there is no graphics chip or little memory. If the window stays empty or flickers, try this once:

```sh
WEBKIT_DISABLE_DMABUF_RENDERER=1 acorn
```

`0` instead of `1` refuses the plainer way.

## Acorn doesn't start on Linux

A message such as ``version `GLIBC_2.35' not found`` means that your system is older than Ubuntu 22.04, Debian 12 or Fedora 37. Acorn needs one of these or a newer one; `ldd --version` shows the version you have.

## Report a bug

1. Open **Appearance → About**. **For a bug report** copies the version and your system, and nothing that says who you are.
2. If Acorn crashed, its note is on the same page. Read it, then copy it.
3. Open an [issue](https://github.com/marinohq/acorn/issues) and say what you did, what happened, and what you expected. Leave out passwords, keys and real server names.

Report a security problem [privately](../SECURITY.md) instead.

## Questions

**Do I need an account?**
No. There is none, and every feature is free.

**Can I use Acorn on several computers?**
Yes, through [your own server](self-hosting.md) or [a folder](sync-and-mosh.md) that is already kept in step.

**Is sync a backup?**
No. A deletion reaches every computer. Make a [backup](vault-and-recovery.md#backups) now and then.

**Where is my vault?**
In one encrypted file. [Installers and packaging](packaging.md#where-your-data-lives) lists the place for each system.

**Does Acorn change my `~/.ssh` folder?**
No. Acorn reads `config` and `known_hosts` there and writes neither.

**Can I use Acorn and OpenSSH side by side?**
Yes. [Export your hosts](command-line.md#import-and-export-hosts) for `ssh`, and use the [built-in agent](tui-and-ssh-agent.md#built-in-ssh-agent) for the keys.

**Which software by others is inside?**
**Appearance → About → Show licences** lists all of it with its licences.

**Is there an app for phones?**
Not yet. See [Mobile](packaging.md#mobile).
