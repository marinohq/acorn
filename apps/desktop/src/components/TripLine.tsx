import { type Break, whyBroken } from "../lib/trip";
import { Route, type Stop } from "./Route";

/**
 * The way to a server whose connection broke, above its terminal. It has a room of its own: lying
 * over the text it would hide lines nobody could scroll to.
 */
export function TripLine({
  way,
  broken,
  trying,
  answered,
}: {
  way: readonly Stop[];
  broken: Break;
  /** A new connection is being made. */
  trying: boolean;
  answered?: number;
}) {
  const names = way.map((s) => s.label);
  return (
    <div className="trip">
      <Route
        stops={way}
        state={trying ? "live" : "failed"}
        broken={broken}
        answered={trying ? answered : 0}
      />
      <p role="status">
        {trying ? `Trying the way to ${names.at(-1)} again.` : whyBroken(names, broken)}
      </p>
    </div>
  );
}
