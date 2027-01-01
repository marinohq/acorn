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
  return (
    <div className="sync-computers">
      <h3 id="sync-computers">Computers</h3>
      <ul aria-labelledby="sync-computers">
        {computers.map((c, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: two computers may have the same name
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
    </div>
  );
}
