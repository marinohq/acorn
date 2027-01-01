# Privacy

Acorn has no account and no usage data, sends no crash reports, and looks for updates only when you press the button. Until you do, nobody but you learns that you use it.

## What it connects to

| When | Where |
|---|---|
| You connect to a host | That host, its jump hosts, and the proxy you set for it |
| You sync through your own server | That server, at unlock, after a change and every minute while Acorn is open, if you turned on **Sync by itself** |
| You add a shared look or an extension by its address | That address, over HTTPS, under the plain name `acorn` |
| You press **Look for an update** in **Appearance → About**, or **Download** after that | GitHub, over HTTPS, under the plain name `acorn` |

That is all. Folder sync writes to a folder; a program such as Syncthing or Nextcloud may then copy it elsewhere, encrypted. **From Tailscale or NetBird** asks the Tailscale or NetBird program on your computer.

**Updates:** Acorn never looks by itself, not even at the start. When you press the button, GitHub sees your internet address, the time, and that somebody asks for the list of Acorn's versions. If you download, it also sees for which system. Acorn sends no version, no name and no number that stands for you. What arrives is used only if the maintainers of Acorn [signed it](release-signing.md).

Host names are looked up by your system, so your DNS server sees them, as with any program.

## What it keeps

- **The vault:** hosts, keys, passwords and snippets, encrypted. See [Vault and recovery](vault-and-recovery.md).
- **Settings on this computer, not encrypted:** the look, the layout, when you last connected to a host, which hosts a saved workspace opens, and words you chose to colour in the terminal. Don't choose a password or another secret as such a word.
- **Files you edited that never reached the server:** in the folder `edits` next to the vault, not encrypted, until you delete them.
- **A note about the last crash:** the version, your system, the time, and the place in Acorn's code. No message, no names, no addresses. Read, copy or delete it in **Appearance → About**. It is the file `crash-desktop.txt` (or `crash-tui.txt`) next to the vault, and nothing sends it. Some crashes leave no note, such as when the system runs out of memory.
- **Recordings:** in your Downloads folder, not encrypted. **Downloads:** where you save them.

What you type is used for suggestions until the vault locks. It is never saved. On a slow connection your typing is drawn before the server answers, but only where the server has already shown that it prints typing back. So passwords stay hidden.
