# Files and snippets

## Files

The Files page shows this computer on the left and a connected server on the right. It uses the open SSH connection, so there is no second login. It works over SFTP, the file part of SSH.

![This computer and a server side by side, with a list of transfers](assets/sftp.webp)

1. Connect to a host, then open **Files**.
2. Drag files or folders from one side to the other, or select them and click **Upload** or **Download**. A double-click on a file copies it too. Folders are copied whole; symbolic links inside them are skipped.
3. Follow the speed and the time left at the bottom of the page, or cancel a transfer there. A cancelled or broken transfer starts from the beginning the next time.

Acorn asks before it replaces anything.

### Find your way

- Click a column to sort by name, size or last change.
- Type while a row is selected to jump to a name. `Backspace` goes to the folder above.
- **Find here** filters the folder you see.
- Hidden files are left out. The button below the list counts them and shows them, for example **Show 4 hidden**.
- On the server you can make a **New folder**, rename, and delete. A folder has to be empty before you can delete it.

### Beside the terminal

Files can stand next to the terminal instead of on their own page. **Follow the terminal** keeps them in the folder your shell is in. The shell has to report its folder: Fish does, and so does bash on Debian and Ubuntu.

### From one server to another

Connect to both, open **Files**, and choose the second server at the top of the left side instead of **This computer**. Files pass through this computer without being stored on it. An existing file is only replaced once its new version has arrived completely.

### Edit a file of the server

Point at a file on the server and click the pen. It opens in the text editor of this computer, and every save sends it back. If the file changed on the server meanwhile, your version is not sent and Acorn says so.

The copy lives in a private temporary folder and is deleted when the connection ends. Files over 10 MB have to be downloaded instead.

Work that never reached the server, for example because the connection ended first, is kept on this computer in the folder `edits` next to your vault. The message says where, and Acorn shows these files again after you unlock. They are not encrypted, so delete them when you no longer need them.

## Snippets

A snippet is a command you saved. Snippets are encrypted in your vault and sync with it.

![Snippets with fields for their placeholders](assets/snippets.webp)

1. Open **Snippets** and make a new one with a label and a command.
2. Add a description and tags if you like. A snippet that shares a tag with a host is listed first in that host's details.
3. Select it and choose **Run in** to send it to your session. You can also run it from the command palette.

The command is put on the prompt, and you press `Enter` yourself. To skip that, turn on **Run immediately** for the snippet.

### Placeholders

Write `{{name}}` where something changes. Names can have letters, digits, `_` and `-`.

**Example.** Save this as "Service log":

```sh
journalctl -u {{service}} -n {{lines}} --no-pager
```

When you select it, Acorn shows a field for `service` and one for `lines`. With `nginx` and `100`, it sends:

```sh
journalctl -u nginx -n 100 --no-pager
```

The preview fills in as you type.

### Run on several servers

**Run on several** runs a snippet on the connected servers you choose, beside their terminals. Servers with the same answer are grouped, so the odd one stands out.

**Example.** Run `df -h /` or `uname -r` on all web servers to see which one differs.

A command has 30 seconds, and up to 256 KB of output is kept for each server. It can't ask you anything, so use commands that need no input.

## On production hosts

Destructive commands, pastes of several lines and broadcasts ask first on production hosts, snippets included. See [Production hosts](terminal.md#production-hosts).

Programs on a server can't write to your clipboard unless you allow it for that host with **Allow OSC 52 clipboard writes**.
