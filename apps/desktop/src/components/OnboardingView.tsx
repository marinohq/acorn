import { Check, FileDown, KeyRound } from "lucide-react";
import { type FormEvent, useState } from "react";
import type { BackendClient } from "../api/client";
import { APP_NAME } from "../brand";
import type { ImportReport, VaultStatus } from "../types";
import { AuthLayout } from "./AuthLayout";
import { Form } from "./Form";
import { ImportFollowUp } from "./ImportFollowUp";
import { JoinVault } from "./JoinVault";
import { errorText, Spinner } from "./ui";
import { NewPassword, passwordProblem, RecoveryKey } from "./VaultSecrets";

interface Props {
  client: BackendClient;
  /** Path of a vault an older terminal app made. */
  oldVault?: string | null;
  /** A vault that already existed is now open or ready to unlock. */
  onOpened: (status: VaultStatus) => void;
  onSyncFolder: (path: string) => void;
  /** Called when the vault is open here. */
  onSyncServer?: (at: { address: string; folder: string }) => void;
  onComplete: (status: VaultStatus) => void;
}

export function OnboardingView({
  client,
  oldVault,
  onOpened,
  onSyncFolder,
  onSyncServer,
  onComplete,
}: Props) {
  const [{ step, move }, setStep] = useState<{
    step: "create" | "join" | "recovery" | "import";
    move?: "on" | "back";
  }>({ step: "create" });
  const [problem, setProblem] = useState<{ text: string } | null>(null);
  const [vaultName, setVaultName] = useState("Personal");
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [recoveryKey, setRecoveryKey] = useState<string | null>(null);
  const [savedAck, setSavedAck] = useState(false);
  const [status, setStatus] = useState<VaultStatus | null>(null);
  const [importReport, setImportReport] = useState<ImportReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleCreate(e: FormEvent) {
    e.preventDefault();
    setError(null);
    if (!vaultName.trim()) {
      setError("Vault name is required.");
      return;
    }
    const wrong = passwordProblem(password, confirm);
    setProblem(wrong ? { text: wrong } : null);
    if (wrong) return;
    setBusy(true);
    const pw = password;
    setPassword("");
    setConfirm("");
    try {
      const res = await client.createVault(vaultName.trim(), pw);
      setRecoveryKey(res.recoveryKey);
      setStatus(res.status);
      setStep({ step: "recovery", move: "on" });
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleImport() {
    setBusy(true);
    setError(null);
    try {
      setImportReport(await client.importOpenSshDefaults());
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleUseOld() {
    if (!client.openOldVault) return;
    setBusy(true);
    setError(null);
    try {
      onOpened(await client.openOldVault());
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  if (step === "join") {
    return (
      <JoinVault
        client={client}
        onBack={() => setStep({ step: "create", move: "back" })}
        onJoined={(st, from) => {
          if ("address" in from) onSyncServer?.(from);
          else onSyncFolder(from.folder);
          onOpened(st);
        }}
      />
    );
  }

  if (step === "create") {
    return (
      <AuthLayout intro part={step} move={move} step={{ current: 1, total: 3 }}>
        <h1 id="onboard-title">Create your local vault</h1>
        <p className="muted">
          {APP_NAME} encrypts hosts, keys and passwords on this device. There is no account and no
          server, so nobody can reset your password for you.
        </p>
        {error && (
          <div className="alert alert-error" role="alert">
            {error}
          </div>
        )}
        {oldVault && client.openOldVault && (
          <div className="alert alert-info">
            <span>
              There is a vault from an earlier terminal version at <code>{oldVault}</code>. You can
              keep using it instead of making a new one.
            </span>
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy}
              onClick={() => void handleUseOld()}
            >
              Use that vault
            </button>
          </div>
        )}
        <Form onSubmit={handleCreate} className="form-stack" aria-labelledby="onboard-title">
          <label className="field">
            <span>Vault name</span>
            <input
              type="text"
              value={vaultName}
              onChange={(e) => setVaultName(e.target.value)}
              required
              autoComplete="off"
            />
          </label>
          <NewPassword
            label="Master password"
            confirmLabel="Confirm master password"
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
            {busy ? <Spinner /> : null} {busy ? "Creating vault…" : "Create vault"}
          </button>
        </Form>
        {(client.syncJoin || client.syncServerJoin) && (
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() => setStep({ step: "join", move: "on" })}
          >
            I already use {APP_NAME} on another computer
          </button>
        )}
      </AuthLayout>
    );
  }

  if (step === "recovery") {
    return (
      <AuthLayout intro part={step} move={move} step={{ current: 2, total: 3 }}>
        <div className="auth-icon">
          <KeyRound size={20} aria-hidden="true" />
        </div>
        <h1 id="recovery-title">Save your recovery key</h1>
        <p className="muted">
          This is shown once. It's the only way back in if you forget your master password. Put it
          in a password manager or on paper, not next to this computer.
        </p>
        <RecoveryKey value={recoveryKey ?? ""} saved={savedAck} onSaved={setSavedAck} />
        <button
          type="button"
          className="btn btn-primary btn-lg"
          disabled={!savedAck}
          onClick={() => {
            setRecoveryKey(null);
            setStep({ step: "import", move: "on" });
          }}
        >
          Continue
        </button>
      </AuthLayout>
    );
  }

  return (
    <AuthLayout intro part={step} move={move} step={{ current: 3, total: 3 }}>
      <div className="auth-icon">
        <FileDown size={20} aria-hidden="true" />
      </div>
      <h1 id="import-title">Import from OpenSSH</h1>
      <p className="muted">
        Bring in hosts from <code>~/.ssh/config</code> and trusted keys from{" "}
        <code>~/.ssh/known_hosts</code>. Your files are only read, never changed.
      </p>
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
      {importReport && (
        <div className="alert alert-ok" role="status">
          <Check size={15} aria-hidden="true" />
          <span>
            Imported {importReport.hostsImported} hosts and {importReport.knownHostsImported} known
            hosts.
          </span>
        </div>
      )}
      {importReport && <ImportFollowUp client={client} report={importReport} />}
      <div className="form-stack">
        <button
          type="button"
          className={`btn btn-lg${importReport ? "" : " btn-primary"}`}
          onClick={handleImport}
          disabled={busy || Boolean(importReport)}
        >
          {busy ? <Spinner /> : <FileDown size={16} aria-hidden="true" />} Import ~/.ssh/config
          &amp; known_hosts
        </button>
        <button
          type="button"
          className={`btn btn-lg${importReport ? " btn-primary" : ""}`}
          disabled={!status}
          onClick={() => status && onComplete(status)}
        >
          Open workspace
        </button>
        {!importReport && (
          <p className="muted small center">You can import later from the Hosts screen.</p>
        )}
      </div>
    </AuthLayout>
  );
}
