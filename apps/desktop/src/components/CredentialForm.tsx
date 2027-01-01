import { Eye, EyeOff } from "lucide-react";
import { type FormEvent, useState } from "react";
import type { CredentialMethod, CredentialSummary, NewCredentialInput } from "../types";
import { Form } from "./Form";
import { errorText, Segmented } from "./ui";

interface Props {
  onCreate: (input: NewCredentialInput) => Promise<CredentialSummary>;
  onCreated: (c: CredentialSummary) => void;
  onCancel?: () => void;
  /** Change this one instead. Its secret isn't known here: it stays unless a new one is entered. */
  credential?: CredentialSummary;
  onUpdate?: (
    label: string,
    username: string | null,
    secret: NewCredentialInput | null,
  ) => Promise<CredentialSummary>;
}

/**
 * New-credential form. Secret fields are cleared from React state the moment
 * the form is submitted; only non-secret metadata ever comes back from the backend.
 */
export function CredentialForm({ onCreate, onCreated, onCancel, credential, onUpdate }: Props) {
  const [label, setLabel] = useState(credential?.label ?? "");
  const [username, setUsername] = useState(credential?.username ?? "");
  const [method, setMethod] = useState<CredentialMethod>(credential?.method ?? "private_key");
  const [replacing, setReplacing] = useState(!credential);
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
      const created =
        credential && onUpdate
          ? await onUpdate(base.label, base.username, replacing ? payload : null)
          : await onCreate(payload);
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
    <Form
      className="form-card"
      onSubmit={submit}
      aria-label={credential ? "Edit credential" : "Create credential"}
    >
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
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
      {credential && (
        <label className="check">
          <input
            type="checkbox"
            checked={replacing}
            onChange={(e) => setReplacing(e.target.checked)}
          />
          <span>Replace the secret</span>
        </label>
      )}
      {replacing && (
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
      )}
      {replacing && method === "password" && (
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
      {replacing && method === "private_key" && (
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
      {replacing && method === "agent" && (
        <p className="muted small">
          Signs with keys from your running SSH agent (<code>SSH_AUTH_SOCK</code>). Nothing secret
          is stored.
        </p>
      )}
      {!(replacing && method === "agent") && (
        <p className="muted small">
          {replacing
            ? "Encrypted into your vault. It never comes back to this window."
            : "What it signs in with stays as it is."}
        </p>
      )}
      <div className="row-end">
        {onCancel && (
          <button type="button" className="btn" onClick={onCancel}>
            Cancel
          </button>
        )}
        <button type="submit" className="btn btn-primary" disabled={busy}>
          {credential ? "Save changes" : "Save credential"}
        </button>
      </div>
    </Form>
  );
}
