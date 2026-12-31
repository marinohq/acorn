import type { HostSummary } from "../types";

/**
 * The hosts as this computer reaches them: the chosen address takes the place of the main one,
 * which moves to the others. To show, never to save. The backend decides the same way.
 */
export function atChosenAddress(
  hosts: readonly HostSummary[],
  chosen: Readonly<Record<string, string>>,
): HostSummary[] {
  return hosts.map((h) => {
    const at = chosen[h.id];
    if (!at || !h.otherAddresses?.includes(at)) return h;
    const rest = h.otherAddresses.filter((a) => a !== at);
    return { ...h, hostname: at, otherAddresses: [h.hostname, ...rest] };
  });
}
