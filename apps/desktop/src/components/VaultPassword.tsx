import { KeyRound } from "lucide-react";
import { type FormEvent, useRef, useState } from "react";
import type { BackendClient } from "../api/client";
import { Form } from "./Form";
import type { Notify } from "./Toasts";
import { errorText, Modal, Spinner } from "./ui";
import { NewPassword, PasswordField, passwordProblem, RecoveryKey } from "./VaultSecrets";

/** Change the master password, or replace the recovery key. */
export function VaultPassword({
  client,
  notify,
  synced,
  onChanged,
}: {
  client: BackendClient;
  notify: Notify;
  /** Other computers may use this vault too. */
  synced: boolean;
  /** The change is made on this computer, and may be sent to the others. */
  onChanged: () => void;
}) {
  const [open, setOpen] = useState<"password" | "recovery" | null>(null);
  const close = () => setOpen(null);
  return (
    <section className="panel" aria-labelledby="password-title">
      <h2 id="password-title" className="panel-title">
        Master password and recovery key
      </h2>
      <p className="muted small">
        The password opens this vault. The recovery key opens it when the password is forgotten.
      </p>
      <div className="row">
        <button type="button" className="btn" onClick={() => setOpen("password")}>
          Change master password
        </button>
        <button type="button" className="btn" onClick={() => setOpen("recovery")}>
          Make a new recovery key
        </button>
      </div>
      {open === "password" && (
        <ChangePassword {...{ client, notify, synced, onChanged }} onClose={close} />
      )}
      {open === "recovery" && (
        <NewRecoveryKey {...{ client, notify, synced, onChanged }} onClose={close} />
      )}
    </section>
  );
}

interface DialogProps {
  client: BackendClient;
  notify: Notify;
  synced: boolean;
  onChanged: () => void;
  onClose: () => void;
}

/** What a change means for the computers that share this vault. */
function OtherComputers({ old }: { old: string }) {
  return (
    <p className="muted small">
      Your other computers take this over at their next sync. An old copy of the sync folder can
      still be opened with {old}, so delete copies you don't need.
    </p>
  );
}

function ChangePassword({ client, notify, synced, onChanged, onClose }: DialogProps) {
  const [current, setCurrent] = useState("");
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [problem, setProblem] = useState<{ text: string } | null>(null);
  const [reveal, setReveal] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const first = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);

  async function submit(e: FormEvent) {
    e.preventDefault();
    const wrong = passwordProblem(password, confirm);
    setProblem(wrong ? { text: wrong } : null);
    setError(null);
    if (wrong) return;
    setBusy(true);
    try {
      await client.changeMasterPassword?.(current, password);
      notify("Master password changed", "success");
      onChanged();
      onClose();
    } catch (err) {
      setError(errorText(err));
      setCurrent("");
      first.current?.focus();
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal
      title="Change master password"
      description="Your recovery key and everything in the vault stay as they are."
      onClose={busy ? undefined : onClose}
      initialFocus={first}
    >
      <Form className="form-stack" onSubmit={submit}>
        {error && (
          <div className="alert alert-error" role="alert">
            {error}
          </div>
        )}
        <PasswordField
          label="Current password or recovery key"
          value={current}
          onChange={setCurrent}
          autoComplete="current-password"
          inputRef={first}
          reveal={reveal}
          onReveal={() => setReveal((v) => !v)}
        />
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
        />
        {synced && <OtherComputers old="the old password" />}
        <div className="row-end">
          <button type="button" className="btn" disabled={busy} onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="btn btn-primary" disabled={busy}>
            {busy && <Spinner />} Change password
          </button>
        </div>
      </Form>
    </Modal>
  );
}

function NewRecoveryKey({ client, notify, synced, onChanged, onClose }: DialogProps) {
  const [password, setPassword] = useState("");
  const [reveal, setReveal] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const first = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [key, setKey] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  async function submit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    setBusy(true);
    try {
      setKey((await client.renewRecoveryKey?.(password)) ?? null);
      onChanged();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setPassword("");
      setBusy(false);
    }
  }

  if (key)
    // No way out but the button: the old key is gone, and this one is never shown again.
    return (
      <Modal
        title="Save your new recovery key"
        icon={<KeyRound size={18} />}
        description="This is shown once. The old key no longer works, so throw it away."
        footer={
          <button
            type="button"
            className="btn btn-primary"
            disabled={!saved}
            onClick={() => {
              notify("New recovery key in use", "success");
              onClose();
            }}
          >
            Done
          </button>
        }
      >
        <RecoveryKey value={key} saved={saved} onSaved={setSaved} />
      </Modal>
    );

  return (
    <Modal
      title="Make a new recovery key"
      description="Do this if the old key was lost or somebody saw it. The old key stops working at once."
      onClose={busy ? undefined : onClose}
      initialFocus={first}
      size="sm"
    >
      <Form className="form-stack" onSubmit={submit}>
        {error && (
          <div className="alert alert-error" role="alert">
            {error}
          </div>
        )}
        <PasswordField
          label="Master password"
          value={password}
          onChange={setPassword}
          autoComplete="current-password"
          inputRef={first}
          reveal={reveal}
          onReveal={() => setReveal((v) => !v)}
        />
        {synced && <OtherComputers old="the old key" />}
        <div className="row-end">
          <button type="button" className="btn" disabled={busy} onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="btn btn-primary" disabled={busy}>
            {busy && <Spinner />} Make new key
          </button>
        </div>
      </Form>
    </Modal>
  );
}
