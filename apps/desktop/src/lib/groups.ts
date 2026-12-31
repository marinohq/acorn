import type { CredentialSummary, GroupSummary, HostSummary } from "../types";

type Shared = Pick<HostSummary, "username" | "credentialId" | "jumpHosts">;

/** Deeper groups than this are a mistake. It also ends a circle. As in the core. */
const MAX_DEPTH = 16;

/** Whether `host` is one of these jump hosts, or on the way to one. */
function leadsThrough(jumps: readonly string[], host: string, byId: Map<string, HostSummary>) {
  const seen = new Set<string>();
  const next = [...jumps];
  for (let id = next.pop(); id !== undefined; id = next.pop()) {
    if (id === host) return true;
    if (seen.has(id)) continue;
    seen.add(id);
    next.push(...(byId.get(id)?.jumpHosts ?? []));
  }
  return false;
}

/**
 * The hosts as they connect: with what their groups give them. To show, never to save. The core
 * decides (`complete_host`), so both have to say the same: `groups.test.ts` has its cases.
 */
export function completeHosts(
  hosts: readonly HostSummary[],
  groups: readonly GroupSummary[],
  credentials: readonly CredentialSummary[],
): HostSummary[] {
  const byId = new Map(hosts.map((h) => [h.id, h]));
  const groupById = new Map(groups.map((g) => [g.id, g]));
  const loginOf = (id: string | null) =>
    (id && credentials.find((c) => c.id === id)?.username) || null;
  return hosts.map((h) => {
    if (!h.groupId) return h;
    const out: Shared = {
      username: loginOf(h.credentialId) ?? h.username,
      credentialId: h.credentialId,
      jumpHosts: h.jumpHosts ?? [],
    };
    let g = groupById.get(h.groupId);
    for (let i = 0; g && i < MAX_DEPTH; i++) {
      const taken = out.credentialId ? null : g.credentialId;
      out.credentialId ??= taken;
      out.username ??= loginOf(taken) ?? g.username;
      if (!out.jumpHosts?.length && !leadsThrough(g.jumpHosts, h.id, byId))
        out.jumpHosts = g.jumpHosts;
      g = g.parentId ? groupById.get(g.parentId) : undefined;
    }
    const same =
      out.username === h.username &&
      out.credentialId === h.credentialId &&
      (out.jumpHosts ?? []).join() === (h.jumpHosts ?? []).join();
    return same ? h : { ...h, ...out };
  });
}
