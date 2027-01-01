import { type Break, legsOf } from "../lib/trip";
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
  const state = broken ? "connection lost" : ended ? "session ended" : "connected";
  const names = ["This computer", ...stops.map((s) => s.label)];
  return (
    <ol
      className="way-line"
      aria-label={`The way here, ${state}`}
      // The stops in between are cut short first.
      title={`${names.join(" → ")}${address ? ` (${address})` : ""}`}
    >
      <li>
        <span>This computer</span>
      </li>
      {stops.map((s, i) => (
        <li key={i} data-leg={legs[i] ?? (broken || ended ? "unsure" : "done")}>
          <span className="way-leg" aria-hidden="true" />
          <span>{s.label}</span>
        </li>
      ))}
    </ol>
  );
}
