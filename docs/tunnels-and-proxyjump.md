# Tunnels and jump hosts

- A **jump host**, also called a bastion, is a server you go through to reach another one.
- A **tunnel** makes a port on one side of an SSH connection lead to the other side.
- A **proxy** is a service that passes your connection on, such as Tor or your company's.

## Jump hosts

1. Save the jump host as a host of its own.
2. Edit the server behind it and choose **Add a jump host** under **Routing & terminal**.
3. Save and connect. Acorn signs in to the jump host first, then to the server.

You can add up to eight and change their order. If many servers share a way in, set it once in a [group](hosts-and-groups.md#groups).

Acorn checks the host key of every stop. The jump host only passes on encrypted data and never gets access to your SSH agent. If hosts lead in a circle, Acorn says so when you connect and under **Vault & sync → Vault health**.

`ProxyJump` lines in `~/.ssh/config` are [imported](importing.md#openssh) as jump hosts.

## Tunnels

![Port forwarding, with each tunnel drawn from this computer to its target](assets/port-forwarding.webp)

Open **Port forwarding** and choose **New tunnel**. There are three types:

| Type | What it does | Use it for |
|---|---|---|
| **Server to here** (`ssh -L`) | A port on this computer leads to the server's side | A database or web page only the server can reach |
| **Here to server** (`ssh -R`) | A port on the server leads to this computer | Showing something that runs here to the server |
| **SOCKS proxy** (`ssh -D`) | A SOCKS5 proxy on this computer sends everything through the server | Browsing as if you sat at the server |

**Fill in the port for** has buttons for common services, such as PostgreSQL. They fill in the ports and a label.

**Start** and **Stop** are on each tunnel, with its open connections and traffic. If its host isn't connected, **Connect and start** does both. With **Start when the host connects**, a tunnel starts by itself, also after a reconnect. All tunnels stop when the vault locks.

A tunnel can't be edited. To change one, stop and delete it, then make a new one.

### Example: a database behind a bastion

The database `db.internal.example.com` can only be reached from `bastion.example.com`.

| Field | Value |
|---|---|
| Tunnel type | Server to here |
| Tunnel label | `Orders database` |
| Through host | `bastion` |
| Address here, Port here | `127.0.0.1`, `5432` |
| Goes to (seen from the server), Its port | `db.internal.example.com`, `5432` |

Start it, then connect on your own computer:

```sh
psql -h 127.0.0.1 -p 5432 -U orders
```

If a database already runs on your computer, port 5432 is taken. Use another **Port here**, such as `15432`, and the same number in the command.

The target is seen from the server. If the database runs on the bastion itself, the target host is `127.0.0.1`.

### Example: browse through a server

You want to open web pages that only exist in the network of `office`.

1. Make a tunnel of the type **SOCKS proxy** through `office`, with `127.0.0.1` as **Address here** and `1080` as **Port here**.
2. Start it and try it:

   ```sh
   curl --socks5-hostname 127.0.0.1:1080 http://wiki.office.example.com
   ```

3. In Firefox, open **Settings → Network Settings → Manual proxy configuration**. Enter `127.0.0.1` and `1080` under **SOCKS Host**, choose **SOCKS v5**, and turn on the option to send DNS through the proxy. Without it, your own network looks up the names.

Only programs that you set to use the proxy go through it.

### Example: show your work to a server

A web app runs on your computer on port 3000, and `staging` should reach it. Make a tunnel of the type **Here to server** through `staging`: **Address on the server** `127.0.0.1`, port `8080`, and **Goes to** `127.0.0.1`, port `3000`. Then on the server:

```sh
curl http://127.0.0.1:8080
```

### Who can use a tunnel

With `127.0.0.1` as **Address here**, only programs on this computer can. With another address, such as `0.0.0.0`, other computers in your network can too, and Acorn warns you.

For a web page that a server prints in the terminal, you don't need to make a tunnel: [`Ctrl`+click it](terminal.md#links).

## Proxy

Edit the host and fill in **Proxy** under **Routing & terminal**:

- `socks5://127.0.0.1:9050` for a SOCKS5 proxy
- `http://proxy.example.com:3128` for an HTTP proxy that allows `CONNECT`

The proxy looks up the server's name, so names that only exist behind it work, `.onion` included. It carries encrypted SSH and can't read it, and host keys are checked as always. Proxies that need a name and password aren't supported yet, and Mosh can't use a proxy.

With a jump host, the jump host's own proxy is used. If it has none, the server's is used to reach the jump host.
