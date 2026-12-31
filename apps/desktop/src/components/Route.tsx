import { Laptop, Server, X } from "lucide-react";
import type { ReactNode, RefObject } from "react";
import { type Break, legsOf } from "../lib/trip";
import type { HostSummary } from "../types";
import { ServerIcon } from "./ServerIcon";

export interface Stop {
  label: string;
  /** Unknown for a quick connection, and for a jump host that was deleted. */
  host?: HostSummary;
  onOpen?: () => void;
  /** For an end that is no server. */
  icon?: ReactNode;
}

/**
 * The way to a server, drawn: this computer, the hosts in between, the server. The line is
 * dotted while nothing is connected, runs while connecting, closes once there is a session,
 * and breaks when it fails. The same drawing everywhere, so its state is known at a glance.
 */
export function Route({
  stops,
  state = "idle",
  label,
  tile,
  broken,
  answered = 0,
}: {
  stops: readonly Stop[];
  state?: "idle" | "ready" | "live" | "open" | "failed";
  /** Says it in words. Without it the drawing repeats what stands beside it, and isn't read out. */
  label?: string;
  /** The server's own tile, for the one that flies here. */
  tile?: RefObject<HTMLSpanElement | null>;
  /** Where it broke, for one that failed. Without it the whole line counts as broken. */
  broken?: Break;
  /** So many stops have answered while it is still connecting. */
  answered?: number;
}) {
  const legs = state === "failed" && broken ? legsOf(stops.length, broken) : null;
  const legOf = (i: number) => legs?.[i] ?? (state === "live" && i < answered ? "done" : null);
  return (
    <div className={`route is-${state}`} aria-hidden={label === undefined || undefined}>
      <ol aria-label={label}>
        <li>
          <span className="route-blank">
            <Laptop size={18} aria-hidden="true" />
          </span>
          <span className="sr-only">This computer</span>
        </li>
        {stops.map(({ label: name, host, onOpen, icon }, i) => {
          const node = (
            <span ref={i === stops.length - 1 ? tile : undefined} className="route-tile">
              {host ? (
                <ServerIcon host={host} size="lg" />
              ) : (
                <span className="route-blank">
                  {icon ?? <Server size={18} aria-hidden="true" />}
                </span>
              )}
            </span>
          );
          return (
            <li key={i} className={`route-leg${legOf(i) ? ` leg-${legOf(i)}` : ""}`}>
              <span className="route-link">
                <span className="route-packet" />
              </span>
              {legOf(i) === "gap" && (
                <span className="route-break">
                  <X size={14} strokeWidth={3} aria-hidden="true" />
                </span>
              )}
              {legOf(i) === "unsure" && <span className="route-break">?</span>}
              {onOpen ? (
                <button
                  type="button"
                  aria-label={`Show ${name}`}
                  title={`Show ${name}`}
                  onClick={onOpen}
                >
                  {node}
                </button>
              ) : (
                <>
                  {node}
                  <span className="sr-only">{name}</span>
                </>
              )}
            </li>
          );
        })}
      </ol>
      {/* A row of its own, so that a long name can use the room its neighbours leave. */}
      <div className="route-labels" aria-hidden="true">
        <span>This computer</span>
        {stops.map(({ label: name }, i) => (
          <span key={i} title={name}>
            {name}
          </span>
        ))}
      </div>
    </div>
  );
}

/** The same line in small: reached through another server. */
export function WayGlyph() {
  return (
    <svg width="22" height="8" viewBox="0 0 22 8" role="img" aria-label="through">
      <path d="M1 4h13" stroke="currentColor" strokeWidth="1.5" strokeDasharray="2 3" />
      <circle cx="18" cy="4" r="2.5" fill="currentColor" />
    </svg>
  );
}
