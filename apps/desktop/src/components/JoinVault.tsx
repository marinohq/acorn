import { type FormEvent, useState } from "react";
import type { BackendClient } from "../api/client";
import { APP_NAME } from "../brand";
import { shownName } from "../lib/shownName";
import { DEFAULT_SERVER_FOLDER } from "../lib/syncServer";
import type { FolderVault, ServerLook, ServerSignIn, VaultStatus } from "../types";
import { AuthLayout } from "./AuthLayout";
import { Form } from "./Form";
import { PathField } from "./PathField";
import { Select } from "./Select";
import { errorText, Segmented, Spinner } from "./ui";

/** Where the vault came from, so that this computer goes on syncing with it. */
export type JoinedFrom = { folder: string } | { address: string; folder: string };

interface Props {
  client: BackendClient;
  onBack: () => void;
  onJoined: (status: VaultStatus, from: JoinedFrom) => void;
}

type UnknownKey = Extract<ServerLook, { kind: "unknownKey" }>;

/** Open the vault that another computer syncs through a server or a folder. */
export function JoinVault({ client, onBack, onJoined }: Props) {
  const canServer = Boolean(client.syncServerVaults && client.syncServerJoin);
  const [through, setThrough] = useState<"server" | "folder">(canServer ? "server" : "folder");
  const [folder, setFolder] = useState("");
  const [address, setAddress] = useState("");
  const [serverPassword, setServerPassword] = useState("");
  const [serverFolder, setServerFolder] = useState("");
  const [question, setQuestion] = useState<UnknownKey | null>(null);
  const [trusted, setTrusted] = useState<string | null>(null);
  const [vaults, setVaults] = useState<FolderVault[] | null>(null);
  const [vaultId, setVaultId] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const signIn = (yesTo: string | null): ServerSignIn => ({
    address: address.trim(),
    password: serverPassword || null,
    folder: serverFolder.trim(),
    trusted: yesTo,
  });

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

  /** Another place: nothing found or trusted so far counts for it. */
  function startOver() {
    setVaults(null);
    setQuestion(null);
    setTrusted(null);
    setError(null);
  }

  function look(yesTo: string | null) {
    void run(async () => {
      let found: FolderVault[];
      if (through === "server") {
        const seen = await client.syncServerVaults?.(signIn(yesTo));
        if (!seen) return;
        if (seen.kind === "unknownKey") {
          setQuestion(seen);
          return;
        }
        setQuestion(null);
        setTrusted(yesTo);
        found = seen.vaults;
      } else found = (await client.syncFolderVaults?.(folder.trim())) ?? [];
      if (found.length === 0) {
        setError("No vault in this folder. Sync it from the other computer first.");
        return;
      }
      setVaults(found);
      setVaultId(found[0]?.id ?? "");
    });
  }

  function join() {
    const pw = password;
    setPassword("");
    void run(async () => {
      if (through === "server") {
        const at = signIn(trusted);
        const status = await client.syncServerJoin?.(at, vaultId, pw);
        if (status) onJoined(status, { address: at.address, folder: at.folder });
        return;
      }
      const status = await client.syncJoin?.(folder.trim(), vaultId, pw);
      if (status) onJoined(status, { folder: folder.trim() });
    });
  }

  return (
    <AuthLayout intro part="join" move="on">
      <h1 id="join-title">Open your vault on this computer</h1>
      <p className="muted">
        On the other computer, open “Vault &amp; sync” and sync once. Then name the same{" "}
        {through === "server" ? "server" : "folder"} here.
      </p>
      {canServer && (
        <Segmented
          label="Sync through"
          value={through}
          onChange={(v) => {
            setThrough(v);
            startOver();
          }}
          options={[
            { value: "server", label: "My own server" },
            { value: "folder", label: "A folder" },
          ]}
        />
      )}
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
      <Form
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          if (vaults) join();
          else look(question?.fingerprint ?? trusted);
        }}
        className="form-stack"
        aria-labelledby="join-title"
      >
        {through === "folder" ? (
          <PathField
            client={client}
            what="sync_folder"
            label="Sync folder"
            value={folder}
            placeholder="/home/you/Sync/vault"
            required
            autoFocus
            onChange={(path) => {
              setFolder(path);
              setVaults(null);
            }}
          />
        ) : (
          <>
            <label className="field">
              <span>Server</span>
              <input
                value={address}
                placeholder="you@nas.local"
                spellCheck={false}
                autoCapitalize="off"
                autoComplete="off"
                required
                // biome-ignore lint/a11y/noAutofocus: the only task of this step
                autoFocus
                onChange={(e) => {
                  setAddress(e.target.value);
                  startOver();
                }}
              />
            </label>
            <label className="field">
              <span>Password on the server</span>
              <input
                type="password"
                value={serverPassword}
                placeholder="Empty if your SSH agent has the key"
                autoComplete="off"
                onChange={(e) => setServerPassword(e.target.value)}
              />
            </label>
            <label className="field">
              <span>Folder on the server</span>
              <input
                value={serverFolder}
                placeholder={DEFAULT_SERVER_FOLDER}
                spellCheck={false}
                onChange={(e) => {
                  setServerFolder(e.target.value);
                  setVaults(null);
                }}
              />
            </label>
          </>
        )}
        {question && (
          <div className="alert alert-warn" role="alert">
            <span>
              This computer doesn't know {question.host} yet. Go on only if its key is really this
              one ({question.algorithm}): <code>{question.fingerprint}</code>
            </span>
          </div>
        )}
        {vaults && vaults.length > 1 && (
          <Select
            label="Vault"
            value={vaultId}
            onChange={setVaultId}
            options={vaults.map((v) => ({ value: v.id, label: shownName(v.name) }))}
          />
        )}
        {vaults && (
          <label className="field">
            <span>
              Master password of “{shownName(vaults.find((v) => v.id === vaultId)?.name ?? "")}”
            </span>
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
          {busy ? <Spinner /> : null}{" "}
          {vaults ? "Open vault" : question ? "The key is right, go on" : "Find vault"}
        </button>
        <button type="button" className="btn btn-ghost" disabled={busy} onClick={onBack}>
          New to {APP_NAME}? Create a vault
        </button>
      </Form>
    </AuthLayout>
  );
}
