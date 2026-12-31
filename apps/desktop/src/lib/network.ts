import type { HostSummary } from "../types";
import { inferHostVisual } from "./hostIcon";

/** One device in the drawing, from top to bottom. */
export interface Place {
  host: HostSummary;
  depth: number;
  /** For each device above it, whether that one's line goes on below this row. */
  lines: boolean[];
  /** How many devices hang on it, near and far. */
  behind: number;
  open: boolean;
}

export interface Net {
  rows: Place[];
  /** Plugged into nothing, and nothing into them. */
  loose: HostSummary[];
}

const byPort = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
const order = (a: HostSummary, b: HostSummary) =>
  byPort.compare(a.uplinkPort ?? "\uffff", b.uplinkPort ?? "\uffff") ||
  byPort.compare(a.label, b.label);

/**
 * The network as a tree. With a filter, `shown` are the hosts that fit; what they are plugged into
 * is drawn too. Two computers may have made a circle between two syncs: it is cut at one place, so
 * that every device is drawn exactly once.
 */
export function networkOf(
  shown: readonly HostSummary[],
  all: readonly HostSummary[],
  isFolded: (id: string) => boolean = () => false,
): Net {
  const byId = new Map(all.map((h) => [h.id, h]));
  const above = (h: HostSummary) =>
    h.uplink && h.uplink !== h.id ? byId.get(h.uplink) : undefined;
  const needed = new Set<string>();
  for (const h of shown)
    for (let at: HostSummary | undefined = h; at && !needed.has(at.id); at = above(at))
      needed.add(at.id);

  const below = new Map<string, HostSummary[]>();
  for (const h of all) {
    const up = above(h);
    if (up && needed.has(h.id)) below.set(up.id, [...(below.get(up.id) ?? []), h]);
  }
  for (const list of below.values()) list.sort(order);

  const rows: Place[] = [];
  const done = new Set<string>();
  // `hidden`: counted, but folded away.
  const walk = (host: HostSummary, lines: boolean[], hidden: boolean): number => {
    done.add(host.id);
    const row: Place = { host, depth: lines.length, lines, behind: 0, open: !isFolded(host.id) };
    if (!hidden) rows.push(row);
    const next = (below.get(host.id) ?? []).filter((h) => !done.has(h.id));
    // Taken all at once: a circle must not draw one of them deeper down.
    for (const h of next) done.add(h.id);
    next.forEach((h, i) => {
      row.behind += 1 + walk(h, [...lines, i < next.length - 1], hidden || !row.open);
    });
    return row.behind;
  };
  const loose: HostSummary[] = [];
  const tops = all.filter((h) => needed.has(h.id) && !above(h)).sort(order);
  for (const h of tops) {
    if (below.has(h.id)) walk(h, [], false);
    else {
      done.add(h.id);
      loose.push(h);
    }
  }
  for (const h of all) if (needed.has(h.id) && !done.has(h.id)) walk(h, [], false);
  return { rows, loose };
}

/** Icons of things that other things are plugged into. */
const GEAR = new Set([
  "router",
  "switch",
  "switch-l3",
  "access-point",
  "firewall",
  "modem",
  "wireless-bridge",
  "cell-gateway",
  "satellite",
  "patch-panel",
  "network",
  "cisco",
  "junipernetworks",
  "mikrotik",
  "ubiquiti",
  "fortinet",
  "paloaltonetworks",
  "tplink",
  "netgear",
  "openwrt",
  "pfsense",
  "opnsense",
]);

/** What `id` can be plugged into: everything but itself and what hangs on it. Switches first. */
export function devicesFor(id: string | undefined, all: readonly HostSummary[]): HostSummary[] {
  const byId = new Map(all.map((h) => [h.id, h]));
  const used = new Set(all.map((h) => h.uplink));
  const hangsOnIt = (h: HostSummary) => {
    const seen = new Set<string>();
    for (let at: HostSummary | undefined = h; at && !seen.has(at.id); ) {
      if (at.id === id) return true;
      seen.add(at.id);
      at = at.uplink ? byId.get(at.uplink) : undefined;
    }
    return false;
  };
  const rank = (h: HostSummary) =>
    used.has(h.id) ? 0 : GEAR.has(inferHostVisual(h).primary.id) ? 1 : 2;
  return all
    .filter((h) => !hangsOnIt(h))
    .sort((a, b) => rank(a) - rank(b) || byPort.compare(a.label, b.label));
}
