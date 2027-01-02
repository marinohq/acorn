# Command line

`acorn-tui` is the terminal app of Acorn, and also a command you can use directly. It works with the same vault as the desktop app. Each command that opens the vault asks for your master password.

```sh
acorn-tui               # the browser with your hosts
acorn-tui help          # all commands
```

This page lists the commands. For the browser itself, see [The terminal app](tui-and-ssh-agent.md).

## Connect

```sh
acorn-tui connect web1                        # the label of a saved host
acorn-tui connect alex@192.0.2.10:2222        # a host you didn't save
acorn-tui connect ssh://alex@web1.example.com
acorn-tui connect '[2001:db8::10]:2222'       # IPv6 with a port
acorn-tui connect --address 100.64.0.7 nas    # another saved address of the host
```

The id of a host works too. At the first connection you see the server's fingerprint and answer `yes` or `no`. When the session ends, `acorn-tui` ends with the exit code of the remote shell.

## Import and export hosts

```sh
acorn-tui import-config                       # reads ~/.ssh/config
acorn-tui import-config ./work-servers.conf   # reads another file
```

Private keys and `known_hosts` are not imported here. The desktop app can do both.

```sh
acorn-tui export-config > ~/.ssh/acorn_config
```

This writes your hosts in the format of OpenSSH, without passwords or keys. To use it with `ssh`, `scp` or `rsync`, add this as the first line of `~/.ssh/config`:

```text
Include acorn_config
```

Spaces in a label become dashes, so the host "Web server" is `ssh Web-server`.

## Trusted host keys

```sh
acorn-tui known-hosts                          # list them
acorn-tui known-hosts rm web1.example.com      # forget one
acorn-tui known-hosts rm web1.example.com:2222 # the one on another port
```

Forget a key only when you know why it changed. See [Host-key verification](host-key-verification.md).

## Sync

```sh
acorn-tui sync ~/Sync/acorn                   # through a folder
acorn-tui sync --server nas                   # through a server saved in the vault
acorn-tui sync --server you@nas.example.net backups/acorn   # in this folder there
```

If Acorn stops and asks, read the message first. Then, if it is what you want:

```sh
acorn-tui sync --accept-older ~/Sync/acorn      # the folder is older than last time
acorn-tui sync --accept-deletions ~/Sync/acorn  # another computer deleted many items
```

If it says that the files of other computers are missing, and you don't use those any more:

```sh
acorn-tui sync --forget-missing ~/Sync/acorn
```

On a computer that has no vault yet:

```sh
acorn-tui join ~/Sync/acorn
acorn-tui join --server you@nas.example.net:2222
```

See [Self-hosting your sync](self-hosting.md) and [Sync through a folder](sync-and-mosh.md).

## SSH agent

An SSH agent holds keys so that other programs can sign in with them. This one serves the private keys in your vault. It isn't available on Windows.

```sh
acorn-tui agent                               # prints a line that starts with "export"
acorn-tui agent --socket /run/user/1000/acorn-agent.sock
```

It runs until you press `Ctrl+C`. Paste the printed line into another terminal, and use the keys there:

```sh
export SSH_AUTH_SOCK=/run/user/1000/acorn-agent.sock
git clone git@git.example.com:team/app.git
```

## Vault

```sh
acorn-tui health                # look for weak spots
acorn-tui change-password       # asks for the present password or the recovery key
acorn-tui new-recovery-key      # the old recovery key stops working
```

Passwords are never taken from the command line, because other programs could read them there.

## Use another vault

Put `--vault` before the command:

```sh
acorn-tui --vault /media/usb/work.db connect web1
```

Or set it for every command, which the desktop app follows too:

```sh
export ACORN_VAULT_DB=/media/usb/work.db
```

If the file doesn't exist, most commands create a new vault there.

A [separate vault](vault-and-recovery.md#separate-vaults) of the desktop app has a folder with its name:

```sh
acorn-tui --vault ~/.local/share/acorn-ssh/vaults/Work/vault.db connect web1
```

## Extensions

```sh
acorn-tui check-extension ./my-tools.json
```

This checks the file and lists every command it could run. It needs no vault. See [Extensions](building-plugins.md).
