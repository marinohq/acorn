# Draw your network

**Hosts → Network** shows what is plugged into what: routers, switches, access points, and the devices on them.

```text
edge-router
└─ lan1 ── core-switch
           ├─ Gi1/0/1 ── pve-01
           ├─ Gi1/0/2 ── nas
           └─ Gi1/0/12 ─ ap-office
                         └─ laptop
```

It is only a drawing. How Acorn connects doesn't change. For servers you reach through other servers, use [jump hosts](tunnels-and-proxyjump.md); the **Map** layout shows those.

## Place a device

1. Add your router and switches as hosts, like any server. Choose **Router** or **Switch** under **Icon**.
2. Open **Hosts** and choose the **Network** layout.
3. Point at a device and choose the plug button.
4. Choose what it is **Plugged into**, and enter the **Port there** if you know it. Save.

The same two fields are in the host editor, under **Place in the network**.

Devices without a place are listed under **Not placed yet**. A device has one place. If it has two cables, choose the one it normally uses.

## Let a server tell you

Most managed switches and routers can introduce themselves to whatever is plugged into them. The method is called LLDP. A server that runs the free program `lldpd` remembers what it heard, and Acorn can ask for it.

On a Debian or Ubuntu server:

```sh
sudo apt install lldpd
sudo lldpcli show neighbors      # wait half a minute first
```

Then, in Acorn:

1. Connect to the server.
2. Go to **Hosts → Network** and choose **Ask a connected server**, then **Ask**.
3. Check each answer, such as **Plug nas into core-switch**, and choose it if it is right. The arrows turn it around.

If the neighbour isn't in your vault yet, **Add** opens a new host with its address.

Nothing is saved without your click, because any device on the same cable can claim any name.

| Acorn says | What to do |
|---|---|
| lldpd isn't installed there | Install the package `lldpd` and wait half a minute |
| This user may not ask it, or it isn't running | Sign in as `root`, or add your user to lldpd's group. On Debian and Ubuntu: `sudo usermod -aG _lldpd alex`, then connect again |
| It heard nobody | Turn on LLDP on the switch. Simple switches without management don't have it, and virtual machines usually hear only their host |

Acorn asks servers and switches that run `lldpd`. It doesn't read the tables of other switch systems, such as Cisco IOS, and it never scans your network for this.

## Find your way

- The number beside a device says how many hang on it. Click it to fold them away.
- The search keeps the devices above each result, so you see where it hangs.
- Arrow keys: up and down move, left folds or goes to the device above, right unfolds.

The drawing is part of your vault: encrypted, and [synced](self-hosting.md) with your other computers. `acorn-tui` shows **Plugged into** in the details of a host.
