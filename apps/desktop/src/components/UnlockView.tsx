import { Eye, EyeOff } from "lucide-react";
import { type FormEvent, useRef, useState } from "react";
import type { BackendClient } from "../api/client";
import { refuse } from "../lib/motion";
import type { VaultStatus } from "../types";
import { AuthLayout } from "./AuthLayout";
import { Form } from "./Form";
import { errorText, Spinner } from "./ui";
import { NewPassword, passwordProblem } from "./VaultSecrets";
import { VaultsDialog } from "./VaultsDialog";

interface Props {
  client: BackendClient;
  vaultName: string | null;
  mascotUrl?: string;
  onUnlocked: (status: VaultStatus) => void;
}

/** The backend's messages begin small, as parts of a sentence. */
const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

export function UnlockView({ client, vaultName, mascotUrl, onUnlocked }: Props) {
  const [mode, setMode] = useState<"password" | "recovery">("password");
  const [secretInput, setSecretInput] = useState("");
  const [reveal, setReveal] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** Opened with the recovery key, which also allows choosing a new password right away. */
  const [recovered, setRecovered] = useState<{ key: string; status: VaultStatus } | null>(null);
  const [choosing, setChoosing] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  function refused(why: string) {
    setError(why);
    inputRef.current?.focus();
    refuse(inputRef.current?.parentElement ?? null);
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    const value = secretInput;
    setSecretInput("");
    if (!value) {
      refused(mode === "password" ? "Enter your master password." : "Enter your recovery key.");
      return;
    }
    setBusy(true);
    try {
      if (mode === "password") onUnlocked(await client.unlockVault(value));
      else {
        const key = value.trim();
        const status = await client.unlockWithRecovery(key);
        if (client.changeMasterPassword) setRecovered({ key, status });
        else onUnlocked(status);
      }
    } catch (err) {
      refused(sentence(errorText(err)));
    } finally {
      setBusy(false);
    }
  }

  if (recovered)
    return (
      <AuthLayout mascotUrl={mascotUrl} part="new-password" move="on">
        <ChooseNewPassword
          client={client}
          recoveryKey={recovered.key}
          onDone={() => onUnlocked(recovered.status)}
        />
      </AuthLayout>
    );

  return (
    <AuthLayout mascotUrl={mascotUrl}>
      <h1 id="unlock-title">Unlock {vaultName ?? "vault"}</h1>
      <p className="muted">
        {mode === "password"
          ? "Enter your master password to open your hosts and keys."
          : "Enter the recovery key you saved when you created this vault."}
      </p>
      <Form
        onSubmit={handleSubmit}
        noValidate
        className="form-stack"
        aria-labelledby="unlock-title"
      >
        <label className="field">
          <span>{mode === "password" ? "Master password" : "Recovery key"}</span>
          <span className="input-affix">
            <input
              ref={inputRef}
              type={mode === "password" && !reveal ? "password" : "text"}
              value={secretInput}
              className={mode === "recovery" ? "mono" : undefined}
              onChange={(e) => {
                setSecretInput(e.target.value);
                setError(null);
              }}
              required
              aria-invalid={error ? true : undefined}
              aria-describedby="unlock-error"
              // biome-ignore lint/a11y/noAutofocus: the only task on this screen
              autoFocus
              spellCheck={false}
              autoComplete={mode === "password" ? "current-password" : "off"}
            />
            {mode === "password" && (
              <button
                type="button"
                className="icon-btn"
                aria-label={reveal ? "Hide password" : "Show password"}
                onClick={() => setReveal((v) => !v)}
              >
                {reveal ? <EyeOff size={15} /> : <Eye size={15} />}
              </button>
            )}
          </span>
        </label>
        {/* Its line is always kept free, so the button never moves away from under the pointer. */}
        <p id="unlock-error" className="auth-note text-danger">
          {error && <span role="alert">{error}</span>}
        </p>
        <button type="submit" className="btn btn-primary btn-lg" disabled={busy}>
          {busy ? <Spinner /> : null} {busy ? "Unlocking…" : "Unlock"}
        </button>
        <button
          type="button"
          className="btn btn-ghost"
          onClick={() => {
            setSecretInput("");
            setError(null);
            setMode(mode === "password" ? "recovery" : "password");
            inputRef.current?.focus();
          }}
        >
          {mode === "password" ? "Forgot your password?" : "Use master password"}
        </button>
        {client.vaultsList && (
          <button type="button" className="btn btn-ghost" onClick={() => setChoosing(true)}>
            Other vaults
          </button>
        )}
      </Form>
      {choosing && <VaultsDialog client={client} onClose={() => setChoosing(false)} />}
    </AuthLayout>
  );
}

function ChooseNewPassword({
  client,
  recoveryKey,
  onDone,
}: {
  client: BackendClient;
  recoveryKey: string;
  onDone: () => void;
}) {
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [problem, setProblem] = useState<{ text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(e: FormEvent) {
    e.preventDefault();
    const wrong = passwordProblem(password, confirm);
    setProblem(wrong ? { text: wrong } : null);
    setError(null);
    if (wrong) return;
    setBusy(true);
    try {
      await client.changeMasterPassword?.(recoveryKey, password);
      onDone();
    } catch (err) {
      setError(sentence(errorText(err)));
      setBusy(false);
    }
  }

  return (
    <>
      <h1 id="new-password-title">Choose a new master password</h1>
      <p className="muted">
        The recovery key opened your vault. It stays valid, so keep it for the next time.
      </p>
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
      <Form onSubmit={submit} className="form-stack" aria-labelledby="new-password-title">
        <NewPassword
          label="New master password"
          confirmLabel="Confirm new master password"
          password={password}
          confirm={confirm}
          onPassword={(v) => {
            setPassword(v);
            setProblem(null);
          }}
          onConfirm={(v) => {
            setConfirm(v);
            setProblem(null);
          }}
          problem={problem}
          autoFocus
        />
        <button type="submit" className="btn btn-primary btn-lg" disabled={busy}>
          {busy && <Spinner />} Set new password
        </button>
        <button type="button" className="btn btn-ghost" disabled={busy} onClick={onDone}>
          Not now
        </button>
      </Form>
    </>
  );
}
