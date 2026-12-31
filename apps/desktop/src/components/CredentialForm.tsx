import { Eye, EyeOff } from "lucide-react";
import { type FormEvent, useState } from "react";
import type { CredentialMethod, CredentialSummary, NewCredentialInput } from "../types";
import { Form } from "./Form";
import { errorText, Segmented } from "./ui";

interface Props {
  onCreate: (input: NewCredentialInput) => Promise<CredentialSummary>;
  onCreated: (c: CredentialSummary) => void;
  onCancel?: () => void;
}

/**
 * New-credential form. Secret fields are cleared from React state the moment
 * the form is submitted; only non-secret metadata ever comes back from the backend.
 */
export function CredentialForm({ onCreate, onCreated, onCancel }: Props) {
  const [label, setLabel] = useState("");
  const [username, setUsername] = useState("");
  const [method, setMethod] = useState<CredentialMethod>("private_key");
  const [password, setPassword] = useState("");
  const [privateKey, setPrivateKey] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [certificate, setCertificate] = useState("");
  const [reveal, setReveal] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(e: FormEvent) {
    e.preventDefault();
    e.stopPropagation();
    setError(null);
    const pw = password;
    const pk = privateKey;
    const pp = passphrase;
    setPassword("");
    setPrivateKey("");
    setPassphrase("");
    const base = { label: label.trim(), username: username.trim() || null };
    const payload: NewCredentialInput =
      method === "password"
        ? { ...base, method: "password", password: pw }
        : method === "private_key"
          ? {
              ...base,
              method: "private_key",
              privateKey: pk,
              passphrase: pp || null,
              certificate: certificate.trim() || null,
            }
          : { ...base, method: "agent" };
    setBusy(true);
    try {
      const created = await onCreate(payload);
      onCreated(created);
      setLabel("");
      setUsername("");
      setCertificate("");
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Form className="form-card" onSubmit={submit} aria-label="Create credential">
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
      <Segmented<CredentialMethod>
        label="Authentication method"
        value={method}
        onChange={setMethod}
        options={[
          { value: "private_key", label: "Private key" },
          { value: "password", label: "Password" },
          { value: "agent", label: "SSH agent" },
        ]}
      />
      <div className="grid-2">
        <label className="field">
          <span>Credential label</span>
          <input
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            placeholder="ops-ed25519"
            required
          />
        </label>
        <label className="field">
          <span>Default username</span>
          <input
            value={username}
            onChange={(e) => setUsername(e.target.value)}
            placeholder="optional"
            autoComplete="off"
          />
        </label>
      </div>
      {method === "password" && (
        <label className="field">
          <span>Password</span>
          <span className="input-affix">
            <input
              type={reveal ? "text" : "password"}
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              autoComplete="off"
              required
            />
            <button
              type="button"
              className="icon-btn"
              aria-label={reveal ? "Hide password" : "Show password"}
              onClick={() => setReveal((v) => !v)}
            >
              {reveal ? <EyeOff size={15} /> : <Eye size={15} />}
            </button>
          </span>
        </label>
      )}
      {method === "private_key" && (
        <>
          <label className="field">
            <span>Private key (OpenSSH or PEM)</span>
            <textarea
              className="mono"
              rows={4}
              value={privateKey}
              spellCheck={false}
              placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
              onChange={(e) => setPrivateKey(e.target.value)}
              required
            />
          </label>
          <label className="field">
            <span>Passphrase (optional)</span>
            <input
              type="password"
              value={passphrase}
              autoComplete="off"
              onChange={(e) => setPassphrase(e.target.value)}
            />
          </label>
          <label className="field">
            <span>Certificate (optional)</span>
            <textarea
              className="mono"
              rows={2}
              value={certificate}
              spellCheck={false}
              placeholder="ssh-ed25519-cert-v01@openssh.com … (the -cert.pub file)"
              onChange={(e) => setCertificate(e.target.value)}
            />
          </label>
        </>
      )}
      {method === "agent" && (
        <p className="muted small">
          Signs with keys from your running SSH agent (<code>SSH_AUTH_SOCK</code>). Nothing secret
          is stored.
        </p>
      )}
      <p className="muted small">Encrypted into your vault. It never comes back to this window.</p>
      <div className="row-end">
        {onCancel && (
          <button type="button" className="btn" onClick={onCancel}>
            Cancel
          </button>
        )}
        <button type="submit" className="btn btn-primary" disabled={busy}>
          Save credential
        </button>
      </div>
    </Form>
  );
}
