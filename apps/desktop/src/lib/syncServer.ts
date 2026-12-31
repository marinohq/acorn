import type { HostSummary } from "../types";

/** The folder on a server when the user names no other. The same as in Rust (core-sync-ssh). */
export const DEFAULT_SERVER_FOLDER = "acorn-sync";

/** Whether `typed`, as in `user@address:port`, leads to this saved server. */
export function isAddressOf(
  host: Pick<HostSummary, "hostname" | "port" | "username">,
  typed: string,
): boolean {
  const at = typed.trim().replace(/^ssh:\/\//, "");
  const user = at.includes("@") ? at.slice(0, at.lastIndexOf("@")) : null;
  const rest = at.slice(at.lastIndexOf("@") + 1);
  const names = [host.hostname, `[${host.hostname}]`];
  const same = names.some(
    (n) =>
      rest.toLowerCase() === `${n}:${host.port}`.toLowerCase() ||
      (host.port === 22 && rest.toLowerCase() === n.toLowerCase()),
  );
  return same && (!user || !host.username || user === host.username);
}
