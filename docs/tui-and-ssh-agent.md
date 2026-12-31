# TUI (`acorn-tui`) & Built-in SSH Agent

## Interactive Ratatui TUI

`acorn-tui` uses the same encrypted vault file, host-key policy, and Rust SSH core as the desktop app while using minimal RAM:

```sh
acorn-tui                        # Launch interactive Hosts / Snippets / Tunnels / Health browser
acorn-tui connect prod-api       # Direct raw TTY SSH passthrough (supports UUID, label, or user@host:port)
acorn-tui export-config          # Print sanitized OpenSSH ssh_config(5) (zero secrets)
acorn-tui health                 # Run vault security & hygiene audit
acorn-tui sync /path/to/folder   # Sync the vault with a folder
acorn-tui join /path/to/folder   # Open a vault another computer put in a folder
acorn-tui change-password        # Change the master password (asks for the present one or the recovery key)
acorn-tui new-recovery-key       # Make a new recovery key; the old one stops working
acorn-tui check-extension x.json # Check an extension and list its commands
```

![Unlocking the vault, choosing a theme, searching, the list of keys, options, and connecting to a server](assets/tui-demo.gif)

Press `?` for all keys. Type to narrow the list, and press `Enter` to do what is selected. The usual ones:
- `j` / `k` or `↑` / `↓`: move through the list, `Page Up` / `Page Down`: ten rows, `g` / `G` or `Home` / `End`: first and last
- `/`: search while you type, words in any order. `Enter` keeps the result, `Esc` shows everything again
- `Tab` / `Shift+Tab`: switch between Hosts, Snippets, Tunnels, and Health
- `Enter`: connect with raw TTY passthrough
- `K`: open the selected host in its preferred terminal, or in Kitty if none is set
- `1` to `4`: go to a page
- `p`: show or hide the details, `t`: themes, `o`: options
- `l`: lock vault and exit, `q` or `Ctrl+C`: quit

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

## Built-in Vault SSH Agent

Serve private keys directly from your unlocked vault in memory (never written to disk) so `git`, `rsync`, `ansible`, and `ssh` can authenticate through `SSH_AUTH_SOCK`:

- **Desktop:** Open **Vault & sync** and choose **Start agent**.
- **CLI:** Run `acorn-tui agent` (creates a `0700` directory and `0600` Unix socket).

All keys are cleared from memory immediately when you stop the agent or lock your vault.
