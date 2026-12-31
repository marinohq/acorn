import type { GroupSummary, HostSummary } from "../types";

/** Servers that are reached the same way. */
export interface Way {
  id: string;
  /** `group`: straight there too, only known by the name of the group. */
  kind: "jump" | "proxy" | "group" | "direct";
  label: string;
  /** How many servers lie in between. */
  stops: number;
  hosts: HostSummary[];
  /** The group all of them are in. */
  group?: GroupSummary;
}

/**
 * All jump hosts on the way to `host`, in the order they are connected: those of a jump host come
 * before it. The core counts the stops like this (`collect_jump_hops`). `hosts` with what their
 * groups give them, see `completeHosts`.
 */
export function jumpsOf(host: HostSummary, hosts: ReadonlyMap<string, HostSummary>): string[] {
  const seen = new Set([host.id]);
  const out: string[] = [];
  const follow = (ids: readonly string[] = []) => {
    for (const id of ids) {
      if (seen.has(id)) continue;
      seen.add(id);
      follow(hosts.get(id)?.jumpHosts);
      out.push(id);
    }
  };
  follow(host.jumpHosts);
  return out;
}

const ORDER = ["jump", "proxy", "group", "direct"] as const;

/** `host:port` of a proxy. Never the name and password an address may hold. */
function proxyName(proxy: string): string {
  const rest = proxy.replace(/^\w+:\/\//, "").replace(/\/.*$/, "");
  return rest.slice(rest.lastIndexOf("@") + 1) || "Proxy";
}

/** Sort `hosts` by the way that leads to them. They keep their order. */
export function waysOf(
  hosts: readonly HostSummary[],
  all: readonly HostSummary[],
  groups: readonly GroupSummary[],
): Way[] {
  const byId = new Map(all.map((h) => [h.id, h]));
  const groupById = new Map(groups.map((g) => [g.id, g]));
  const ways = new Map<string, Way>();
  for (const h of hosts) {
    const jumps = jumpsOf(h, byId);
    const group = h.groupId ? groupById.get(h.groupId) : undefined;
    const way: Omit<Way, "hosts" | "group"> = jumps.length
      ? {
          id: `jump:${jumps.join()}`,
          kind: "jump",
          label: jumps.map((id) => byId.get(id)?.label ?? "Deleted host").join(" → "),
          stops: jumps.length,
        }
      : h.proxy
        ? { id: `proxy:${h.proxy}`, kind: "proxy", label: proxyName(h.proxy), stops: 1 }
        : group
          ? { id: `group:${group.id}`, kind: "group", label: group.label, stops: 0 }
          : { id: "direct", kind: "direct", label: "Straight there", stops: 0 };
    const known = ways.get(way.id);
    if (!known) ways.set(way.id, { ...way, hosts: [h], group });
    else {
      known.hosts.push(h);
      if (known.group !== group) known.group = undefined;
    }
  }
  return [...ways.values()].sort(
    (a, b) => ORDER.indexOf(a.kind) - ORDER.indexOf(b.kind) || a.label.localeCompare(b.label),
  );
}
