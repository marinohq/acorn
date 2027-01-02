import {
  CircleAlert,
  CircleCheck,
  Copy,
  Folder,
  Info,
  Lock,
  RefreshCw,
  Server,
  TriangleAlert,
} from "lucide-react";
import { type FormEvent, useCallback, useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import { notWritten, secretsChanged } from "../lib/autoSync";
import { LOCK_MINUTES, type SyncServer } from "../lib/settings";
import { DEFAULT_SERVER_FOLDER } from "../lib/syncServer";
import type { AgentStatus, HealthFinding, HostSummary, SyncResult } from "../types";
import { AgentChoice } from "./AgentChoice";
import { Form } from "./Form";
import { PathField } from "./PathField";
import { Route } from "./Route";
import { Select } from "./Select";
import { SyncComputers } from "./SyncComputers";
import type { Notify } from "./Toasts";
import { errorText, Segmented, Spinner, ViewHeader } from "./ui";
import { VaultPassword } from "./VaultPassword";
import { passwordProblem } from "./VaultSecrets";
import { VaultsDialog } from "./VaultsDialog";

/** More servers than this would push the rest of the page away. */
const FEW = 5;

interface Props {
  client: BackendClient;
  notify: Notify;
  hosts?: HostSummary[];
  /** The user's own server to sync through. It counts before the folder. */
  syncServer?: SyncServer | null;
  onSyncServer?: (server: SyncServer) => void;
  /** Show a host or a credential that the health check names. */
  onOpenItem?: (id: string) => void;
  /** Switch a host from its password to a key. Settles when its dialog is closed. */
  onToKey?: (hostId: string) => Promise<void>;
  syncFolder: string;
  onSyncFolder: (path: string) => void;
  autoSync: boolean;
  lockMinutes: number;
  lockWithScreen: boolean;
  agentSocket: string;
  onAgentSocket: (socket: string) => void;
  onAutoLock: (lock: { lockMinutes?: number; lockWithScreen?: boolean }) => void;
  onAutoSync: (on: boolean) => void;
  onLock: () => void;
  onVaultChanged: () => void;
}

const duration = (minutes: number) => {
  const [n, unit] = minutes < 60 ? [minutes, "minute"] : [minutes / 60, "hour"];
  return `${n} ${unit}${n === 1 ? "" : "s"}`;
};
/** Only Linux tells us about the screen so far. */
const hasScreenLock = () => /linux/i.test(navigator.userAgent);

export function VaultView({
  client,
  notify,
  hosts = [],
  syncServer: savedServer = null,
  onSyncServer,
  onOpenItem,
  onToKey,
  syncFolder: savedFolder,
  onSyncFolder,
  autoSync,
  lockMinutes,
  lockWithScreen,
  agentSocket,
  onAgentSocket,
  onAutoLock,
  onAutoSync,
  onLock,
  onVaultChanged,
}: Props) {
  const [choosingVault, setChoosingVault] = useState(false);
  const [findings, setFindings] = useState<HealthFinding[] | null>(null);
  const [allPasswords, setAllPasswords] = useState(false);
  const [health, setHealth] = useState<{ busy: boolean; at?: string; error?: string }>({
    busy: true,
  });
  const [agent, setAgent] = useState<AgentStatus | "unknown" | null>(null);
  const [config, setConfig] = useState<string | null>(null);
  const [syncFolder, setSyncFolder] = useState(savedFolder);
  const canServer = Boolean(client.syncServerNow && onSyncServer);
  const [through, setThrough] = useState<"server" | "folder">(
    canServer && (savedServer || !savedFolder) ? "server" : "folder",
  );
  const [serverId, setServerId] = useState(savedServer?.hostId ?? "");
  const [serverFolder, setServerFolder] = useState(savedServer?.folder ?? "");
  const server = hosts.find((h) => h.id === serverId);
  const ready = through === "server" ? Boolean(server) : Boolean(syncFolder.trim());
  // What syncs by itself is what was synced last, not what is being typed.
  const saved = through === "server" ? Boolean(savedServer) : Boolean(savedFolder) && !savedServer;
  const [syncResult, setSyncResult] = useState<SyncResult | null>(null);
  /** Another place was chosen, and not synced yet. */
  const [moved, setMoved] = useState(false);
  const [syncFailed, setSyncFailed] = useState(false);
  const [saidYes, setSaidYes] = useState<{ older?: boolean; deletions?: boolean }>({});
  const [busy, setBusy] = useState<string | null>(null);

  const audit = useCallback(async () => {
    if (!client.auditVaultHealth) return;
    setHealth((h) => ({ ...h, busy: true }));
    try {
      setFindings((await client.auditVaultHealth()).findings);
      setHealth({ busy: false, at: new Date().toLocaleTimeString() });
    } catch (err) {
      setHealth({ busy: false, error: errorText(err) });
    }
  }, [client]);

  useEffect(() => {
    void audit();
    client
      .agentStatus?.()
      .then(setAgent)
      .catch(() => setAgent("unknown"));
  }, [audit, client]);

  async function act<T>(key: string, fn: () => Promise<T>): Promise<T | undefined> {
    setBusy(key);
    try {
      return await fn();
    } catch (err) {
      notify(errorText(err), "error");
      return undefined;
    } finally {
      setBusy(null);
    }
  }

  async function sync(yes: { older?: boolean; deletions?: boolean } = {}) {
    if (!ready) return;
    const folder = (through === "server" ? serverFolder : syncFolder).trim();
    // A yes to one question holds while the other is asked, and says nothing about it.
    const { older = false, deletions = false } = yes;
    const r = await act(
      "sync",
      () =>
        (through === "server"
          ? client.syncServerNow?.(serverId, folder, older, deletions)
          : client.syncFolderNow?.(folder, older, deletions)) ?? Promise.resolve(null),
    );
    setSyncFailed(!r || Boolean(r.refused));
    if (r?.refused) notify(`Couldn't sync: ${r.refused}`, "error");
    if (!r || r.refused) return;
    setSyncResult(r);
    setSaidYes(yes);
    const note = secretsChanged(r);
    if (note) notify(note, "keep");
    if (r.older || r.wouldDelete) return;
    if (through === "server") onSyncServer?.({ hostId: serverId, folder });
    else onSyncFolder(folder);
    onVaultChanged();
    setMoved(false);
    if (r.notWritten) notify(notWritten(r.notWritten), "error");
    else notify("Sync finished", "success");
  }

  function changed() {
    // What is drawn was true for the place before.
    setMoved(true);
    setSyncResult(null);
    setSyncFailed(false);
  }

  // The same drawing as for a server. It ends at the folder: how that reaches the other
  // computers is up to the program that syncs it, and Acorn can't see it.
  const way =
    busy === "sync"
      ? "live"
      : syncFailed || syncResult?.older || syncResult?.wouldDelete || syncResult?.notWritten
        ? "failed"
        : syncResult
          ? "open"
          : ready
            ? "ready"
            : "idle";

  // Not a fault, but something to do, so these stand by themselves.
  const withPassword = onToKey
    ? (findings ?? []).filter((f) => f.kind === "signs_in_with_password" && f.item_id)
    : [];
  const issues = findings?.filter((f) => !withPassword.includes(f)) ?? null;

  return (
    <div className="view">
      <ViewHeader
        title="Vault & sync"
        subtitle="Your hosts and keys are encrypted on this device before anything is saved or synced."
        actions={
          <button type="button" className="btn" onClick={onLock}>
            <Lock size={15} aria-hidden="true" /> Lock now
          </button>
        }
      />
      <div className="view-body panel-grid is-columns">
        <div className="panel-column">
          {client.auditVaultHealth && (
            <section className="panel" aria-labelledby="health-title">
              <div className="panel-head">
                <h2 id="health-title" className="panel-title">
                  Vault health
                </h2>
                <span className="health-at small" role="status">
                  {health.at && !health.busy && <span key={health.at}>Checked at {health.at}</span>}
                </span>
                <button
                  type="button"
                  className="btn btn-sm"
                  aria-disabled={health.busy}
                  onClick={() => !health.busy && void audit()}
                >
                  {health.busy ? <Spinner size={13} /> : <RefreshCw size={13} aria-hidden="true" />}{" "}
                  Re-check
                </button>
              </div>
              {health.error ? (
                <div className="alert alert-error" role="alert">
                  Couldn't check the vault: {health.error}
                </div>
              ) : issues === null ? (
                <p className="muted">Checking…</p>
              ) : issues.length === 0 ? (
                <p className="health-ok">
                  <CircleCheck size={16} aria-hidden="true" /> No issues found.
                </p>
              ) : (
                <ul className="finding-list">
                  {issues.map((f, i) => (
                    <li key={i} className={`finding sev-${f.severity}`}>
                      {f.severity === "critical" ? (
                        <CircleAlert size={15} aria-hidden="true" />
                      ) : f.severity === "warning" ? (
                        <TriangleAlert size={15} aria-hidden="true" />
                      ) : (
                        <Info size={15} aria-hidden="true" />
                      )}
                      <span className="sr-only">{f.severity}:</span>
                      <span>
                        {f.item_label &&
                          (f.item_id && onOpenItem ? (
                            <button
                              type="button"
                              className="link-btn"
                              onClick={() => onOpenItem(f.item_id as string)}
                            >
                              {f.item_label}
                            </button>
                          ) : (
                            <strong>{f.item_label}</strong>
                          ))}
                        {f.item_label && ": "}
                        {f.message}
                        {f.remediation && <span className="muted"> {f.remediation}</span>}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
              {withPassword.length > 0 && (
                <div className="to-key">
                  <h3>
                    {withPassword.length === 1
                      ? "1 server signs in with a password"
                      : `${withPassword.length} servers sign in with a password`}
                  </h3>
                  <p className="muted small">
                    A key can't be guessed, and it never leaves your vault. Acorn makes one, puts it
                    on the server and tests it. Only then does the server use it.
                  </p>
                  <ul>
                    {withPassword.slice(0, allPasswords ? undefined : FEW).map((f) => (
                      <li key={f.item_id}>
                        <span className="tree-name">{f.item_label}</span>
                        <button
                          type="button"
                          className="btn btn-sm"
                          aria-label={`Switch ${f.item_label} to a key`}
                          onClick={() => void onToKey?.(f.item_id as string).then(audit)}
                        >
                          Switch to a key
                        </button>
                      </li>
                    ))}
                  </ul>
                  {withPassword.length > FEW && (
                    <button
                      type="button"
                      className="link-btn"
                      onClick={() => setAllPasswords((all) => !all)}
                    >
                      {allPasswords ? "Show fewer" : `Show all ${withPassword.length}`}
                    </button>
                  )}
                </div>
              )}
            </section>
          )}

          {(canServer || client.syncFolderNow) && (
            <section className="panel" aria-labelledby="sync-title">
              <h2 id="sync-title" className="panel-title">
                Sync
              </h2>
              {canServer && (
                <Segmented
                  label="Sync through"
                  value={through}
                  onChange={(v) => {
                    setThrough(v);
                    changed();
                  }}
                  options={[
                    { value: "server", label: "My own server" },
                    { value: "folder", label: "A folder" },
                  ]}
                />
              )}
              <Route
                stops={[
                  through === "server"
                    ? {
                        label: server?.label ?? "No server yet",
                        icon: <Server size={18} aria-hidden="true" />,
                      }
                    : {
                        label:
                          syncFolder.trim().split(/[\\/]/).filter(Boolean).at(-1) ??
                          "No folder yet",
                        icon: <Folder size={18} aria-hidden="true" />,
                      },
                ]}
                state={way}
              />
              <p className="muted small">
                {through === "server"
                  ? "Any server you can reach over SSH will do: a NAS, a Raspberry Pi, a rented one. Nothing is installed there. "
                  : "Point at a folder that Syncthing, iCloud Drive or Git already syncs. "}
                Hosts, snippets, keys and passwords are written there encrypted; only the vault's
                name is readable. On another computer, choose “I already use Acorn on another
                computer” at first start.
              </p>
              <Form
                className="row"
                onSubmit={(e: FormEvent) => {
                  e.preventDefault();
                  void sync();
                }}
              >
                {through === "server" ? (
                  <>
                    <Select
                      label="Server"
                      labelHidden
                      value={serverId}
                      placeholder={hosts.length ? "Choose a server" : "Save a server first"}
                      disabled={hosts.length === 0}
                      onChange={(id) => {
                        setServerId(id);
                        changed();
                      }}
                      options={hosts.map((h) => ({
                        value: h.id,
                        label: h.label,
                        note: h.hostname,
                      }))}
                    />
                    <input
                      aria-label="Folder on the server"
                      placeholder={DEFAULT_SERVER_FOLDER}
                      spellCheck={false}
                      value={serverFolder}
                      onChange={(e) => {
                        setServerFolder(e.target.value);
                        changed();
                      }}
                    />
                  </>
                ) : (
                  <PathField
                    client={client}
                    what="sync_folder"
                    label="Sync folder path"
                    quiet
                    placeholder="/home/you/Sync/vault"
                    value={syncFolder}
                    onChange={(path) => {
                      setSyncFolder(path);
                      changed();
                    }}
                  />
                )}
                <button type="submit" className="btn" disabled={busy === "sync" || !ready}>
                  {busy === "sync" ? <Spinner /> : null} Sync now
                </button>
              </Form>
              <label className="check">
                <input
                  type="checkbox"
                  checked={autoSync && saved}
                  disabled={!saved}
                  onChange={(e) => onAutoSync(e.target.checked)}
                />
                <span>
                  Sync by itself{" "}
                  <span className="muted">
                    {saved
                      ? "(at unlock, after a change, and every minute while Acorn is open)"
                      : "(sync once first)"}
                  </span>
                </span>
              </label>
              {syncResult?.wouldDelete ? (
                <div className="alert alert-warn" role="alert">
                  <span>
                    Another computer deleted {syncResult.wouldDelete} items that are still here.
                    Nothing was synced. If you didn't do that, make a backup first.
                  </span>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busy === "sync"}
                    onClick={() => void sync({ ...saidYes, deletions: true })}
                  >
                    Delete them here too
                  </button>
                </div>
              ) : syncResult?.older ? (
                <div className="alert alert-warn" role="alert">
                  <span>
                    This folder went back to an earlier state, maybe from a restored backup. Someone
                    who can write to it could also have done that on purpose. Nothing was synced.
                  </span>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busy === "sync"}
                    onClick={() => void sync({ ...saidYes, older: true })}
                  >
                    Sync anyway
                  </button>
                </div>
              ) : (
                syncResult && (
                  <p className="muted small" role="status">
                    Sent {syncResult.sent}, received {syncResult.received}.
                    {syncResult.conflicts > 0 &&
                      ` ${syncResult.conflicts} changed on both computers: the other version was kept as “… (other device)”.`}
                    {syncResult.ignoredFiles > 0 &&
                      ` ${syncResult.ignoredFiles} files in the folder were damaged or not from this vault, and were skipped.`}
                    {syncResult.damagedFiles.length > 0 &&
                      ` Damaged: ${syncResult.damagedFiles.join(", ")}.`}
                  </p>
                )
              )}
              {!moved && <SyncComputers client={client} after={syncResult} notify={notify} />}
            </section>
          )}

          {client.exportBackup && (
            <BackupPanel client={client} notify={notify} onVaultChanged={onVaultChanged} />
          )}

          {client.exportSshConfig && (
            <section className="panel" aria-labelledby="export-title">
              <h2 id="export-title" className="panel-title">
                OpenSSH export
              </h2>
              <p className="muted small">
                Generate an ssh_config for your hosts. Contains no secrets.
              </p>
              <div className="row">
                <button
                  type="button"
                  className="btn"
                  disabled={busy === "export"}
                  onClick={async () => {
                    const text = await act(
                      "export",
                      () => client.exportSshConfig?.() ?? Promise.resolve(""),
                    );
                    if (text !== undefined) setConfig(text);
                  }}
                >
                  Generate ssh_config
                </button>
                {config && (
                  <button
                    type="button"
                    className="btn btn-ghost"
                    onClick={() => {
                      void navigator.clipboard?.writeText(config);
                      notify("Copied ssh_config", "success");
                    }}
                  >
                    <Copy size={14} aria-hidden="true" /> Copy
                  </button>
                )}
              </div>
              {config && <pre className="code-block">{config}</pre>}
            </section>
          )}
        </div>
        <div className="panel-column">
          {client.setAutoLock && (
            <section className="panel" aria-labelledby="lock-title">
              <h2 id="lock-title" className="panel-title">
                Lock by itself
              </h2>
              <p className="muted small">
                Locking closes every open session and needs your master password again.
              </p>
              <Select
                label="After this long without use"
                value={String(lockMinutes)}
                onChange={(v) => onAutoLock({ lockMinutes: Number(v) })}
                options={LOCK_MINUTES.map((m) => ({ value: String(m), label: duration(m) }))}
              />
              <label className="check">
                <input
                  type="checkbox"
                  checked={lockWithScreen}
                  onChange={(e) => onAutoLock({ lockWithScreen: e.target.checked })}
                />
                <span>
                  {hasScreenLock()
                    ? "Also when the screen locks or this computer sleeps"
                    : "Also when this computer sleeps"}
                </span>
              </label>
            </section>
          )}

          {client.changeMasterPassword && (
            <VaultPassword
              client={client}
              notify={notify}
              synced={Boolean(savedFolder || savedServer)}
              onChanged={() => {
                if (savedFolder || savedServer)
                  void act(
                    "sync",
                    () =>
                      (savedServer
                        ? client.syncServerNow?.(
                            savedServer.hostId,
                            savedServer.folder,
                            false,
                            false,
                          )
                        : client.syncFolderNow?.(savedFolder, false, false)) ??
                      Promise.resolve(null),
                  ).then((r) => {
                    setSyncFailed(!r);
                    if (r) setSyncResult(r);
                  });
              }}
            />
          )}

          {client.vaultsList && (
            <section className="panel" aria-labelledby="vaults-title">
              <h2 id="vaults-title" className="panel-title">
                Separate vaults
              </h2>
              <p className="muted small">
                Work can stay locked while home is open. Each vault has its own password and window.
              </p>
              <button type="button" className="btn" onClick={() => setChoosingVault(true)}>
                Other vaults
              </button>
              {choosingVault && (
                <VaultsDialog client={client} onClose={() => setChoosingVault(false)} />
              )}
            </section>
          )}

          {client.chooseAgent && (
            <AgentChoice client={client} socket={agentSocket} onChange={onAgentSocket} />
          )}

          {client.agentStatus && (
            <section className="panel" aria-labelledby="agent-title">
              <h2 id="agent-title" className="panel-title">
                Built-in SSH agent
              </h2>
              <p className="muted small">
                Lets git, rsync and ssh use vault keys through a private socket. Keys never leave
                the vault.
              </p>
              <div className="kv">
                <span>Status</span>
                <strong>
                  {agent === null
                    ? "Checking…"
                    : agent === "unknown"
                      ? "Couldn't ask the agent"
                      : agent.running
                        ? `Running with ${agent.loadedKeys} ${agent.loadedKeys === 1 ? "key" : "keys"}`
                        : "Stopped"}
                </strong>
                {agent !== "unknown" && agent?.socketPath && (
                  <>
                    <span>Socket</span>
                    <code className="small">{agent.socketPath}</code>
                  </>
                )}
              </div>
              {agent !== "unknown" && agent?.running ? (
                <button
                  type="button"
                  className="btn"
                  disabled={busy === "agent"}
                  onClick={async () => {
                    const r = await act(
                      "agent",
                      () => client.agentStop?.() ?? Promise.resolve(null),
                    );
                    if (r) setAgent(r);
                  }}
                >
                  Stop agent
                </button>
              ) : (
                <button
                  type="button"
                  className="btn"
                  disabled={busy === "agent" || agent === null}
                  onClick={async () => {
                    const r = await act(
                      "agent",
                      () => client.agentStart?.() ?? Promise.resolve(null),
                    );
                    if (r) setAgent(r);
                  }}
                >
                  Start agent
                </button>
              )}
            </section>
          )}
        </div>
      </div>
    </div>
  );
}

export function BackupPanel({
  client,
  notify,
  onVaultChanged,
}: {
  client: BackendClient;
  notify: Notify;
  onVaultChanged: () => void;
}) {
  const [mode, setMode] = useState<"export" | "import">("export");
  const [master, setMaster] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [again, setAgain] = useState("");
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(e: FormEvent) {
    e.preventDefault();
    // A slip here is only noticed when the backup is needed.
    const problem =
      mode === "export" ? passwordProblem(passphrase, again, "The backup passphrase") : null;
    if (problem) {
      notify(problem, "error");
      return;
    }
    setBusy(true);
    try {
      if (mode === "export") {
        const n = await client.exportBackup?.(master, passphrase, path.trim());
        notify(`Exported ${n ?? 0} encrypted items to ${path.trim()}`, "success");
      } else {
        const r = await client.importBackup?.(passphrase, path.trim());
        if (!r) return;
        const newer =
          r.newerHere > 0
            ? ` ${r.newerHere} changed here after the backup. They stay, with the older version beside them as “… (from backup)”.`
            : "";
        notify(`Restored ${r.restored} ${r.restored === 1 ? "item" : "items"}.${newer}`, "success");
        onVaultChanged();
      }
      setPassphrase("");
      setAgain("");
    } catch (err) {
      // What was typed stays: after a wrong master password only that has to be typed again.
      notify(errorText(err), "error");
    } finally {
      setMaster("");
      setBusy(false);
    }
  }

  return (
    <section className="panel" aria-labelledby="backup-title">
      <h2 id="backup-title" className="panel-title">
        Encrypted backup
      </h2>
      <p className="muted small">
        An age-encrypted file you can keep anywhere. Lose the passphrase and it's gone.
      </p>
      <div className="segmented" role="radiogroup" aria-label="Backup direction">
        {(["export", "import"] as const).map((m) => (
          // biome-ignore lint/a11y/useSemanticElements: styled radio buttons
          <button
            key={m}
            type="button"
            role="radio"
            aria-checked={mode === m}
            className={mode === m ? "is-on" : ""}
            onClick={() => {
              setMode(m);
              setMaster("");
              setPassphrase("");
              setAgain("");
            }}
          >
            {m === "export" ? "Export" : "Restore"}
          </button>
        ))}
      </div>
      <Form className="form-stack" onSubmit={submit}>
        <PathField
          client={client}
          what={mode === "export" ? "new_backup" : "backup"}
          label="Backup file"
          value={path}
          placeholder="/home/you/acorn-backup.age"
          onChange={setPath}
          required
        />
        <label className="field">
          <span>Backup passphrase</span>
          <input
            type="password"
            value={passphrase}
            autoComplete="off"
            onChange={(e) => setPassphrase(e.target.value)}
            required
          />
        </label>
        {mode === "export" && (
          <label className="field">
            <span>The same again</span>
            <input
              type="password"
              value={again}
              autoComplete="off"
              onChange={(e) => setAgain(e.target.value)}
              required
            />
          </label>
        )}
        {mode === "export" && (
          <label className="field">
            <span>Master password of this vault</span>
            <input
              type="password"
              value={master}
              autoComplete="current-password"
              onChange={(e) => setMaster(e.target.value)}
              required
            />
          </label>
        )}
        <button type="submit" className="btn" disabled={busy}>
          {busy ? <Spinner /> : null} {mode === "export" ? "Export backup" : "Restore backup"}
        </button>
      </Form>
    </section>
  );
}
