# Port-Forwarding Tunnels & ProxyJump

## Proxy

If a server can only be reached through a proxy, such as Tor or your company's, edit the host and fill in **Proxy** under **Routing & terminal**:

- `socks5://127.0.0.1:9050` for a SOCKS5 proxy
- `http://proxy.example.com:3128` for an HTTP proxy that allows `CONNECT`

The proxy looks up the server's name, so names that only exist behind it work, `.onion` included. It carries encrypted SSH and can't read it, and host keys are checked as always. Proxies that need a name and password aren't supported yet, and Mosh can't use a proxy.

With a jump host, the jump host's own proxy is used. If it has none, the server's is used to reach the jump host.

## Multi-Hop ProxyJump Chains

Any host in your vault can route through one or more bastion hosts without enabling SSH agent forwarding:

1. Open a host in the **Host Editor** and select a **ProxyJump bastion** (or import `ProxyJump` directives from `~/.ssh/config`).
2. Every hop in the chain is verified against your vault's strict host-key policy.
3. ProxyJump cycles are detected automatically both at connect time and in **Ops & Security → Vault Health Audit**.

## Port-Forwarding Tunnels (`-L`, `-R`, `-D`)

All forwarding runs in pure Rust with bounded buffers and live connection/byte counters:

- **Local (`-L`):** Binds a local port (e.g. `127.0.0.1:5432`) and forwards traffic through the SSH session to a remote target (`127.0.0.1:5432`).
- **Remote (`-R`):** Requests a listening port on the remote SSH server and forwards incoming connections back to a local target.
- **Dynamic SOCKS5 (`-D`):** Starts an RFC 1928 SOCKS5 proxy (IPv4, IPv6, and domain resolution) over the SSH session.

Open **Port forwarding** in the desktop app, select a tunnel, and click **Start** or **Stop**. If its host isn't connected, **Connect and start** does both. With **Start when the host connects**, a tunnel starts by itself, also after a reconnect. All tunnels shut down automatically when you lock your vault.
