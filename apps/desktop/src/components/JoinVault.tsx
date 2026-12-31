import { type FormEvent, useState } from "react";
import type { BackendClient } from "../api/client";
import { APP_NAME } from "../brand";
import type { FolderVault, VaultStatus } from "../types";
import { AuthLayout } from "./AuthLayout";
import { Form } from "./Form";
import { Select } from "./Select";
import { errorText, Spinner } from "./ui";

interface Props {
  client: BackendClient;
  onBack: () => void;
  onJoined: (status: VaultStatus, folder: string) => void;
}

/** Open the vault that another computer syncs through a folder. */
export function JoinVault({ client, onBack, onJoined }: Props) {
  const [folder, setFolder] = useState("");
  const [vaults, setVaults] = useState<FolderVault[] | null>(null);
  const [vaultId, setVaultId] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function run(work: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  function find(e: FormEvent) {
    e.preventDefault();
    void run(async () => {
      const found = (await client.syncFolderVaults?.(folder.trim())) ?? [];
      if (found.length === 0) {
        setError("No vault in this folder. Sync it from the other computer first.");
        return;
      }
      setVaults(found);
      setVaultId(found[0]?.id ?? "");
    });
  }

  function join(e: FormEvent) {
    e.preventDefault();
    const pw = password;
    setPassword("");
    void run(async () => {
      const status = await client.syncJoin?.(folder.trim(), vaultId, pw);
      if (status) onJoined(status, folder.trim());
    });
  }

  return (
    <AuthLayout intro part="join" move="on">
      <h1 id="join-title">Open your vault from a folder</h1>
      <p className="muted">
        On the other computer, open “Vault &amp; sync” and sync with a folder that both computers
        share. Then choose the same folder here.
      </p>
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
      <Form onSubmit={vaults ? join : find} className="form-stack" aria-labelledby="join-title">
        <label className="field">
          <span>Sync folder</span>
          <input
            value={folder}
            placeholder="/home/you/Sync/vault"
            spellCheck={false}
            required
            // biome-ignore lint/a11y/noAutofocus: the only task of this step
            autoFocus
            onChange={(e) => {
              setFolder(e.target.value);
              setVaults(null);
            }}
          />
        </label>
        {vaults && vaults.length > 1 && (
          <Select
            label="Vault"
            value={vaultId}
            onChange={setVaultId}
            options={vaults.map((v) => ({ value: v.id, label: v.name }))}
          />
        )}
        {vaults && (
          <label className="field">
            <span>Master password of “{vaults.find((v) => v.id === vaultId)?.name}”</span>
            <input
              type="password"
              value={password}
              required
              autoComplete="current-password"
              // biome-ignore lint/a11y/noAutofocus: appears as the next step
              autoFocus
              onChange={(e) => setPassword(e.target.value)}
            />
          </label>
        )}
        <button type="submit" className="btn btn-primary btn-lg" disabled={busy}>
          {busy ? <Spinner /> : null} {vaults ? "Open vault" : "Find vault"}
        </button>
        <button type="button" className="btn btn-ghost" disabled={busy} onClick={onBack}>
          New to {APP_NAME}? Create a vault
        </button>
      </Form>
    </AuthLayout>
  );
}
