// How far a connection got on its way. Only what a stop itself has shown: it asked something, or
// the core named it. What nobody knows is said as such.

/** Where a line broke. Stops are counted from this computer; the last one is the server. */
export interface Break {
  /** The stop that couldn't be reached or refused. `null`: not known. */
  at: number | null;
  /** So many stops, from the first on, are known to have answered. */
  answered: number;
  /** A session that ran was cut off. Nothing says at which stop. */
  lost?: boolean;
}

export type Leg = "done" | "gap" | "unsure" | "beyond";

export const NOT_KNOWN: Break = { at: null, answered: 0 };
export const LOST: Break = { ...NOT_KNOWN, lost: true };

/** Which stop a question comes from: a sign-in, or a host key to look at. */
export function stopAsking(
  stops: readonly { hostname?: string; port?: number }[],
  who: { hostname: string; port: number; isJumpHost?: boolean },
): number | null {
  if (who.isJumpHost === false) return stops.length - 1;
  // Twice the same address: the first is what is certain.
  const at = stops.findIndex((s) => s.hostname === who.hostname && s.port === who.port);
  return at < 0 ? null : at;
}

/** For one attempt. `hop`: the stop the core names, if it does. */
export function whereItBroke(stops: number, answered: number, hop?: number | null): Break {
  const at =
    typeof hop === "number" && Number.isInteger(hop) && hop >= 0 && hop < stops
      ? hop
      : // The server itself had asked for something, or there is nothing else that could break.
        answered >= stops || stops === 1
        ? stops - 1
        : null;
  return at === null ? { at, answered } : { at, answered: at };
}

export function legsOf(stops: number, { at, answered }: Break): Leg[] {
  return Array.from({ length: stops }, (_, i) =>
    at === null
      ? i < answered
        ? "done"
        : "unsure"
      : i < at
        ? "done"
        : i === at
          ? "gap"
          : "beyond",
  );
}

const list = (names: readonly string[]) =>
  names.length < 2 ? names.join() : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;

/** The same in words. */
export function whyBroken(names: readonly string[], { at, answered, lost }: Break): string {
  if (lost) return "The connection was lost.";
  const good = answered > 0 ? `${list(names.slice(0, answered))} answered. ` : "";
  if (at !== null) return `${good}It stopped at ${names[at]}.`;
  return good
    ? `${good}It stopped there or further on, and Acorn can't tell where.`
    : "It stopped somewhere on this way. Acorn can't tell at which stop.";
}
