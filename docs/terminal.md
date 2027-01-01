# The terminal

This page is about the terminal inside Acorn. You can also open hosts in [your own terminal](themes-and-external-terminals.md#your-own-terminal).

![Three sessions in panels, with the server list beside them](assets/split-terminals.webp)

All keys are written for Linux and Windows here. For macOS, see [Keyboard shortcuts](keyboard-shortcuts.md).

## Copy, paste and find

- `Ctrl+Shift+C` copies the selected text and `Ctrl+Shift+V` pastes.
- A right click offers Copy, Paste, Find, **Select all** and Split.
- `Ctrl+Shift+F` opens the find bar. It can match case and use regular expressions.
- `Ctrl+Shift+K` clears the scrollback, which is the output you can scroll back to.
- `Ctrl` with `+`, `-`, `0` or the mouse wheel changes the text size.

### Always colour a word

Search for a word in the find bar and choose **Always colour this word**. From then on it is coloured in every terminal, for example `ERROR` in red. Click a word to change its colour. You can have 20 words.

The words are saved on this computer without encryption, so don't use a secret. Full-screen programs such as `vim` are left alone.

## Commands

### Jump between commands and copy output

`Ctrl+Shift+↑` and `Ctrl+Shift+↓` jump from one command to the next. The bar above the terminal can **copy the output of the last command**.

Both need a shell that marks its commands. So do the message when a long command ends and the **Watch** layout.

### Let the shell mark its commands

Fish 4 and newer does this by itself. For bash and zsh, add these lines at the **end** of the file on the server, then connect again. They work in every terminal that knows the convention (OSC 133). Programs that draw the whole screen, such as tmux, don't pass the marks on. Neither does Mosh.

Bash 4.4 or newer, `~/.bashrc`:

```sh
acorn_end() { local code=$?; printf '\e]133;D;%s\a' "$code"; return "$code"; }
PROMPT_COMMAND="acorn_end${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
PS1='\[\e]133;A\a\]'"$PS1"
PS0='\e]133;C\a'
```

Zsh, `~/.zshrc`:

```sh
acorn_start() { printf '\e]133;C\a' }
acorn_end() { printf '\e]133;D;%s\a\e]133;A\a' $? }
preexec_functions+=(acorn_start)
precmd_functions=(acorn_end $precmd_functions)
```

### Suggestions

While you type, Acorn shows in grey how the command probably goes on. `→` or `End` accepts it. Nothing runs until you press `Enter`.

Suggestions come from your snippets and from what you typed on that server since you unlocked the vault. They are kept only in memory. Three things are never used:

- input that the server doesn't show, such as a password
- commands that look like they hold a secret
- commands that start with a space

Turn suggestions off in **Appearance → Terminal**.

### Past commands

Open the command palette (`Ctrl+Shift+P`) and type part of an earlier command. The group **Typed on this server** lists the matches. Choosing one puts it on the prompt, and you press `Enter` yourself.

Acorn remembers up to 200 per server, under the same rules as suggestions, and forgets them when the vault locks.

### Know when a long command ended

If a command ran for 10 seconds or more in a session you weren't looking at, Acorn tells you when it finishes, fails or is stopped. This also needs a shell that marks its prompt. Turn it off in **Appearance → Terminal**.

### Write longer commands in the compose bar

`Ctrl+Shift+M` opens a text field below the terminal.

| Key | What it does |
|---|---|
| `Enter` | Sends the text |
| `Shift+Enter` | Starts a new line |
| `↑` | Brings back the last text |

Choose whether it goes to this terminal, the visible panels or all sessions.

## Pictures and files

- **Paste a picture** (PNG, JPEG, GIF or WebP) and Acorn saves it on the server as `/tmp/pasted-20261231-142530.png`, or in your home folder if there is no `/tmp`.
- **Drop files** onto the terminal and Acorn copies them into the folder your shell is in, or into your home folder if it can't tell.

In both cases the path is typed on the prompt and you decide what to do with it. Nothing on the server is replaced. You can drop up to 20 files of 32 MB each. For folders and larger files use [Files](sftp-and-snippets.md#files).

## Links

Hold `Ctrl` and click:

- A **web address** opens in your browser. The bar below shows where it really goes. Only `http` and `https` links open.
- An address of the **server itself**, such as `http://localhost:3000`, opens through a tunnel that Acorn sets up. Only this computer can use it, and it stays under **Port forwarding**. The host has to be saved.
- A **path**, such as `/etc/nginx/nginx.conf`, shows the file in Files.

**Example.** You start a development server on `web1` and it prints `http://localhost:5173`. `Ctrl`+click it, and the page opens in the browser on your own computer.

## Tabs

| To do this | Do that |
|---|---|
| Rename a tab | Double-click it, or press `F2` on it |
| Move a tab | Drag it, or press `Alt+Shift+←` or `→` on it |
| Close a tab | Middle-click, or `Ctrl+Shift+W` |
| Get a closed tab back | Type `reopen` in the command palette and choose it |

Lights show what each session is doing: output is arriving, it wants your attention, it is idle, or it is disconnected.

## Panels

A panel is one terminal in a window that shows several. You can have up to eight.

| | Linux, Windows | macOS |
|---|---|---|
| Split right | `Ctrl+Shift+D` | `⌘D` |
| Split down | `Ctrl+Shift+E` | `⌘⇧D` |
| Next, previous panel | `Ctrl+Shift+]`, `[` | `⌘]`, `⌘[` |
| Zoom one panel | `Ctrl+Shift+Enter` | `⌘⇧Enter` |

- A split shows your latest session that isn't on screen. If there is none, it opens a second one to the same server.
- **Panels** above the terminal swaps, hides and arranges them: side by side, stacked, in a grid, or one large with the others beside it. Hiding a panel doesn't end its session.
- Drag the line between two panels to resize them. Double-click it to make them equal.

### Type into several servers at once

**Broadcast** sends what you type to every panel on screen. It asks first if one of them is a production host. It stops by itself when the panels change, so a session that appears later never receives it.

To run one command on many servers and compare the answers, [run a snippet on several](sftp-and-snippets.md#run-on-several-servers) instead.

### Workspaces

Choose **Save open sessions as a workspace** in the command palette to keep the hosts and panels you have open. Open it again from the Hosts page or with **Open workspace** in the palette.

## Production hosts

Hosts in the `prod` environment, and in any [environment you treat like production](hosts-and-groups.md#environments), get extra care:

- **A mark** in the terminal, the tab and the status bar.
- **Destructive commands ask first.** `rm -r`, `reboot`, `mkfs`, `systemctl stop`, `kubectl delete`, `terraform destroy`, `git push --force`, `DROP TABLE` and similar commands wait until you choose **Run it** or **Don't run**.
- **A paste of several lines** is shown before it is sent.
- **Broadcast and the compose bar** ask before they reach production.

The question about commands catches a slip on the wrong server. It is not a lock: Acorn can't recognise every such command, and it doesn't look inside programs such as `vim`. Turn it off under **Appearance → Terminal → Ask before destructive commands on production**.

## Slow and broken connections

- **Slow connection.** From 100 ms on, the status bar shows the delay. Acorn can draw your typing before the server answers. The setting is **Show typing at once on slow connections**. It only works where the server has already shown that it prints typing back, so passwords stay hidden.
- **Dropped connection.** Acorn tries again after 1, 2, 4, 8 and 15 seconds, then every 30 seconds, ten times in all, and at once when your network is back. **Try now** and **Stop trying** are above the terminal. A refused sign-in is not repeated.
- **Silent connection.** Acorn asks the server for a sign of life every 15 seconds. After three without an answer, the connection counts as dropped.
- **After a session ends**, press any key to reconnect.

A new connection starts a new shell. To keep programs running on the server, turn on **Keep programs running in tmux** for the host, or use [Mosh](sync-and-mosh.md#mosh). To stop automatic tries, turn off **Appearance → Interface → Reconnect by itself**.

## Record a session

Choose **Record session** above the terminal. Acorn writes a `.cast` file to your Downloads folder, which only your user can read. Play it with [asciinema](https://asciinema.org):

```sh
asciinema play ~/Downloads/acorn-web1.cast
```

A recording holds everything the terminal showed and is not encrypted. Look through it before you share it.

## Change how it looks and behaves

**Appearance → Terminal** has these settings:

- **Text:** font, size, weight, line height, letter spacing and contrast
- **Cursor:** style, blinking and trail
- **Window:** space around the text, fading the panels you aren't typing in, drawing with the graphics chip
- **Scrollback:** 1,000 to 100,000 lines, 5,000 unless you change it
- **Typing:** suggestions, typing on slow connections, notices for long commands, the question on production, and a screen reader mode

**Zen mode** (`Ctrl+Shift+Z`) hides everything but the terminal.

**Appearance → Integrations** lists the terminal features that programs can use. The Kitty keyboard protocol, Kitty's picture format and OSC 99 notifications are not supported. Other [pictures](themes-and-external-terminals.md#pictures-in-the-terminal) can be switched on.
