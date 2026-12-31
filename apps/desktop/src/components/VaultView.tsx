import {
  CircleAlert,
  CircleCheck,
  Copy,
  Folder,
  Info,
  Lock,
  RefreshCw,
  TriangleAlert,
} from "lucide-react";
import { type FormEvent, useCallback, useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import { notWritten, secretsChanged } from "../lib/autoSync";
import { LOCK_MINUTES } from "../lib/settings";
import type { AgentStatus, HealthFinding, SyncResult } from "../types";
import { Form } from "./Form";
import { Route } from "./Route";
import { Select } from "./Select";
import type { Notify } from "./Toasts";
import { errorText, Spinner, ViewHeader } from "./ui";
import { VaultPassword } from "./VaultPassword";

interface Props {
  client: BackendClient;
  notify: Notify;
  syncFolder: string;
  onSyncFolder: (path: string) => void;
  autoSync: boolean;
  lockMinutes: number;
  lockWithScreen: boolean;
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
  syncFolder: savedFolder,
  onSyncFolder,
  autoSync,
  lockMinutes,
  lockWithScreen,
  onAutoLock,
  onAutoSync,
  onLock,
  onVaultChanged,
}: Props) {
  const [findings, setFindings] = useState<HealthFinding[] | null>(null);
  const [health, setHealth] = useState<{ busy: boolean; at?: string; error?: string }>({
    busy: true,
  });
  const [agent, setAgent] = useState<AgentStatus | "unknown" | null>(null);
  const [config, setConfig] = useState<string | null>(null);
  const [syncFolder, setSyncFolder] = useState(savedFolder);
  const [syncResult, setSyncResult] = useState<SyncResult | null>(null);
  const [syncFailed, setSyncFailed] = useState(false);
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

  async function sync(acceptOlder: boolean) {
    const folder = syncFolder.trim();
    if (!folder) return;
    const r = await act(
      "sync",
      () => client.syncFolderNow?.(folder, acceptOlder) ?? Promise.resolve(null),
    );
    setSyncFailed(!r);
    if (!r) return;
    setSyncResult(r);
    const note = secretsChanged(r);
    if (note) notify(note, "keep");
    if (r.older) return;
    onSyncFolder(folder);
    onVaultChanged();
    if (r.notWritten) notify(notWritten(r.notWritten), "error");
    else notify("Sync finished", "success");
  }

  // The same drawing as for a server. It ends at the folder: how that reaches the other
  // computers is up to the program that syncs it, and Acorn can't see it.
  const way =
    busy === "sync"
      ? "live"
      : syncFailed || syncResult?.older || syncResult?.notWritten
        ? "failed"
        : syncResult
          ? "open"
          : syncFolder.trim()
            ? "ready"
            : "idle";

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
              ) : findings === null ? (
                <p className="muted">Checking…</p>
              ) : findings.length === 0 ? (
                <p className="health-ok">
                  <CircleCheck size={16} aria-hidden="true" /> No issues found.
                </p>
              ) : (
                <ul className="finding-list">
                  {findings.map((f, i) => (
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
                        {f.item_label && <strong>{f.item_label}: </strong>}
                        {f.message}
                        {f.remediation && <span className="muted"> {f.remediation}</span>}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          )}

          {client.syncFolderNow && (
            <section className="panel" aria-labelledby="sync-title">
              <h2 id="sync-title" className="panel-title">
                Folder sync
              </h2>
              <Route
                stops={[
                  {
                    label:
                      syncFolder.trim().split(/[\\/]/).filter(Boolean).at(-1) ?? "No folder yet",
                    icon: <Folder size={18} aria-hidden="true" />,
                  },
                ]}
                state={way}
              />
              <p className="muted small">
                Point at a folder that Syncthing, iCloud Drive or Git already syncs. Hosts,
                snippets, keys and passwords are written there encrypted; only the vault's name is
                readable. On another computer, choose “I already use Acorn on another computer” at
                first start.
              </p>
              <Form
                className="row"
                onSubmit={(e: FormEvent) => {
                  e.preventDefault();
                  void sync(false);
                }}
              >
                <input
                  aria-label="Sync folder path"
                  placeholder="/home/you/Sync/vault"
                  value={syncFolder}
                  onChange={(e) => {
                    setSyncFolder(e.target.value);
                    // What is drawn was true for the folder before.
                    setSyncResult(null);
                    setSyncFailed(false);
                  }}
                />
                <button
                  type="submit"
                  className="btn"
                  disabled={busy === "sync" || !syncFolder.trim()}
                >
                  {busy === "sync" ? <Spinner /> : null} Sync now
                </button>
              </Form>
              <label className="check">
                <input
                  type="checkbox"
                  checked={autoSync && Boolean(savedFolder)}
                  disabled={!savedFolder}
                  onChange={(e) => onAutoSync(e.target.checked)}
                />
                <span>
                  Sync by itself{" "}
                  <span className="muted">
                    {savedFolder
                      ? "(at unlock, after a change, and every minute while Acorn is open)"
                      : "(sync once first)"}
                  </span>
                </span>
              </label>
              {syncResult?.older ? (
                <div className="alert alert-warn" role="alert">
                  <span>
                    This folder went back to an earlier state, maybe from a restored backup. Someone
                    who can write to it could also have done that on purpose. Nothing was synced.
                  </span>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busy === "sync"}
                    onClick={() => void sync(true)}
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
              synced={Boolean(savedFolder)}
              onChanged={() => {
                if (savedFolder)
                  void act(
                    "sync",
                    () => client.syncFolderNow?.(savedFolder, false) ?? Promise.resolve(null),
                  ).then((r) => {
                    setSyncFailed(!r);
                    if (r) setSyncResult(r);
                  });
              }}
            />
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
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(e: FormEvent) {
    e.preventDefault();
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
            }}
          >
            {m === "export" ? "Export" : "Restore"}
          </button>
        ))}
      </div>
      <Form className="form-stack" onSubmit={submit}>
        <label className="field">
          <span>Backup file path (absolute)</span>
          <input
            value={path}
            placeholder="/home/you/vault-backup.age"
            onChange={(e) => setPath(e.target.value)}
            required
          />
        </label>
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
