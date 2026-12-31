import type { BackendClient } from "../api/client";
import type { HostSummary } from "../types";

/** What a host asked for once it is connected: its tunnels, and finding out what it runs. */
export async function afterConnect(
  client: BackendClient,
  host: Pick<HostSummary, "id" | "os">,
  sessionId: string,
  report: { failed: (tunnel: string, why: unknown) => void; os: (os: string) => void },
) {
  const system = async () => {
    if (host.os || !client.detectOs) return;
    // Routers and restricted accounts refuse. That's no reason to bother anyone.
    const os = await client.detectOs(sessionId, host.id).catch(() => null);
    if (os) report.os(os);
  };
  const tunnels = async () => {
    if (!client.listTunnels || !client.startTunnel) return;
    const wanted = (await client.listTunnels()).filter((t) => t.autoStart && t.hostId === host.id);
    if (wanted.length === 0) return;
    // Another tab of the same host may already carry them.
    const running = new Set(((await client.activeTunnels?.()) ?? []).map((t) => t.tunnelId));
    for (const t of wanted) {
      if (running.has(t.id)) continue;
      await client.startTunnel(t.id, sessionId).catch((err) => report.failed(t.label, err));
    }
  };
  await Promise.all([system(), tunnels().catch(() => {})]);
}
