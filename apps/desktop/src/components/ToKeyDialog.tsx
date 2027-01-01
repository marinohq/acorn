import { Check, KeyRound, TriangleAlert } from "lucide-react";
import { useState } from "react";
import type { BackendClient } from "../api/client";
import { isProtected } from "../lib/environment";
import type { HostSummary, TerminalEvent, ToKeyResult } from "../types";
import { errorText, Modal, Spinner } from "./ui";

const STEPS = ["Put the key on the server", "Test it over a second connection", "Use the key"];

/** What to say when the host still has its password. */
function trouble(r: ToKeyResult, name: string): { text: string; fix?: string } | null {
  switch (r.status) {
    case "switched":
      return null;
    case "cancelled":
      return { text: "You closed the sign-in." };
    case "host_key":
      return {
        text: `Acorn doesn't trust the key of ${name} yet, or it has changed. Connect to it once, and then come back.`,
      };
    case "not_proven":
      return r.writableByOthers
        ? {
            text: "The server has the key and ignores it, because other users there may change your home folder or its .ssh folder. Run this on the server, and try again:",
            fix: "chmod go-w ~ ~/.ssh ~/.ssh/authorized_keys",
          }
        : {
            text: "The server has the key and doesn't accept it by itself. It may want a second factor too, or its administrator keeps keys in another place or doesn't allow them.",
          };
    case "not_installed":
      return { text: `The key couldn't be put on the server: ${r.message}` };
    case "failed":
      return { text: r.message };
  }
}

/** From a saved password to a key that was tested first. */
export function ToKeyDialog({
  client,
  host,
  sharing,
  onEvent,
  onSwitched,
  onClose,
}: {
  client: Pick<BackendClient, "hostToKey">;
  host: HostSummary;
  /** How many other hosts sign in with the same password. */
  sharing: number;
  /** Questions of jump hosts. */
  onEvent: (e: TerminalEvent) => void;
  onSwitched: () => void;
  onClose: () => void;
}) {
  const [done, setDone] = useState(0);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<ToKeyResult | null>(null);
  const problem = result && trouble(result, host.label);
  const switched = result?.status === "switched";

  async function start() {
    if (!client.hostToKey || busy) return;
    setBusy(true);
    setResult(null);
    setDone(0);
    try {
      const r = await client.hostToKey(host.id, (e) => {
        if (e.type === "step") setDone(e.step === "installed" ? 1 : 2);
        else onEvent(e);
      });
      setResult(r);
      if (r.status === "switched") {
        setDone(STEPS.length);
        onSwitched();
      }
    } catch (err) {
      setResult({ status: "failed", message: errorText(err) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal
      title={switched ? `${host.label} signs in with a key` : `Switch ${host.label} to a key`}
      description={
        switched
          ? "The password still works on the server, and stays in your vault."
          : "Acorn makes a key, puts it on the server, and signs in with it to test it. Your password stays saved."
      }
      icon={<KeyRound size={18} />}
      onClose={onClose}
      footer={
        switched ? (
          <button type="button" className="btn btn-primary" onClick={onClose}>
            Done
          </button>
        ) : (
          <>
            <button type="button" className="btn" onClick={onClose} disabled={busy}>
              {result ? "Close" : "Cancel"}
            </button>
            <button
              type="button"
              className="btn btn-primary"
              aria-disabled={busy}
              onClick={() => void start()}
            >
              {busy && <Spinner />} {result ? "Try again" : "Switch to a key"}
            </button>
          </>
        )
      }
    >
      <ol className="to-key-steps" aria-label="Steps" aria-live="polite">
        {STEPS.map((s, i) => (
          <li key={s} className={i < done ? "is-done" : ""}>
            {i < done ? (
              <Check size={15} aria-hidden="true" />
            ) : busy && i === done ? (
              <Spinner size={13} />
            ) : (
              <span className="step-dot" aria-hidden="true" />
            )}
            {s}
            {i < done && <span className="sr-only"> (done)</span>}
          </li>
        ))}
      </ol>
      {problem && (
        <div className="alert alert-error" role="alert">
          <p>{problem.text}</p>
          {problem.fix && <code>{problem.fix}</code>}
          <p>{host.label} still signs in with its password.</p>
        </div>
      )}
      {!result && !busy && (
        <>
          {isProtected(host.environment) && (
            <p className="to-key-note">
              <TriangleAlert size={15} aria-hidden="true" /> This is a production server. One line
              is added to its <code>~/.ssh/authorized_keys</code>.
            </p>
          )}
          {sharing > 0 && (
            <p className="muted small">
              {sharing === 1 ? "1 other server uses" : `${sharing} other servers use`} the same
              password and {sharing === 1 ? "keeps" : "keep"} it until you switch{" "}
              {sharing === 1 ? "it" : "them"} too.
            </p>
          )}
          {(host.jumpHosts?.length ?? 0) > 0 && (
            <p className="muted small">
              A jump host that asks for a code will ask twice, once for each connection.
            </p>
          )}
        </>
      )}
    </Modal>
  );
}
