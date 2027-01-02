import { X } from "lucide-react";
import { type Break, legsOf, whyBroken } from "../lib/trip";
import type { Stop } from "./Route";

/** The way to the server of a session in one line of text, with the gap where it broke. */
export function WayLine({
  stops,
  broken,
  ended,
  address,
}: {
  stops: readonly Stop[];
  broken?: Break;
  /** The shell is over. Nothing broke. */
  ended: boolean;
  address?: string;
}) {
  const legs = broken && !broken.lost ? legsOf(stops.length, broken) : [];
  const stopNames = stops.map((s) => s.label);
  const names = ["This computer", ...stopNames];
  const label = broken
    ? `The way here: ${whyBroken(stopNames, broken)}`
    : `The way here, ${ended ? "session ended" : "connected"}`;
  const full = `${names.join(" → ")}${address ? ` (${address})` : ""}`;
  return (
    <ol
      className="way-line"
      // biome-ignore lint/a11y/noNoninteractiveTabindex: its tooltip has the whole way and the address
      tabIndex={0}
      aria-label={label}
      // The stops in between are cut short first.
      title={full}
    >
      <li>
        <span>This computer</span>
      </li>
      {stops.map((s, i) => {
        const leg = legs[i] ?? (broken || ended ? "unsure" : "done");
        return (
          <li key={i} data-leg={leg}>
            <span className="way-leg" aria-hidden="true">
              {leg === "gap" && (
                <span className="way-break">
                  <X size={11} strokeWidth={3} />
                </span>
              )}
              {broken && leg === "unsure" && <span className="way-break">?</span>}
            </span>
            <span>
              {s.label}
              {leg === "gap" && <span className="sr-only"> (stopped here)</span>}
            </span>
          </li>
        );
      })}
    </ol>
  );
}
