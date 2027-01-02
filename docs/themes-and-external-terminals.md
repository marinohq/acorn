# Looks, layout and your own terminal

Most of this is under **Appearance** and stays on this computer.

![Ready-made looks, light and dark](assets/themes.webp)

## Looks

A look sets colours, corners, spacing, backdrop, tabs and fonts together. Open **Appearance → Looks**, pick one, then adjust it under **Fine-tune**. There are 28, and **Dark** and **Light** narrow the list. **Blackout** and **Daylight** have the strongest contrast.

**Panels → Glass** under **Fine-tune** makes the sidebar, details and cards see-through over a soft wallpaper. It works with every look; "Liquid glass" and "Sea glass" are made for it. Terminals stay solid, and so does everything else if your system asks for less transparency or more contrast.

- **Undo** takes back the last change, and **Keep in my looks** saves what you made.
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

The terminal's list leaves out fonts whose letters differ in width, because columns wouldn't line up. **Also list fonts that aren't monospaced** shows them.

If text is hard to read on its background, raise **Contrast** in **Appearance → Terminal**, to at least 3:1 or 7:1.

## Pictures in the terminal

Turn on **Appearance → Terminal → Pictures in the terminal**. Then programs on a server can draw pictures between the text, for example:

```sh
chafa --format sixels photo.jpg
```

Acorn understands Sixel and the format of iTerm2 (PNG, JPEG and GIF, without animation). It doesn't understand the picture format of Kitty. Inside `tmux`, pictures need a `tmux` that was built with Sixel.

It is off at first because a server can then make your computer decode pictures. Each may have up to 4 million points, and a terminal keeps at most 32 MB of them. Older ones disappear first.

## Terminal colours

A look brings its own colours. To change only those, open **Appearance → Theme** and choose one of 13 presets: Catppuccin Mocha, Macchiato, Frappe and Latte, Tokyo Night, Gruvbox Dark and Light, Nord, Dracula, Rose Pine, Solarized Dark and Light, and One Dark.

**Import a terminal theme** takes the text of a theme you already have:

- **Kitty** `.conf`
- **iTerm2** `.itermcolors`
- **base16** YAML
- **Windows Terminal** JSON

Acorn checks whether the text of an imported theme is easy to read on its background. The measure is a contrast of at least 4.5:1, from the accessibility standard WCAG 2.2 AA. If it is lower, choose **Fix contrast**.

**Example.** This is a small theme in the Kitty format:

```conf
background #1b1d23
foreground #d8dee9
cursor     #e0af68
color1     #e06c75
color2     #98c379
color4     #61afef
```

## Layout

Open **Appearance → Interface** and pick the one that fits how you work:

| Layout | Starts with | Good for |
|---|---|---|
| **Servers** | the server used last | a handful of servers, all in sight with their sessions |
| **Focus** | a prompt: type a name, press `Enter` | the keyboard, small screens |
| **Den** | where you left off: what finished, what failed, what you used last | coming back after a break |
| **Route** | the map | servers behind jump hosts. The way is drawn above the terminal, and where it broke |
| **Watch** | where you left off | many sessions at once. The sidebar sorts them: **Needs you**, **Running**, **Finished**, **Quiet** |

Below the presets, each part can be changed by itself: the sidebar and its order, open sessions, files, the start page, and the way above the terminal. Changing the layout never closes a session.

**Watch** knows that a command runs, finished or failed when the shell marks its commands (OSC 133). Fish 4 and newer does that by itself. Bash and zsh need [a few lines on the server](terminal.md#let-the-shell-mark-its-commands). Without marks, and inside tmux or Mosh, a lost connection and the terminal bell still put a session under **Needs you**.

`Ctrl+Shift+B` (`⌘B`) shows or hides the sidebar at any time. **Keep the page icons when the sidebar is hidden** leaves a narrow strip with the pages. Drag the edges of the server list and the files panel to size them.

## Your own terminal

A host can open in a terminal you already use, with the same vault. Edit the host and choose it under **Preferred terminal**. Only terminals found on this computer are offered.

| Terminal | What happens |
|---|---|
| Kitty | New tabs in one Kitty window that Acorn starts. Production hosts get a coloured tab. |
| WezTerm | A new tab if WezTerm is running, otherwise a new window |
| Windows Terminal | New tabs in one window |
| tmux | A new window in your running tmux |
| Ghostty, Alacritty, system terminal | A new window each time |

- The terminal runs `acorn-tui connect`, which is installed with Acorn. It asks for your master password, and uses the address you chose for the server.
- Kitty is started with remote control limited to a private socket (`socket-only`), never open to every program.

The terminal inside Acorn has [its own page](terminal.md).

## Motion

**Appearance → Interface → Motion** has three levels: Smooth, Reduced and Off. If your system asks for less motion, Acorn follows that too.

On Smooth, panels slide to their new place, scrolling glides, and the cursor leaves a short trail when it jumps. Turn off only the trail in **Appearance → Terminal**. **Speed** makes all of it quicker or more relaxed.

## Size and your own CSS

- **Interface size** in **Appearance → Interface** makes everything larger or smaller. The terminal has its own text size.
- **Custom CSS** changes details that no setting covers. Start from a preset: Compact, Accent glow or Quiet chrome.
- **Reset all appearance settings** goes back to the start if something looks wrong.
