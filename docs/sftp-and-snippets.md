# SFTP Browser & Snippets

## Files

The Files page shows this computer on the left and a connected server on the right. It uses the open SSH connection, so there is no second login.

1. Connect to a host, then open **Files**.
2. Drag files or folders from one side to the other, or select them and click **Upload** or **Download**. Folders are copied whole; symbolic links inside them are skipped.
3. Follow progress at the bottom of the page, or cancel a transfer there.

Acorn asks before it replaces anything. Hidden files are listed after you click **Show hidden**.

### From one server to another

Connect to both, open **Files**, and choose the second server at the top of the left side instead of **This computer**. Files pass through this computer without being stored on it. An existing file is only replaced once its new version has arrived completely.

### Edit a file of the server

Point at a file on the server and click the pen. It opens in the text editor of this computer, and every save sends it back. If the file changed on the server meanwhile, your version is not sent and Acorn says so.

Work that never reached the server, for example because the connection ended first, is kept on this computer in the folder `edits` next to your vault. The message says where. These copies are not encrypted, so delete them when you no longer need them.

The copy lives in a private temporary folder and is deleted when the connection ends. Files over 10 MB have to be downloaded instead.

## Snippets with `{{variable}}` Placeholders

Save reusable commands encrypted inside your vault:

- Use `{{name}}` placeholders (for example: `journalctl -u {{service}} -n {{lines}}`).
- Select a snippet to see it with a field for each placeholder. The preview fills in as you type, and **Run in** sends it to your active terminal.
- **Run on several** runs it on the connected servers you choose, beside their terminals. Servers with the same answer are grouped. A command has 30 seconds.
- **Auto-execute** is OFF by default so you can inspect commands before pressing Enter.

## Production Safety Guards

- **Prod hosts** display a red tab accent and warning icon (`⚠ PROD`).
- **Destructive commands** such as `rm -r`, `reboot`, `systemctl stop` or `drop table` ask before Enter runs them. This catches a slip on the wrong server. It is not a lock: Acorn can't recognise every such command, and it doesn't look inside programs like `vim`. Turn it off in **Appearance > Terminal**.
- **Multi-line paste confirmation** is enabled by default on Prod hosts so accidental multi-line clipboard pastes never execute unreviewed commands.
- **OSC 52 remote clipboard writes** are disabled by default and must be explicitly opted into per host.
