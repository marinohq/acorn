/** A command that ended in a shell which marks its commands (OSC 133). */
export interface CommandDone {
  ms: number;
  /** Not every shell says it. */
  exitCode?: number;
}

/** Shorter ones end before anybody has looked away. */
const LONG_MS = 10_000;

export const worthTelling = (ms: number, watched: boolean) => ms >= LONG_MS && !watched;

function duration(ms: number): string {
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s} s`;
  const [big, small, names] =
    s < 3600
      ? [Math.floor(s / 60), s % 60, ["min", "s"]]
      : [Math.floor(s / 3600), Math.floor((s % 3600) / 60), ["h", "min"]];
  return `${big} ${names[0]}${small ? ` ${small} ${names[1]}` : ""}`;
}

/** 130 and 143: ended by Ctrl+C or by `kill`. */
const STOPPED = [130, 143];
export const failed = ({ exitCode }: CommandDone) => !!exitCode && !STOPPED.includes(exitCode);

export function commandText(done: CommandDone): string {
  const { ms, exitCode } = done;
  const how =
    exitCode === undefined
      ? "ended"
      : exitCode === 0
        ? "finished"
        : failed(done)
          ? "failed"
          : "stopped";
  return `Command ${how} after ${duration(ms)}${failed(done) ? ` (exit code ${exitCode})` : ""}`;
}

export const doneText = (where: string, done: CommandDone): string =>
  `${where}: ${commandText(done).replace("C", "c")}`;
