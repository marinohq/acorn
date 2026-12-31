export interface Sample {
  at: number;
  bytes: number;
}

/** Long enough to be calm, short enough to notice a change. */
const WINDOW_MS = 5000;
/** Before this, the number would jump around. */
const MIN_MS = 800;

/** Adds what was copied by now, and drops what is too old to matter. */
export function addSample(samples: readonly Sample[], next: Sample): Sample[] {
  const last = samples.at(-1);
  // Fewer bytes than before: it began again.
  if (last && next.bytes < last.bytes) return [next];
  if (last && next.at <= last.at) return [...samples];
  return [...samples.filter((s) => next.at - s.at <= WINDOW_MS), next];
}

/** Bytes a second over the last few seconds, or null while it's too early to tell. */
export function rateOf(samples: readonly Sample[]): number | null {
  const [first, last] = [samples[0], samples.at(-1)];
  if (!first || !last || last.at - first.at < MIN_MS) return null;
  return ((last.bytes - first.bytes) * 1000) / (last.at - first.at);
}

/** "9 s", "4 min", "2 h 10 min". */
export function formatLeft(seconds: number): string {
  if (seconds < 60) return `${Math.max(1, Math.ceil(seconds))} s`;
  const minutes = Math.ceil(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  const rest = minutes % 60;
  return `${Math.floor(minutes / 60)} h${rest ? ` ${rest} min` : ""}`;
}
