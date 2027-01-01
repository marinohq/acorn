import { AppWindow } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import type { VaultChoice } from "../types";
import { Form } from "./Form";
import { errorText, Modal, Spinner } from "./ui";

const USUAL = "Main vault";

/** Other vaults on this computer. Each opens in its own window, with its own password. */
export function VaultsDialog({ client, onClose }: { client: BackendClient; onClose: () => void }) {
  const [choice, setChoice] = useState<VaultChoice | null>(null);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let over = false;
    client
      .vaultsList?.()
      .then((c) => !over && setChoice(c))
      .catch((err) => !over && setError(errorText(err)));
    return () => {
      over = true;
    };
  }, [client]);

  async function open(which: string | null) {
    setBusy(true);
    setError(null);
    try {
      await client.vaultWindow?.(which);
      onClose();
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }

  function create(e: FormEvent) {
    e.preventDefault();
    void open(name);
  }

  const others = choice && [null, ...choice.names].filter((n) => n !== choice.current);
  return (
    <Modal
      title="Other vaults"
      onClose={onClose}
      footer={
        <button type="button" className="btn" onClick={onClose}>
          Close
        </button>
      }
    >
      <div className="form-stack">
        <p className="muted small">
          Keep work and home apart. Every vault has its own password, hosts, keys and settings, and
          opens in its own window. This window stays as it is.
        </p>
        {!choice && !error && (
          <p className="row" role="status">
            <Spinner /> Looking…
          </p>
        )}
        {others && others.length > 0 && (
          <ul className="device-list" aria-label="Vaults on this computer">
            {others.map((n) => (
              <li key={n ?? ""} className="row">
                <button
                  type="button"
                  className="btn"
                  disabled={busy || choice?.open.includes(n)}
                  onClick={() => void open(n)}
                >
                  <AppWindow size={15} aria-hidden="true" /> Open {n ?? USUAL}
                </button>
                {choice?.open.includes(n) && (
                  <span className="muted small">open in another window</span>
                )}
              </li>
            ))}
          </ul>
        )}
        <Form onSubmit={create} className="form-stack">
          <label className="field">
            <span>New vault</span>
            <input
              value={name}
              placeholder="Work"
              maxLength={40}
              onChange={(e) => {
                setName(e.target.value);
                setError(null);
              }}
            />
          </label>
          <button type="submit" className="btn btn-primary" disabled={busy || !name.trim()}>
            {busy && <Spinner />} Create in a new window
          </button>
        </Form>
        {error && (
          <div className="alert alert-error" role="alert">
            {error}
          </div>
        )}
      </div>
    </Modal>
  );
}
