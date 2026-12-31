import { ChevronRight, Pencil } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useMemo, useRef, useState } from "react";
import type { Way } from "../lib/ways";
import type { GroupSummary, HostSummary } from "../types";
import { LongList } from "./LongList";
import { IconButton } from "./ui";

/** So many servers fan out from a stop. More of them hang on a straight line, drawn as they come. */
const FAN = 8;
/** With more servers than this the map starts folded: only the ways, not everything behind them. */
const MANY = 40;
/** In heights of a row, as in app.css. */
const GAP = 0.35;
/** A map no taller than this has this computer in the middle, a taller one at its first stop. */
const TALL = 10;
const COLOURS = 3;

const KIND = {
  jump: "through this server",
  proxy: "through this proxy",
  group: "group, straight there",
  direct: "nothing in between",
};

interface Props {
  ways: readonly Way[];
  /** One server, as an `li` with its button. Must stay the same while nothing changes. */
  children: (h: HostSummary) => ReactNode;
  /** Everything here was asked for, so nothing is folded away. */
  filtering: boolean;
  /** Ways that lead to these start open. */
  inUse: ReadonlySet<string>;
  /** Their connection broke. */
  lost: ReadonlySet<string>;
  onEditGroup?: (g: GroupSummary) => void;
}

interface Drawn extends Way {
  open: boolean;
  /** Whether the servers fan out, rather than hang on a line. */
  fan: boolean;
  shown: readonly HostSummary[];
  hidden: number;
  /** Where it starts and where its stop is, in rows from the top of the map. */
  top: number;
  stop: number;
  rows: number;
}

/**
 * The servers as a map: this computer, the ways that lead away from it, and the servers at their
 * ends. Every row is as high as the next, so the lines are worked out from the numbers alone and
 * nothing has to be measured. The lines are only drawn; the buttons say everything in words.
 */
export function HostMap({ ways, children, filtering, inUse, lost, onEditGroup }: Props) {
  const [folded, setFolded] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [all, setAll] = useState<ReadonlySet<string>>(new Set());
  const root = useRef<HTMLDivElement>(null);
  const many = ways.reduce((n, w) => n + w.hosts.length, 0) > MANY;

  const { drawn, height } = useMemo(() => {
    let top = 0;
    const drawn = ways.map((w): Drawn => {
      const usual = many && ways.length > 1 && !w.hosts.some((h) => inUse.has(h.id));
      const open = filtering || !(folded.get(w.id) ?? usual);
      const fan = w.hosts.length <= FAN || !all.has(w.id);
      const shown = !open ? [] : fan ? w.hosts.slice(0, FAN) : w.hosts;
      const hidden = open ? w.hosts.length - shown.length : 0;
      const rows = Math.max(1, shown.length + (hidden > 0 ? 1 : 0));
      const at = {
        top,
        stop: top + (fan && shown.length > 0 ? shown.length / 2 : 0.5),
        rows,
      };
      top += rows + GAP;
      return { ...w, open, fan, shown, hidden, ...at };
    });
    return { drawn, height: Math.max(1, top - GAP) };
  }, [ways, many, filtering, folded, all, inUse]);
  const me = height <= TALL ? height / 2 : (drawn[0]?.stop ?? 0.5);

  const fold = (id: string, on: boolean) => setFolded((f) => new Map(f).set(id, on));

  function onKeyDown(e: KeyboardEvent) {
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    const here = (e.target as HTMLElement).closest<HTMLElement>("[data-map]");
    if (!here || !root.current) return;
    const steps = [...root.current.querySelectorAll<HTMLElement>("button[data-map], .host-main")];
    const server = !(e.target as HTMLElement).matches("button[data-map]");
    const main = server ? (e.target as HTMLElement).closest<HTMLElement>(".host-main") : here;
    if (!main) return; // One of the small buttons beside a server.
    const at = steps.indexOf(main);
    const way = drawn.find((w) => w.id === here.dataset.map);
    let to: HTMLElement | undefined;
    if (e.key === "ArrowDown") to = steps[at + 1];
    else if (e.key === "ArrowUp") to = steps[at - 1];
    else if (e.key === "Home") to = steps[0];
    else if (e.key === "End") to = steps.at(-1);
    else if (e.key === "ArrowLeft" && server)
      to = here.closest(".map-way")?.querySelector<HTMLElement>(".map-stop") ?? undefined;
    else if (e.key === "ArrowLeft" && way?.open && !filtering) fold(way.id, true);
    else if (e.key === "ArrowRight" && !server && way && !way.open) fold(way.id, false);
    else if (e.key === "ArrowRight" && !server) to = steps[at + 1];
    else return;
    e.preventDefault();
    to?.focus();
  }

  return (
    <div className="map">
      {/* biome-ignore lint/a11y/noStaticElementInteractions: arrow keys move between its buttons */}
      <div ref={root} className="map-plan" onKeyDown={onKeyDown}>
        <p className="map-me" style={{ top: `${(me / height) * 100}%` }}>
          <span>This computer</span>
          <span className="map-ring" aria-hidden="true" />
        </p>
        <Lines className="map-trunks" height={height}>
          {drawn.map((w, i) => (
            <path key={w.id} data-line={i % COLOURS} d={trunk(me, w.stop)} />
          ))}
        </Lines>
        <ul className="map-ways" aria-label="Ways to your servers">
          {drawn.map((w, i) => (
            <li
              key={w.id}
              className={`map-way${w.open ? "" : " is-folded"}${w.fan ? "" : " is-long"}`}
              data-line={i % COLOURS}
            >
              <div
                className={`map-head${w.stop > me ? " is-under" : ""}`}
                style={{ top: `calc(var(--map-row) * ${w.stop - w.top})` }}
              >
                <button
                  type="button"
                  className="map-stop"
                  data-map={w.id}
                  aria-expanded={w.open}
                  aria-label={`${w.label}, ${KIND[w.kind]}, ${w.hosts.length} ${w.hosts.length === 1 ? "server" : "servers"}`}
                  title={w.label}
                  disabled={filtering}
                  onClick={() => fold(w.id, w.open)}
                >
                  <span className="map-name">
                    <span>{w.label}</span>
                    <span className="map-count">{w.hosts.length}</span>
                    <ChevronRight size={12} aria-hidden="true" />
                  </span>
                  <span className="map-rings" aria-hidden="true">
                    {Array.from({ length: Math.max(1, w.stops) }, (_, n) => (
                      <span key={n} className={w.stops ? "map-ring" : "map-ring is-name"} />
                    ))}
                  </span>
                </button>
                {w.group && onEditGroup && (
                  <IconButton
                    label={`Edit group ${w.group.label}`}
                    onClick={() => w.group && onEditGroup(w.group)}
                  >
                    <Pencil size={13} />
                  </IconButton>
                )}
              </div>
              {w.open && w.fan && (
                <Lines className="map-fan" height={w.shown.length}>
                  {w.shown.map((h, n) => (
                    <path
                      key={h.id}
                      className={lost.has(h.id) ? "is-lost" : undefined}
                      d={curve(w.stop - w.top, n + 0.5)}
                    />
                  ))}
                </Lines>
              )}
              {w.open && (
                <ul
                  className="map-servers"
                  data-map={w.id}
                  aria-label={`Servers: ${w.label}`}
                  // The room of the rows that aren't made yet.
                  style={{ minHeight: `calc(var(--map-row) * ${w.shown.length})` }}
                >
                  <LongList as="li" items={w.shown}>
                    {children}
                  </LongList>
                </ul>
              )}
              {w.hidden > 0 && (
                <button
                  type="button"
                  className="map-more"
                  data-map={w.id}
                  onClick={(e) => {
                    // The button goes away. Its place in the row stays with the first new server.
                    const list = e.currentTarget.previousElementSibling;
                    setAll((a) => new Set(a).add(w.id));
                    requestAnimationFrame(() =>
                      list?.querySelectorAll<HTMLElement>(".host-main")[FAN]?.focus(),
                    );
                  }}
                >
                  Show {w.hidden} more
                </button>
              )}
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

/** Goes down close to this computer, so it doesn't run through the names of the stops above. */
const trunk = (from: number, to: number) => `M0 ${from}C25 ${from} 8 ${to} 40 ${to}H100`;
const curve = (from: number, to: number) => `M0 ${from}C50 ${from} 50 ${to} 100 ${to}`;

/** Drawn in rows from top to bottom and stretched to its place. */
function Lines({
  className,
  height,
  children,
}: {
  className: string;
  height: number;
  children: ReactNode;
}) {
  return (
    <svg
      className={className}
      viewBox={`0 0 100 ${height}`}
      preserveAspectRatio="none"
      style={{ height: `calc(var(--map-row) * ${height})` }}
      aria-hidden="true"
    >
      {children}
    </svg>
  );
}
