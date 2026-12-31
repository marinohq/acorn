import { ShieldAlert, ShieldBan, ShieldQuestion } from "lucide-react";
import { useRef } from "react";
import type { HostKeyIssue } from "../types";
import { Modal, useDialogFocus } from "./ui";

interface Props {
  issue: HostKeyIssue;
  busy: boolean;
  onTrustAndRetry: (hostname: string, port: number, algorithm: string, publicKey: string) => void;
  onRemoveOldKey: (hostname: string, port: number) => void;
  onCancel: () => void;
}

function Fingerprint({ value }: { value: string }) {
  return <code className="fingerprint">{value}</code>;
}

export function HostKeyDialog({ issue, busy, onTrustAndRetry, onRemoveOldKey, onCancel }: Props) {
  if (issue.kind === "unknown") {
    return (
      <Modal
        title="Verify host key"
        icon={<ShieldQuestion size={18} />}
        description={
          <>
            First connection to{" "}
            <strong>
              {issue.hostname}:{issue.port}
            </strong>
            . Check that this fingerprint matches the server before trusting it.
          </>
        }
        onClose={busy ? undefined : onCancel}
        footer={
          <>
            <button type="button" className="btn" onClick={onCancel} disabled={busy}>
              Cancel
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy}
              onClick={() =>
                onTrustAndRetry(issue.hostname, issue.port, issue.algorithm, issue.publicKey)
              }
            >
              Trust and connect
            </button>
          </>
        }
      >
        <div className="kv is-stacked">
          <span>Key type</span>
          <code>{issue.algorithm}</code>
          <span>Fingerprint</span>
          <Fingerprint value={issue.fingerprint} />
        </div>
        <p className="muted small">
          On the server, run <code>ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub</code> and
          compare.
        </p>
      </Modal>
    );
  }

  return (
    <BlockingPane issue={issue} busy={busy} onRemoveOldKey={onRemoveOldKey} onCancel={onCancel} />
  );
}

function BlockingPane({
  issue,
  busy,
  onRemoveOldKey,
  onCancel,
}: {
  issue: Exclude<HostKeyIssue, { kind: "unknown" }>;
  busy: boolean;
  onRemoveOldKey: (hostname: string, port: number) => void;
  onCancel: () => void;
}) {
  const ref = useRef<HTMLElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  useDialogFocus(ref, onCancel, closeRef);

  if (issue.kind === "mismatch") {
    return (
      <section
        ref={ref}
        className="blocking-pane"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="hostkey-mismatch-title"
      >
        <div className="blocking-card">
          <ShieldAlert size={36} className="blocking-icon" aria-hidden="true" />
          <h2 id="hostkey-mismatch-title">Host key verification failed (blocked)</h2>
          <p>
            <strong>
              {issue.hostname}:{issue.port}
            </strong>{" "}
            presented a different key than the one in your vault. Someone may be intercepting the
            connection, or the server was rebuilt. The connection was stopped.
          </p>
          <div className="kv">
            <span>Expected</span>
            <span>
              {issue.knownFingerprints.length ? (
                issue.knownFingerprints.map((f) => <Fingerprint key={f} value={f} />)
              ) : (
                <code>unknown</code>
              )}
            </span>
            <span>Presented ({issue.algorithm})</span>
            <Fingerprint value={issue.presentedFingerprint} />
          </div>
          <p className="muted">
            Confirm the new fingerprint with the server's administrator through another channel.
            Only then remove the old key and connect again to verify the new one. If this server has
            several addresses, another machine may answer at this one: check your network first.
          </p>
          <div className="row-center">
            <button ref={closeRef} type="button" className="btn" onClick={onCancel} disabled={busy}>
              Close
            </button>
            <button
              type="button"
              className="btn btn-danger"
              disabled={busy}
              onClick={() => onRemoveOldKey(issue.hostname, issue.port)}
            >
              Remove old key from vault
            </button>
          </div>
        </div>
      </section>
    );
  }

  return (
    <section
      ref={ref}
      className="blocking-pane"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="hostkey-revoked-title"
    >
      <div className="blocking-card">
        <ShieldBan size={36} className="blocking-icon" aria-hidden="true" />
        <h2 id="hostkey-revoked-title">Host key is revoked</h2>
        <p>
          The key presented by{" "}
          <strong>
            {issue.hostname}:{issue.port}
          </strong>{" "}
          is marked <code>@revoked</code>. The connection is refused.
        </p>
        <div className="kv">
          <span>Fingerprint</span>
          <Fingerprint value={issue.fingerprint} />
        </div>
        <div className="row-center">
          <button ref={closeRef} type="button" className="btn" onClick={onCancel}>
            Close
          </button>
        </div>
      </div>
    </section>
  );
}
