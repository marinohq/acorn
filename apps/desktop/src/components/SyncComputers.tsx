import { useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import { formatAgo } from "../lib/hostColor";
import type { SyncComputer } from "../types";

/** Which computers sync this vault, as the last sync found them. `after` is the newest result. */
export function SyncComputers({ client, after }: { client: BackendClient; after: unknown }) {
  const [computers, setComputers] = useState<SyncComputer[]>([]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `after` is a trigger
  useEffect(() => {
    let gone = false;
    client
      .syncComputers?.()
      .then((c) => !gone && setComputers(c))
      .catch(() => {});
    return () => {
      gone = true;
    };
  }, [client, after]);
  if (!computers.length) return null;
  const missing = computers.filter((c) => c.missing).length;
  return (
    <div className="sync-computers">
      <h3 id="sync-computers">Computers</h3>
      <ul aria-labelledby="sync-computers">
        {computers
          .filter((c) => !c.missing)
          .map((c, i) => (
            <li key={i}>
              <span>
                {c.name ?? "Without a name"} {c.isThis && <span className="muted">(this one)</span>}
              </span>
              <span className="muted small">
                {c.wroteAt === null
                  ? "Last change unknown"
                  : `Last change sent: ${formatAgo(c.wroteAt).replace(/^(Just|Yes)/, (w) => w.toLowerCase())}`}
              </span>
            </li>
          ))}
      </ul>
      {missing > 0 && (
        <p className="muted small">
          {missing === 1
            ? "1 computer synced here before, and its file is not in the folder."
            : `${missing} computers synced here before, and their files are not in the folder.`}{" "}
          That is normal after moving the folder, or while files still arrive. Otherwise somebody
          may be holding back changes.
        </p>
      )}
    </div>
  );
}
