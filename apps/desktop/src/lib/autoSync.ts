import { useEffect, useRef } from "react";
import type { BackendClient } from "../api/client";
import type { Notify } from "../components/Toasts";
import { errorText } from "../components/ui";
import type { SyncResult } from "../types";
import type { SyncServer } from "./settings";

/** After a change, long enough for several edits in a row to go out together. */
const AFTER_CHANGE_MS = 5_000;
const EVERY_MS = 60_000;

interface Options {
  client: BackendClient;
  /** The folder to sync with, or null while it is off or the vault is locked. */
  folder: string | null;
  /** The user's own server, instead of the folder. */
  server?: SyncServer | null;
  /** A new number starts over, also after a folder that went back in time stopped it. */
  restart?: number;
  /** Anything whose identity changes when the vault does. */
  changed: unknown;
  /** Another computer's changes are in the vault now. */
  onReceived: () => void;
  notify: Notify;
}

/** What another computer changed about opening this vault. The old secret no longer works here. */
export function secretsChanged(r: SyncResult): string | null {
  const what = [r.passwordChanged && "master password", r.recoveryChanged && "recovery key"].filter(
    Boolean,
  );
  if (!what.length) return null;
  return `The ${what.join(" and the ")} ${what.length > 1 ? "were" : "was"} changed on another computer. From now on, use the new ${what.length > 1 ? "ones" : "one"} here too.`;
}

export const notWritten = (why: string) =>
  `The folder could not be written: ${why}. The next sync tries again.`;

/** Keeps the vault and its sync folder in step: at unlock, after a change, and every minute. */
export function useAutoSync({
  client,
  folder,
  server,
  restart,
  changed,
  onReceived,
  notify,
}: Options) {
  const hostId = server?.hostId ?? null;
  const place = server ? server.folder : folder;
  const live = useRef({ onReceived, notify });
  live.current = { onReceived, notify };
  const run = useRef<(() => void) | null>(null);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `restart` is a trigger
  useEffect(() => {
    if (hostId ? !client.syncServerNow : !place || !client.syncFolderNow) return;
    const once = async () =>
      hostId
        ? client.syncServerNow?.(hostId, place ?? "", false, false)
        : client.syncFolderNow?.(place ?? "", false, false);
    let over = false;
    let busy = false;
    let again = false;
    let failed = false;
    const damaged = new Set<string>();
    let missing = 0;
    const sync = async () => {
      if (over) return;
      if (busy) {
        again = true;
        return;
      }
      busy = true;
      try {
        const r = await once();
        if (over || !r) return;
        if (r.notWritten && !failed) live.current.notify(notWritten(r.notWritten), "error");
        failed = Boolean(r.notWritten);
        if (r.refused) {
          over = true;
          live.current.notify(
            `Couldn't sync: ${r.refused}. Syncing by itself has stopped until you sync in Vault & sync.`,
            "error",
          );
          return;
        }
        if (r.older) {
          // Only the user can say whether that was a restored backup or somebody else.
          over = true;
          live.current.notify(
            "The sync folder went back to an earlier state. Syncing has stopped: decide in Vault & sync.",
            "error",
          );
          return;
        }
        if (r.wouldDelete) {
          over = true;
          live.current.notify(
            `Another computer deleted ${r.wouldDelete} of your items. Syncing has stopped: decide in Vault & sync.`,
            "error",
          );
          return;
        }
        if (r.conflicts > 0)
          live.current.notify(
            `${r.conflicts} changed on both computers. The other version was kept as “… (other device)”.`,
          );
        // The same file is there again every minute. Once is enough.
        const news = r.damagedFiles.filter((f) => !damaged.has(f));
        for (const f of news) damaged.add(f);
        if (news.length > 0)
          live.current.notify(
            `Damaged in the sync folder, and skipped: ${news.join(", ")}. Another computer may write ${news.length > 1 ? "them" : "it"} again.`,
            "error",
          );
        const gone = r.missingComputers ?? 0;
        if (gone > missing)
          live.current.notify(
            `${gone === 1 ? "A computer" : `${gone} computers`} synced here before, and ${gone === 1 ? "its file is" : "their files are"} missing. If you didn't expect that, look in Vault & sync.`,
            "keep",
          );
        missing = gone;
        const note = secretsChanged(r);
        if (note) live.current.notify(note, "keep");
        if (r.received > 0 || r.conflicts > 0) live.current.onReceived();
      } catch (err) {
        // A slow drive isn't done with the last one. The next minute will do.
        if (errorText(err).includes("still running")) return;
        // A folder on a stick or a network drive comes and goes. Say so once, keep trying.
        if (!over && !failed) live.current.notify(`Couldn't sync: ${errorText(err)}`, "error");
        failed = true;
      } finally {
        busy = false;
        if (again) {
          again = false;
          void sync();
        }
      }
    };
    run.current = () => void sync();
    void sync();
    const id = setInterval(() => void sync(), EVERY_MS);
    return () => {
      over = true;
      run.current = null;
      clearInterval(id);
    };
  }, [client, hostId, place, restart]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `changed` is the trigger
  useEffect(() => {
    const id = setTimeout(() => run.current?.(), AFTER_CHANGE_MS);
    return () => clearTimeout(id);
  }, [changed]);
}
