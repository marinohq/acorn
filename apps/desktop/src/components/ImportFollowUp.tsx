import { Check } from "lucide-react";
import { useState } from "react";
import type { BackendClient } from "../api/client";
import type { ImportReport, KeyImport } from "../types";
import { SkippedLines } from "./SkippedLines";
import { errorText, Spinner } from "./ui";

interface Props {
  client: BackendClient;
  report: ImportReport;
  /** Hosts now point at the new credentials. */
  onKeysImported?: () => void;
}

/** What is left to decide after an ssh_config import: its key files, and what was skipped. */
export function ImportFollowUp({ client, report, onKeysImported }: Props) {
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<KeyImport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const keys = report.keyFiles ?? [];

  async function importKeys() {
    setBusy(true);
    setError(null);
    try {
      setResult(await client.importKeyFiles());
      onKeysImported?.();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="form-stack">
      {keys.length > 0 && !result && (
        <section className="key-offer" aria-label="Key files">
          <p>These hosts sign in with key files. Copy them, encrypted, into your vault?</p>
          <ul>
            {keys.map((k) => (
              <li key={k.path}>
                <code>{k.path}</code>{" "}
                <span className="muted">
                  {k.hostCount} {k.hostCount === 1 ? "host" : "hosts"}
                </span>
              </li>
            ))}
          </ul>
          <button type="button" className="btn" disabled={busy} onClick={() => void importKeys()}>
            {busy && <Spinner />} Add {keys.length === 1 ? "key" : `${keys.length} keys`} to vault
          </button>
        </section>
      )}
      {result && result.keysImported > 0 && (
        <div className="alert alert-ok" role="status">
          <Check size={15} aria-hidden="true" />
          <span>
            Added {result.keysImported} {result.keysImported === 1 ? "key" : "keys"} to your vault.
          </span>
        </div>
      )}
      {result && result.skipped.length > 0 && (
        <div className="alert alert-warn" role="status">
          <ul className="plain-list">
            {result.skipped.map((s) => (
              <li key={s}>{s}</li>
            ))}
          </ul>
        </div>
      )}
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
      <SkippedLines warnings={report.warnings} />
    </div>
  );
}
