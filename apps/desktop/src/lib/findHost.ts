import type { HostSummary } from "../types";
import { envName } from "./environment";
import { inferHostVisual } from "./hostIcon";
import { because, type Ranked, rank } from "./search";

/** As shown everywhere: user, name and a port that isn't the usual one. */
export const address = (h: Pick<HostSummary, "username" | "hostname" | "port">) =>
  `${h.username ? `${h.username}@` : ""}${h.hostname}${h.port === 22 ? "" : `:${h.port}`}`;

/** `user@host:2222` in its parts, or null if it can't be an address. An IPv6 address needs brackets for a port. */
export function parseAddress(text: string) {
  const m =
    /^(?:ssh:\/\/)?(?:(\S+)@)?(\[[0-9a-fA-F:]+\]|\w[\w.-]*|[0-9a-fA-F:]*:[0-9a-fA-F:]*:[0-9a-fA-F:]*)(?::(\d{1,5}))?$/.exec(
      text.trim(),
    );
  const port = Number(m?.[3] ?? 22);
  if (!m?.[2] || port < 1 || port > 65535) return null;
  return { username: m[1] ?? null, hostname: m[2].replace(/^\[|\]$/g, ""), port };
}

/** Hosts by name, address, tags, environment, or what their icon stands for ("switch"). */
export function rankHosts(hosts: readonly HostSummary[], query: string): Ranked<HostSummary>[] {
  return rank(hosts, query, (h) => [
    h.label,
    address(h),
    (h.otherAddresses ?? []).join(" "),
    h.tags.join(" "),
    envName(h.environment),
    inferHostVisual(h).primary.name,
  ]);
}

/** What a host was found by, if its name, address and environment don't show it. */
export const whyFound = (h: HostSummary, query: string) =>
  because(
    query,
    [h.label, address(h), envName(h.environment)],
    [...(h.otherAddresses ?? []), ...h.tags, inferHostVisual(h).primary.name],
  );

export const findHosts = (hosts: readonly HostSummary[], query: string) =>
  rankHosts(hosts, query).map((r) => r.item);
