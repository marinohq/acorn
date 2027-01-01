import { useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import type { NetworkDevices } from "../types";
import { errorText, Modal, Spinner } from "./ui";

interface Props {
  client: BackendClient;
  onClose: () => void;
  onImported: (count: number) => void;
}

/** Choose devices from the private networks this computer is in, and save them as hosts. */
export function NetworkDialog({ client, onClose, onImported }: Props) {
  const [found, setFound] = useState<NetworkDevices | null>(null);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let over = false;
    client
      .networkDevices?.()
      .then((r) => !over && setFound(r))
      .catch((err) => !over && setError(errorText(err)));
    return () => {
      over = true;
    };
  }, [client]);

  async function add() {
    setBusy(true);
    setError(null);
    try {
      onImported((await client.networkImport?.([...chosen])) ?? 0);
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }

  const devices = found?.devices ?? [];
  const nothingInstalled = found && !found.networks.length && !found.problems.length;
  return (
    <Modal
      title="Add devices from Tailscale or NetBird"
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy || chosen.size === 0}
            onClick={() => void add()}
          >
            {busy && <Spinner />} Add {chosen.size === 1 ? "1 host" : `${chosen.size} hosts`}
          </button>
        </>
      }
    >
      <div className="form-stack">
        <p className="muted small">
          Acorn asks Tailscale or NetBird on this computer which devices they know. Nothing in your
          network is changed. Devices without an SSH server can't be opened.
        </p>
        {!found && !error && (
          <p className="row" role="status">
            <Spinner /> Asking…
          </p>
        )}
        {nothingInstalled && <p>Neither Tailscale nor NetBird was found on this computer.</p>}
        {found && found.networks.length > 0 && devices.length === 0 && (
          <p>No other computers are in this network.</p>
        )}
        {found?.problems.map((p) => (
          <div key={p} className="alert alert-warn" role="status">
            {p}
          </div>
        ))}
        {devices.length > 0 && (
          <ul className="device-list">
            {devices.map((d) => (
              <li key={`${d.network} ${d.address}`}>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={d.known || chosen.has(d.address)}
                    disabled={d.known || busy}
                    onChange={(e) => {
                      const next = new Set(chosen);
                      if (e.target.checked) next.add(d.address);
                      else next.delete(d.address);
                      setChosen(next);
                    }}
                  />
                  <span>
                    {d.name}{" "}
                    <span className="muted small">
                      {[
                        d.address,
                        d.os,
                        d.known ? "already added" : d.online ? "online" : "offline",
                      ]
                        .filter(Boolean)
                        .join(", ")}
                    </span>
                  </span>
                </label>
              </li>
            ))}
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
