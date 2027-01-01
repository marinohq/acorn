# Hosts and groups

A **host** is a server you saved: its address, how you sign in, and what should happen when you connect. A **group** is a set of hosts that share some of that.

![The Hosts page as a list, grouped, with environments and tags](assets/hosts.webp)

## Add a host

1. Open **Hosts** and choose **New host**, or **+** in the sidebar.
2. Enter the **Hostname**: a name such as `web1.example.com`, or an address such as `192.0.2.10`.
3. Fill in **Username** and choose a **Credential**, if the defaults don't fit.
4. Save, then connect.

Only the hostname is required. For a one-time connection you don't need a host at all: type `alex@192.0.2.10:2222` in the search box and press `Enter`.

To bring many hosts at once, see [Coming from another app](importing.md).

## Every field

### Address and sign-in

| Field | What it does |
|---|---|
| Hostname | Name or IP address of the server |
| Other addresses of the same server | More ways to the same machine, one per line. See [below](#a-server-with-several-addresses) |
| Port | 22 unless you change it |
| Username | Your account on the server. Empty means the group's username, or the one your computer uses |
| Label | The name you see in Acorn. Empty means the hostname |
| Credential | The key or password to sign in with. **System SSH agent** uses the keys in the agent that runs on your computer |

**New credential** adds a key or password without leaving the editor. If a sign-in needs more, such as a password or a one-time code, Acorn asks while connecting.

### Organize

| Field | What it does |
|---|---|
| Environment | None, `dev`, `staging`, `prod`, or your own. See [Environments](#environments) |
| Colour | Marks the host and its tab. Stays on this computer |
| Icon | **Automatic** picks one from the tags and the name. Or choose from the list, or add your own SVG or PNG |
| Group | Puts the host in a group. **New group…** makes one |
| Tags | Words separated by commas, for searching and filtering: `web, ubuntu, berlin` |

Some tags also choose the icon, for example `ubuntu`, `postgres`, `k8s` and `aws`. A snippet that shares a tag with a host is listed first in that host's details.

### Routing and terminal

| Field | What it does |
|---|---|
| Add a jump host | Go through one or more other servers first. See [Tunnels and jump hosts](tunnels-and-proxyjump.md) |
| Proxy | Go through a SOCKS5 or HTTP proxy |
| Preferred terminal | Open this host in [a terminal you already use](themes-and-external-terminals.md#your-own-terminal) |
| Keep programs running in tmux | Opens or returns to a tmux session with the name you give. tmux has to be installed on the server |
| Run after connecting | One line that is typed into the new shell, such as `cd /srv/app`. Not available together with tmux |
| Environment variables | One `NAME=value` per line, up to 32. The server decides which it accepts (`AcceptEnv` in its settings), often only `LANG` and `LC_*` |
| Use Mosh | Keeps the terminal alive through sleep and Wi-Fi changes. See [Mosh](sync-and-mosh.md#mosh) |

### Place in the network

| Field | What it does |
|---|---|
| Plugged into | The switch, router or access point this device hangs on. Only for [the drawing](network-map.md) |
| Port there | The port on that device, as it is labelled: `Gi1/0/3` |

### Safety and notes

| Field | What it does |
|---|---|
| Confirm multi-line paste | Shows a paste of several lines before it is sent. On for production hosts unless you change it |
| Allow OSC 52 clipboard writes | Lets programs on the server put text on your clipboard. Off by default |
| Notes | Free text, up to 16 KB, shown in the details of the host |

Notes are encrypted like the rest of the vault, but shown on the screen. Put passwords in a credential instead.

## Edit, duplicate, delete

Open a host's details for **Connect**, **Edit** and **Duplicate**.

- **Duplicate** opens the editor with a copy named "web1 copy". Change what differs and save.
- **Delete** is in the editor. The host's credential and its trusted key stay in the Keychain.
- If a sync changed the host while you were editing, nothing is overwritten. Acorn says so and lets you load the newer version.

## A server with several addresses

Your NAS may be `nas.lan` at home and `100.64.0.7` through the VPN. Save it once:

1. In the host's editor, enter `nas.lan` as **Hostname** and `100.64.0.7` under **Other addresses of the same server**.
2. When you are away, open the host's details and choose `100.64.0.7` under **Connect to this address**.

If a server doesn't answer, the error also offers **Try 100.64.0.7**, which does the same.

Acorn uses that address from then on, also for files, tunnels, sync, and as a jump host. The choice stays on this computer. `acorn-tui` uses the **Hostname**.

All addresses have the same port and the same host key. That protects you: at a café, `192.168.1.10` is somebody else's machine. It has another key, so Acorn stops before sending your password.

## Groups

Use a group when several hosts share a username, a credential or a way in.

1. Choose **New group** in the command palette, or **New group…** under **Group** in the host editor.
2. Give it a **Name**.
3. Under **For its hosts**, set the **Username**, the **Credential** and the jump hosts, or only some of them.

To change it later, click the pencil on the group's heading.

**Open all** on the heading connects to every server of the group that isn't open yet, each in a session of its own. Acorn asks first if one of them is production, or if there are more than eight. More than 30 at once are not opened.

**Which setting counts?** What a host sets itself always wins over its group. A username saved with the credential comes before the group's.

**Example.** Ten database servers can only be reached through `bastion.example.com`, and you sign in to all of them as `dba`:

1. Save the bastion as a host.
2. Make the group `Databases` with the username `dba`, your key, and the bastion as jump host.
3. Add each server with only its hostname and the group.

When the bastion changes, you edit one group instead of ten hosts. The bastion can be in the group too: Acorn still connects to it directly.

Deleting a group keeps its hosts, but they lose what the group gave them.

## Environments

An environment is a coloured label that says how careful to be. `dev`, `staging` and `prod` are there from the start. **New environment** adds your own, with a name of up to 24 characters and a colour.

**Treat like production** turns on the protection that `prod` has: a mark in the terminal, a question before a multi-line paste or a broadcast, and [a question before destructive commands](terminal.md#production-hosts).

Editing an environment changes it for every host that uses it.

## Find a host

The search box finds hosts by label, address, tag and more. The words can be in any order (`prod pg`), first letters are enough (`ppp` finds `prod-pg-primary`), and one typing mistake per word is forgiven. If one host is left, `Enter` connects. If there are more, `Enter` marks the best one and a second `Enter` connects to it.

The chips below narrow the list to a group or a tag. With more than four hosts, a **Recent** strip shows the last ones you used.

A right click on a server, or `Shift+F10`, opens a menu with **Connect**, **Details**, **Edit**, **Duplicate**, **Copy address** and **Copy SSH command**.

Connections to an address you didn't save stand under **Quick connections** in the server list while they are open.

Each row has buttons to copy the SSH command, open the host in your preferred terminal, show its details, or edit it.

### Map, network, list and grid

**Layout** has four choices:

- **Map** sorts servers by the way that leads to them. See [The map](getting-started.md#the-map).
- **Network** draws what is plugged into what. See [Draw your network](network-map.md).
- **List** has one row per server, with its address, route and tags.
- **Grid** shows cards.
