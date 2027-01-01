import { useCallback, useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import type { Notify } from "../components/Toasts";
import { errorText } from "../components/ui";
import type { ActiveTunnel, HostSummary, TunnelSummary } from "../types";

const CHANGED = "acorn:tunnels";

export interface TunnelOptions {
  client: BackendClient;
  hosts: readonly HostSummary[];
  /** sessionId of an open terminal for the host, if any. */
  sessionForHost: (hostId: string) => string | null;
  /** Opens a session to the host and resolves with its id (null when cancelled/failed). */
  connectForTunnel: (host: HostSummary) => Promise<string | null>;
  notify: Notify;
}

/** The saved tunnels, which of them run, and how to start and stop one. */
export function useTunnels({
  client,
  hosts,
  sessionForHost,
  connectForTunnel,
  notify,
}: TunnelOptions) {
  const [tunnels, setTunnels] = useState<TunnelSummary[]>([]);
  const [active, setActive] = useState<ActiveTunnel[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      if (client.listTunnels) setTunnels(await client.listTunnels());
      setFailed(null);
    } catch (err) {
      setFailed(errorText(err));
    } finally {
      setLoaded(true);
    }
    try {
      if (client.activeTunnels) setActive(await client.activeTunnels());
    } catch (err) {
      notify(errorText(err), "error");
    }
  }, [client, notify]);

  // With a list on screen nothing else would say that it is an old one.
  const some = tunnels.length > 0;
  useEffect(() => {
    if (failed !== null && some) notify(failed, "error");
  }, [failed, some, notify]);

  // Connecting for a tunnel can replace the page that started it, so every page hears of it.
  useEffect(() => {
    void load();
    window.addEventListener(CHANGED, load);
    return () => window.removeEventListener(CHANGED, load);
  }, [load]);

  // Live counters while something runs.
  useEffect(() => {
    if (active.length === 0 || !client.activeTunnels) return;
    const id = setInterval(() => {
      client
        .activeTunnels?.()
        .then(setActive)
        .catch(() => {});
    }, 2000);
    return () => clearInterval(id);
  }, [active.length, client]);

  async function start(t: TunnelSummary) {
    const host = hosts.find((h) => h.id === t.hostId);
    if (!host) {
      notify("The host for this tunnel no longer exists.", "error");
      return;
    }
    setBusyId(t.id);
    try {
      let sid = sessionForHost(t.hostId);
      if (!sid) sid = await connectForTunnel(host);
      if (!sid) return;
      await client.startTunnel?.(t.id, sid);
      notify(`${t.label} is up`, "success");
      window.dispatchEvent(new Event(CHANGED));
    } catch (err) {
      notify(errorText(err), "error");
    } finally {
      setBusyId(null);
    }
  }

  async function stop(t: TunnelSummary) {
    setBusyId(t.id);
    try {
      await client.stopTunnel?.(t.id);
      notify(`${t.label} stopped`);
      window.dispatchEvent(new Event(CHANGED));
    } catch (err) {
      notify(errorText(err), "error");
    } finally {
      setBusyId(null);
    }
  }

  const runOf = (t: TunnelSummary) => active.find((a) => a.tunnelId === t.id);
  return { tunnels, loaded, failed, runOf, busyId, load, start, stop };
}
