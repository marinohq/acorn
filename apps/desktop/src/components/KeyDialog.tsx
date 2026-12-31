import { Check, Copy, KeyRound, Server } from "lucide-react";
import { useState } from "react";
import type { BackendClient } from "../api/client";
import type { CredentialSummary } from "../types";
import { Form } from "./Form";
import { Select } from "./Select";
import type { SftpSession } from "./SftpView";
import type { Notify } from "./Toasts";
import { errorText, Modal, Spinner } from "./ui";

interface Props {
  client: BackendClient;
  /** Show an existing key instead of creating one. */
  credential?: CredentialSummary;
  /** Connected servers the key can be installed on. */
  sessions: SftpSession[];
  onCreated: () => void;
  onClose: () => void;
  notify: Notify;
  initialPublicKey?: string;
}

/** Create a key, then hand over its public half: copy it, or install it on a server. */
export function KeyDialog({
  client,
  credential: existing,
  initialPublicKey,
  sessions,
  onCreated,
  onClose,
  notify,
}: Props) {
  const [label, setLabel] = useState("");
  const [credential, setCredential] = useState(existing);
  const [publicKey, setPublicKey] = useState(initialPublicKey ?? "");
  const [target, setTarget] = useState(sessions[0]?.sessionId ?? "");
  const [installed, setInstalled] = useState<ReadonlySet<string>>(new Set());
  const [copied, setCopied] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function run(fn: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  const create = () =>
    run(async () => {
      if (!client.generateKey) return;
      const res = await client.generateKey(label.trim());
      setCredential(res.credential);
      setPublicKey(res.publicKey);
      onCreated();
    });

  const install = () =>
    run(async () => {
      if (!credential || !client.installKey) return;
      const added = await client.installKey(credential.id, target);
      setInstalled((s) => new Set(s).add(target));
      const name = sessions.find((s) => s.sessionId === target)?.title ?? "the server";
      notify(added ? `Key installed on ${name}` : `${name} already had this key`, "success");
    });

  return (
    <Modal
      title={credential ? credential.label : "Create an SSH key"}
      description={
        credential
          ? "This public key is safe to share. The private key stays encrypted in your vault."
          : "An Ed25519 key, made on this device and encrypted into your vault."
      }
      icon={<KeyRound size={18} />}
      onClose={onClose}
      footer={
        credential ? (
          <button type="button" className="btn btn-primary" onClick={onClose}>
            Done
          </button>
        ) : (
          <button
            type="submit"
            form="key-form"
            className="btn btn-primary"
            disabled={busy || !label.trim()}
          >
            {busy && <Spinner />} Create key
          </button>
        )
      }
    >
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
      {!credential && (
        <Form
          id="key-form"
          onSubmit={(e) => {
            e.preventDefault();
            void create();
          }}
        >
          <label className="field">
            <span>Key name</span>
            <input
              value={label}
              maxLength={100}
              placeholder="laptop"
              // biome-ignore lint/a11y/noAutofocus: the dialog has a single field
              autoFocus
              onChange={(e) => setLabel(e.target.value)}
            />
          </label>
        </Form>
      )}
      {credential && (
        <div className="form-stack">
          <div className="public-key">
            <code>{publicKey}</code>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => {
                void navigator.clipboard?.writeText(publicKey);
                setCopied(true);
              }}
            >
              {copied ? <Check size={14} /> : <Copy size={14} />} {copied ? "Copied" : "Copy"}
            </button>
          </div>
          {sessions.length > 0 ? (
            <div className="row">
              <Server size={14} aria-hidden="true" />
              <Select
                label="Install on"
                labelHidden
                value={target}
                onChange={setTarget}
                options={sessions.map((s) => ({ value: s.sessionId, label: s.title }))}
              />
              <button
                type="button"
                className="btn"
                disabled={busy || installed.has(target)}
                onClick={() => void install()}
              >
                {busy ? <Spinner /> : installed.has(target) && <Check size={14} />}{" "}
                {installed.has(target) ? "Installed" : "Install on server"}
              </button>
            </div>
          ) : (
            <p className="muted small">
              Connect to a server to install this key there with one click.
            </p>
          )}
        </div>
      )}
    </Modal>
  );
}
