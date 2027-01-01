# Extensions

An extension shows something about the server you're connected to, next to the terminal, and offers commands for it: containers, failed services, full disks, your own scripts.

## Use one

1. Open **Extensions** and choose **Add** on one that comes with Acorn. You see every command it can run before you add it.
2. Connect to a server and choose **Server tools** (the wrench) above the terminal. You can also find each list in the command palette.
3. Select an item to see what you can do with it.

These come with Acorn:

| Extension | What it shows and does |
|---|---|
| Docker | Containers: open a shell, read logs, restart |
| Kubernetes | Pods: open a shell, follow logs |
| PM2 | The Node.js apps PM2 keeps running: follow logs, restart |
| Proxmox | Containers and VMs of a node: start, stop, enter |
| Services | Failed systemd services: read logs, restart |
| Timers | What systemd runs on a schedule, and how the last run went |
| Sign-ins | Who is signed in now, and who was before |
| Listening ports | Which programs accept connections, and on which address |
| Server check | What uses the disk, the memory and the processor |
| tmux | Sessions to pick up where you left them |
| Debian updates | Packages with updates waiting, and installs them |

Interactive commands, such as a shell or a log, are put on the terminal's prompt. Press Enter to run them. Commands that change something ask first and show the exact command. On a production host, Acorn asks before every command you choose.

Commands run on the server as the user you signed in with. Only add extensions whose commands you understand.

## Write one

An extension is a JSON file. Choose **Extensions > Add your own > Start from an example**, or start here:

```json
{
  "format": "acorn-extension/1",
  "id": "docker-small",
  "name": "Docker (small)",
  "author": "You",
  "description": "See containers and restart one.",
  "views": [
    {
      "title": "Containers",
      "command": "docker ps -a --format '{{.Names}}\\t{{.Status}}'",
      "columns": ["name", "status"],
      "actions": [
        { "title": "Open shell", "command": "docker exec -it {{name}} sh", "run": "terminal" },
        { "title": "Restart", "command": "docker restart {{name}}", "confirm": true }
      ]
    }
  ]
}
```

- A view's `command` prints one item per line, with columns separated by tabs. Leave `columns` out to show plain text, such as the output of `uptime`.
- `{{name}}` in an action is the value of that column in the selected row.
- `"run": "terminal"` is for anything interactive or that asks for a password. Other actions run in the background and have 30 seconds.
- `"confirm": true` asks first. Use it for everything that changes the server.
- `actions` next to `views` holds commands that don't belong to an item.
- `"inputs": [{ "name": "count", "label": "How many", "default": "2" }]` in an action asks first. Use the answer as `{{count}}`.
- `"refresh": 15` in a view runs its command again every 15 seconds while the list is open.
- `"status": { "column": "status", "good": ["Up"], "bad": ["Exited"] }` colours items by the start of that column.
- `"meter": "used"` draws a column of percentages as a bar.

Check a file, and see every command in it, with `acorn-tui check-extension my-extension.json`. Every field and limit is in the [format description](extension-format.md).

### Values are quoted for you

A container or file name comes from the server, and someone else may have chosen it. Acorn quotes every value, so a name can't turn into a second command. That's why a `{{placeholder}}` can't be inside quotes, and values that contain a backslash or line break, or that look like an option, are refused.

Don't pass a value to something that reads it as code again, such as `eval`, `sh -c` or `ssh host`. Quoting can't protect you there.

## Ideas

- **Homelab:** ZFS pool health and snapshots, UPS status, Home Assistant restart, Jellyfin or Plex sessions.
- **Web servers:** certificates about to expire, nginx config test and reload, the busiest addresses in the access log.
- **Databases:** long-running Postgres queries with an action to cancel one, replication delay, the biggest tables.
- **Deployments:** the last releases with an action to go back to one, or your own deploy script as a button.
- **Backups:** the newest restic or Borg snapshots, and a button to start one.
- **Security:** who is signed in, recent failed logins, fail2ban's list with an action to unblock an address.

## Share one

Send someone the file, or host it anywhere with an `https://` address. To include it with Acorn, save it as `community/extensions/<id>.json`, run `pnpm community` in `apps/desktop` and open a pull request.
