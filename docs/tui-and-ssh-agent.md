# The terminal app and the SSH agent

## The terminal app

`acorn-tui` is Acorn without a window. It uses the same vault, the same host-key checks and the same SSH code as the desktop app, and little memory.

```sh
acorn-tui
```

![Unlocking the vault, choosing a theme, searching, the list of keys, options, and connecting to a server](assets/tui-demo.gif)

It has four pages: **Hosts**, **Snippets**, **Tunnels** and **Health**. You connect from Hosts. The others only show what is in your vault; run snippets and start tunnels in the desktop app.

The keys you need most:

| Key | What it does |
|---|---|
| `↑` `↓` or `k` `j` | Move through the list |
| `/` | Search. `Enter` keeps the result, `Esc` shows everything again |
| `Enter` | Connect to the selected host |
| `K` | Open it in its preferred terminal, or in Kitty if none is set |
| `Tab` | Next page |
| `?` | All keys |
| `l` | Lock the vault and leave |
| `q` | Quit |

[Keyboard shortcuts](keyboard-shortcuts.md#terminal-app) has all of them.

To skip the browser, name the host: `acorn-tui connect web1`. It can also import, export, sync and more. See [Command line](command-line.md).

If you start `acorn-tui` on a computer without a vault, it makes one and shows its recovery key.

### Themes and options

`t` lists the same looks as the desktop app. The selected one is worn while you choose: `Enter` keeps it, `Esc` goes back. "Terminal colours", the default, uses whatever colours your terminal has. In `o` you can change the borders, leave out the theme's background (for a see-through terminal), and hide the details or the keys at the bottom.

To use a look of your own, choose **Share mine → Copy JSON** in the desktop app and save it as a `.json` file in the `looks` folder next to the settings.

### Settings and your own keys

The settings are in `~/.config/acorn-ssh/tui.json` (`$XDG_CONFIG_HOME` is respected; on Windows `%APPDATA%\acorn-ssh\tui.json`). They hold no secrets.

```json
{
  "theme": "Polar night",
  "borders": "rounded",
  "background": true,
  "details": true,
  "hints": true,
  "keys": {
    "quit": ["ctrl+q"],
    "connect": ["enter", "c"]
  }
}
```

Your keys replace the ones an action had. An empty list switches the action's keys off. Names are single characters (`K` is Shift+K), `enter`, `esc`, `tab`, `shift+tab`, `space`, `backspace`, `delete`, `up`, `down`, `left`, `right`, `pageup`, `pagedown`, `home`, `end` and `f1` to `f12`, with `ctrl+` or `alt+` in front if you like. `Ctrl+C` always quits.

Actions: `connect`, `own-window`, `down`, `up`, `page-down`, `page-up`, `first`, `last`, `next-page`, `previous-page`, `hosts`, `snippets`, `tunnels`, `health`, `search`, `show-all`, `details`, `themes`, `options`, `help`, `lock`, `quit`.

If something in the file is wrong, `acorn-tui` says what at the bottom and leaves the file alone.

## Built-in SSH agent

An SSH agent holds private keys, so that `git`, `rsync`, `ansible` and `ssh` can sign in without reading a key file. Acorn's agent serves the private keys in your unlocked vault. They stay in memory and are never written to disk.

- **Desktop:** open **Vault & sync**, find **Built-in SSH agent** and choose **Start agent**. It shows the path of its socket.
- **Terminal:** run `acorn-tui agent`. It prints the line you need and runs until you press `Ctrl+C`.

Then tell your programs where it is:

```sh
export SSH_AUTH_SOCK=/run/user/1000/acorn/ssh-agent.sock   # the path that Acorn shows
ssh-add -l                                                 # lists the keys
git pull
```

Only your own user can open the socket. The keys leave the agent when you stop it or lock the vault. The agent isn't available on Windows yet.

## Sign in with the agent of your password manager

Hosts without a credential of their own sign in with an SSH agent. Normally that is the one of your system. Bitwarden and 1Password have one too: your keys stay in the password manager, and it can ask you before each use.

1. Switch on the SSH agent in the settings of your password manager.
2. In Acorn, open **Vault & sync → Agent for signing in**.
3. Choose your password manager. If it isn't listed, choose **Another socket** and enter the path, for example `~/.bitwarden-ssh-agent.sock`.
4. Set the **Credential** of the host to **System SSH agent**, and connect.

The choice counts from the next connection on, and stays on this computer. `acorn-tui` uses the agent named by `SSH_AUTH_SOCK`:

```sh
SSH_AUTH_SOCK=~/.bitwarden-ssh-agent.sock acorn-tui
```

On Windows, both programs take the place of the system's agent. There is nothing to choose.
