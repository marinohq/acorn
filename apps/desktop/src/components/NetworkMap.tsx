import { ChevronRight } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useMemo, useRef, useState } from "react";
import { type Net, networkOf, type Place } from "../lib/network";
import type { HostSummary } from "../types";
import { LongList } from "./LongList";
import { EmptyState } from "./ui";

/** Deeper than this, lines would push the names out of a small window. */
const DEEPEST = 8;

interface Props {
  /** Those that fit the filter. */
  shown: readonly HostSummary[];
  hosts: readonly HostSummary[];
  filtering: boolean;
  /** One device as an `li`, with what is drawn in front of it and what it says about its place. */
  row: (h: HostSummary, lead?: ReactNode, place?: string) => ReactNode;
}

/** The end of a long port name tells it from the next one: `Gi1/0/10` and `Gi1/0/12`. */
export const portEnd = (port: string) => (port.length > 9 ? `…${port.slice(-8)}` : port);

/**
 * What is plugged into what: routers, switches and the devices on them, as a tree of rows. The
 * lines are only drawn. Every button says in words where its device hangs.
 */
export function NetworkMap({ shown, hosts, filtering, row }: Props) {
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const root = useRef<HTMLDivElement>(null);
  const net: Net = useMemo(
    () => networkOf(shown, hosts, filtering ? undefined : (id) => folded.has(id)),
    [shown, hosts, filtering, folded],
  );
  const names = useMemo(() => new Map(hosts.map((h) => [h.id, h.label])), [hosts]);

  const fold = (id: string, on: boolean) =>
    setFolded((f) => {
      const next = new Set(f);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });

  function onKeyDown(e: KeyboardEvent) {
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    const main = (e.target as HTMLElement).closest<HTMLElement>(".host-main");
    if (!main || !root.current) return;
    const steps = [...root.current.querySelectorAll<HTMLElement>(".host-main")];
    const at = steps.indexOf(main);
    const idOf = (el?: HTMLElement) => el?.closest<HTMLElement>("[data-host]")?.dataset.host;
    const here = net.rows.find((r) => r.host.id === idOf(main));
    let to: HTMLElement | undefined;
    if (e.key === "ArrowDown") to = steps[at + 1];
    else if (e.key === "ArrowUp") to = steps[at - 1];
    else if (e.key === "Home") to = steps[0];
    else if (e.key === "End") to = steps.at(-1);
    else if (e.key === "ArrowLeft" && here?.behind && here.open && !filtering)
      fold(here.host.id, true);
    else if (e.key === "ArrowLeft" && here) to = steps.find((s) => idOf(s) === here.host.uplink);
    else if (e.key === "ArrowRight" && here?.behind && !here.open) fold(here.host.id, false);
    else if (e.key === "ArrowRight" && here?.behind) to = steps[at + 1];
    else return;
    e.preventDefault();
    to?.focus();
  }

  const placed = (p: Place) =>
    row(
      p.host,
      <span className="net-lead">
        {p.lines.slice(-DEEPEST).map((on, i, all) => (
          <span
            key={i}
            aria-hidden="true"
            className={`net-line${on ? " goes-on" : ""}${i === all.length - 1 ? " is-end" : ""}`}
          />
        ))}
        {p.behind > 0 ? (
          <button
            type="button"
            className="net-slot net-fold"
            aria-expanded={p.open}
            aria-label={`${p.host.label}: ${p.behind} ${p.behind === 1 ? "device" : "devices"} behind it`}
            disabled={filtering}
            onClick={() => fold(p.host.id, p.open)}
          >
            <ChevronRight size={12} aria-hidden="true" />
            {p.behind}
          </button>
        ) : (
          <span className="net-slot net-cable" aria-hidden="true" />
        )}
        {p.depth > 0 && (
          <span
            className={`net-port${p.host.uplinkPort ? "" : " net-cable"}`}
            title={p.host.uplinkPort ? `Port ${p.host.uplinkPort}` : undefined}
            aria-hidden="true"
          >
            {p.host.uplinkPort && portEnd(p.host.uplinkPort)}
          </span>
        )}
      </span>,
      p.depth > 0
        ? `plugged into ${names.get(p.host.uplink ?? "")}${p.host.uplinkPort ? `, port ${p.host.uplinkPort}` : ""}`
        : undefined,
    );
  const unplaced = (h: HostSummary) => row(h);

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: arrow keys move between its buttons
    <div ref={root} className="map net" onKeyDown={onKeyDown}>
      {net.rows.length > 0 ? (
        <ul className="net-rows" aria-label="Devices, by what they are plugged into">
          <LongList as="li" items={net.rows}>
            {placed}
          </LongList>
        </ul>
      ) : (
        !filtering && (
          <EmptyState
            title="Draw your network"
            body="Say which switch, router or access point each device is plugged into. Choose the plug beside a device below. A connected server that runs lldpd can tell you too."
          />
        )
      )}
      {net.loose.length > 0 && (
        <section aria-label="Not placed yet">
          <h2 className="group-title">
            Not placed yet <span className="group-count">{net.loose.length}</span>
          </h2>
          <ul className="net-rows">
            <LongList as="li" items={net.loose}>
              {unplaced}
            </LongList>
          </ul>
        </section>
      )}
    </div>
  );
}
