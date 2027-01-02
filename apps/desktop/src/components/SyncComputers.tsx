import { useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import { formatAgo } from "../lib/hostColor";
import { shownName } from "../lib/shownName";
import type { SyncComputer } from "../types";
import type { Notify } from "./Toasts";
import { ConfirmDialog, errorText } from "./ui";

/** Which computers sync this vault, as the last sync found them. `after` is the newest result. */
export function SyncComputers({
  client,
  after,
  notify,
}: {
  client: BackendClient;
  after: unknown;
  notify: Notify;
}) {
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
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const missing = computers.filter((c) => c.missing).length;
  const forget = () => {
    setBusy(true);
    void client
      .syncForgetMissing?.(missing)
      .then(() => setComputers((all) => all.filter((c) => !c.missing)))
      .catch(async (err) => {
        notify(errorText(err), "error");
        const now = await client.syncComputers?.().catch(() => null);
        if (now) setComputers(now);
      })
      .finally(() => {
        setBusy(false);
        setAsking(false);
      });
  };
  if (!computers.length) return null;
  return (
    <div className="sync-computers">
      <h3 id="sync-computers">Computers</h3>
      <ul aria-labelledby="sync-computers">
        {computers
          .filter((c) => !c.missing)
          .map((c, i) => (
            <li key={i}>
              <span>
                {c.name ? shownName(c.name) : "Without a name"}{" "}
                {c.isThis && <span className="muted">(this one)</span>}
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
        <p className="alert alert-warn small" role="status">
          {missing === 1
            ? "1 computer synced here before, and its file is missing or can't be read."
            : `${missing} computers synced here before, and their files are missing or can't be read.`}{" "}
          That is normal after moving the folder, or while files still arrive. Otherwise somebody
          may be holding back changes.{" "}
          {client.syncForgetMissing && (
            <button type="button" className="btn btn-sm" onClick={() => setAsking(true)}>
              {missing === 1 ? "I don't use it any more" : "I don't use them any more"}
            </button>
          )}
        </p>
      )}
      {asking && missing > 0 && (
        <ConfirmDialog
          title={missing === 1 ? "Forget this computer?" : `Forget these ${missing} computers?`}
          body={
            <p>
              Do this only if you gave {missing === 1 ? "it" : "them"} away or set{" "}
              {missing === 1 ? "it" : "them"} up again. Acorn then no longer notices if somebody
              puts back old files of {missing === 1 ? "that computer" : "those computers"}. Your
              servers and passwords stay.
            </p>
          }
          confirmLabel="Forget"
          busy={busy}
          onConfirm={forget}
          onCancel={() => setAsking(false)}
        />
      )}
    </div>
  );
}
