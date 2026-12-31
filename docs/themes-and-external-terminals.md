# Themes, Contrast Guard & External Terminals

## Looks

A look sets colours, corners, spacing, backdrop, tabs and fonts together. Open **Appearance → Looks**, pick one, then adjust it under **Fine-tune**. There are 25, and **Dark** and **Light** narrow the list. **Blackout** and **Daylight** have the strongest contrast.

**Panels → Glass** under **Fine-tune** makes the sidebar, details and cards see-through over a soft wallpaper. It works with every look; "Liquid glass" and "Sea glass" are made for it. Terminals stay solid, and so does everything else if your system asks for less transparency or more contrast.

- **Share mine** copies your look as a short code or as JSON. It never includes hosts, custom CSS or font files.
- **Add a look** takes a code, JSON, or an `https://` address. Acorn contacts that address once, when you click **Download**.
- To add your look to the gallery for everyone, see [`community/README.md`](../community/README.md).

## Your own icons and image

- **For a host:** edit the host and open **Icon**. Scroll through the list or search it: network devices, systems, services and clouds. This choice is saved with the host and syncs.
- **Your own picture:** choose **Add SVG or PNG** at the bottom of that list. It can be used on other hosts too, but stays on this device.
- **Automatic** picks the icon from the host's tags and name, such as `switch`, `cisco` or `ap-lobby`.
- **For the app:** open **Appearance → Interface** and choose **Choose app image**. It replaces the logo in the main window and on the lock screen.

SVG files can be up to 200 KB. PNG, JPEG and WebP images are scaled down. Images stay on this device and are not synced.

## Fonts

Open **Appearance → Terminal** for the terminal's font and **Interface** for everything else. The list holds the included fonts, those installed on this computer, and your own.

**Add font files** takes TTF, OTF, WOFF and WOFF2 up to 24 MB each. Add the bold and italic files of a family too, and Acorn uses them together. Fonts stay on this device.

## Theme Studio & WCAG 2.2 AA Contrast Guard

Open **Themes** in the desktop app to choose from 13 built-in presets (Catppuccin Mocha/Macchiato/Frappe/Latte, Tokyo Night, Gruvbox Dark/Light, Nord, Dracula, Rose Pine, Solarized Dark/Light, and One Dark).

You can also import existing color schemes by pasting:
- **Kitty** `.conf`
- **iTerm2** `.itermcolors`
- **base16** YAML
- **Windows Terminal** JSON

Every imported theme is checked against the **WCAG 2.2 AA 4.5:1** foreground/background contrast ratio. If contrast is too low, click **Auto-fix to WCAG AA** to adjust foreground luminance automatically.

## Layout

Open **Appearance → Interface**. Two presets cover most people:

- **Servers:** every server stays in view, with its open sessions under it.
- **Focus:** the terminal gets the window, sessions are tabs, and the start page is a prompt with every server.

Four switches mix them: the server list, open sessions, files, and the start page. `Ctrl+Shift+B` (`⌘B`) shows or hides the server list at any time. Drag the edges of the server list and the files panel to size them. Changing the layout never closes a session.

## Your own terminal

A host can open in a terminal you already use, with the same vault and host-key checks. Edit the host and choose it under **Preferred terminal**. Only terminals found on this computer are offered.

| Terminal | What happens |
|---|---|
| Kitty | New tabs in one Kitty window that Acorn starts. Production hosts get a coloured tab. |
| WezTerm | A new tab if WezTerm is running, otherwise a new window |
| Windows Terminal | New tabs in one window |
| tmux | A new window in your running tmux |
| Ghostty, Alacritty, system terminal | A new window each time |

- The terminal runs `acorn-tui connect`, which is installed with Acorn. It asks for your master password.
- Kitty is started with remote control limited to a private socket (`socket-only`), never open to every program.

## The built-in terminal

**Appearance → Integrations** lists what it supports. Each line is checked by a test against the terminal engine. The Kitty keyboard protocol, images and OSC 99 notifications are not supported.

- **Links:** hold `Ctrl` (`⌘`) and click. The real address is shown first, and only `http` and `https` links open.
- **Jump between commands** with `Ctrl+Shift+↑` and `↓` (`⌘↑`, `⌘↓`), and copy the last command's output from the bar above the terminal. This needs a shell that marks its prompt (OSC 133). Fish does; bash and zsh need it set up on the server.
- **Suggestions:** while you type, Acorn shows in grey how the command probably goes on. `→` or `End` accepts it, and nothing runs until you press Enter. Suggestions come from your snippets and from commands typed on that server since you unlocked the vault. They are kept only in memory. Input the server doesn't show, such as a password, is never used, and neither are commands that look like they hold one or start with a space. Turn it off in **Appearance > Terminal**.
- **Find** (`Ctrl+Shift+F`) can match case and use regular expressions.
- **After a session ends**, press any key to reconnect.

### Panels

Show up to eight sessions at once.

| | Linux, Windows | macOS |
|---|---|---|
| Split right | `Ctrl+Shift+D` | `⌘D` |
| Split down | `Ctrl+Shift+E` | `⌘⇧D` |
| Next, previous panel | `Ctrl+Shift+]`, `[` | `⌘]`, `⌘[` |
| Zoom one panel | `Ctrl+Shift+Enter` | `⌘⇧Enter` |

- A split shows your latest session that isn't on screen. If there is none, it opens a second one to the same server.
- **Panels** above the terminal swaps, hides and arranges them: side by side, stacked, in a grid, or one large with the others beside it. Hiding a panel doesn't end its session.
- Drag the line between two panels to resize them. Double-click it to make them equal.
- **Broadcast** types into every panel on screen. It stops by itself when the panels change, so a session that appears later never receives it.
- A saved workspace remembers its panels.
- The **compose bar** (`Ctrl+Shift+M`, `⌘⇧M`) is a place to write a longer command first. `Enter` sends it to this terminal, the visible panels or all sessions. `Shift+Enter` starts a new line, and `↑` brings back the last one. Production hosts ask first.

## Links in the terminal

Hold `Ctrl` (`⌘`) and click:

- A **web address** opens in your browser. The bar below shows where it really goes.
- An address of the **server itself**, such as `http://localhost:3000`, opens through a tunnel that Acorn sets up for it. It stays under **Port forwarding**. Only this computer can use it.
- A **path**, such as `/etc/nginx/nginx.conf`, shows the file in Files.

## Motion

**Appearance > Interface > Motion** has three levels: Smooth, Reduced and Off. If your system asks for less motion, Acorn follows that too.

On Smooth, panels slide to their new place, scrolling glides, and the cursor leaves a short trail when it jumps. Turn off only the trail in **Appearance > Terminal**.
