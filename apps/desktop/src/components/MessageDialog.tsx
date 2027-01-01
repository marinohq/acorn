import { useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import type { FoundServer } from "../types";
import { errorText, Modal, Spinner } from "./ui";

interface Row extends FoundServer {
  chosen: boolean;
  label: string;
  user: string;
  keepPassword: boolean;
}

interface Props {
  client: BackendClient;
  onClose: () => void;
  /** `copied`: the message is still in the clipboard, though it should be gone. */
  onAdded: (count: number, copied: boolean) => void;
}

/** Hosts from a message somebody sent. Shows what was understood; the user decides. */
export function MessageDialog({ client, onClose, onAdded }: Props) {
  const [rows, setRows] = useState<Row[] | null>(null);
  /** Here only the page reads and clears the clipboard. */
  const [byPage, setByPage] = useState(false);
  const [clear, setClear] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let over = false;
    void (async () => {
      const own = await client.messageRead?.();
      const found = own ?? (await client.messageRead?.(await navigator.clipboard.readText())) ?? [];
      if (over) return;
      setByPage(!own);
      setRows(
        found.map((f) => ({
          ...f,
          chosen: !f.known,
          label: "",
          user: f.username ?? "",
          keepPassword: f.hasPassword,
        })),
      );
    })().catch((err) => !over && setError(errorText(err)));
    return () => {
      over = true;
      void client.messageForget?.().catch(() => {});
    };
  }, [client]);

  const change = (at: number, part: Partial<Row>) =>
    setRows((all) => all?.map((r, i) => (i === at ? { ...r, ...part } : r)) ?? null);
  const chosen = (rows ?? []).flatMap((r, index) =>
    r.chosen
      ? [{ index, label: r.label, username: r.user.trim() || null, keepPassword: r.keepPassword }]
      : [],
  );

  async function add() {
    setBusy(true);
    setError(null);
    try {
      // Somebody may have copied something else since.
      const ours =
        clear &&
        byPage &&
        (await navigator.clipboard
          .readText()
          .then((t) => client.messageCopied?.(t))
          .catch(() => true));
      const count = (await client.messageTake?.(chosen, clear)) ?? 0;
      const cleared =
        !ours ||
        (await navigator.clipboard.writeText("").then(
          () => true,
          () => false,
        ));
      onAdded(count, !cleared);
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }

  return (
    <Modal
      title="Add hosts from a copied message"
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy || chosen.length === 0}
            onClick={() => void add()}
          >
            {busy && <Spinner />} Add {chosen.length === 1 ? "1 host" : `${chosen.length} hosts`}
          </button>
        </>
      }
    >
      <div className="form-stack">
        <p className="muted small">
          Check that you know who sent it: a server gets whatever password you sign in with. Acorn
          doesn't connect by itself.
        </p>
        {!rows && !error && (
          <p className="row" role="status">
            <Spinner /> Reading what you copied…
          </p>
        )}
        {rows?.length === 0 && (
          <p role="status">
            No server in what you copied. Copy the whole message, with the address, and try again.
          </p>
        )}
        {rows?.some((r) => r.hasPassword) && (
          <label className="check">
            <input type="checkbox" checked={clear} onChange={(e) => setClear(e.target.checked)} />
            <span>
              Clear the clipboard afterwards{" "}
              <span className="muted small">
                Your clipboard history and the chat may still have the password.
              </span>
            </span>
          </label>
        )}
        {rows && rows.length > 0 && (
          <ul className="device-list" aria-label="Servers in the message">
            {rows.map((r, i) => {
              const address = r.port === 22 ? r.hostname : `${r.hostname}:${r.port}`;
              return (
                <li key={address} className="found-server">
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={r.chosen}
                      disabled={busy}
                      onChange={(e) => change(i, { chosen: e.target.checked })}
                    />
                    <span>
                      <span className="mono">{address}</span>{" "}
                      {r.known && <span className="muted small">already saved as {r.known}</span>}
                    </span>
                  </label>
                  {r.chosen && (
                    <>
                      <div className="grid-2">
                        <label className="field">
                          <span>Label</span>
                          <input
                            value={r.label}
                            placeholder={r.hostname}
                            onChange={(e) => change(i, { label: e.target.value })}
                          />
                        </label>
                        <label className="field">
                          <span>Username</span>
                          <input
                            value={r.user}
                            placeholder="Your name on this computer"
                            spellCheck={false}
                            onChange={(e) => change(i, { user: e.target.value })}
                          />
                        </label>
                      </div>
                      {r.hasPassword ? (
                        <label className="check">
                          <input
                            type="checkbox"
                            checked={r.keepPassword}
                            onChange={(e) => change(i, { keepPassword: e.target.checked })}
                          />
                          <span>Save its password in the vault</span>
                        </label>
                      ) : (
                        <p className="muted small">
                          No password that is clearly one. Acorn asks when you connect.
                        </p>
                      )}
                    </>
                  )}
                </li>
              );
            })}
          </ul>
        )}
        {error && (
          <div className="alert alert-error" role="alert">
            {error}
          </div>
        )}
      </div>
    </Modal>
  );
}
