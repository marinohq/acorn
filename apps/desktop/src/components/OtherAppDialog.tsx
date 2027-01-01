import { useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import type { OtherApp } from "../types";
import { Form } from "./Form";
import { PathField } from "./PathField";
import { SkippedLines } from "./SkippedLines";
import { errorText, Modal, Spinner } from "./ui";

interface Props {
  client: BackendClient;
  onClose: () => void;
  onImported: (count: number) => void;
}

/** Bring servers over from PuTTY, MobaXterm, WindTerm, Termius or any table with a host column. */
export function OtherAppDialog({ client, onClose, onImported }: Props) {
  const [files, setFiles] = useState<string[]>([]);
  const [path, setPath] = useState("");
  /** What was read, and from where: the field may have changed since. */
  const [found, setFound] = useState<{ path: string; app: OtherApp } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let over = false;
    client
      .otherAppFiles?.()
      .then((f) => !over && setFiles(f))
      .catch(() => {}); // Only a shortcut: the path can still be typed.
    return () => {
      over = true;
    };
  }, [client]);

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

  const read = (from: string) =>
    run(async () => {
      setPath(from);
      setFound(null);
      const app = await client.otherAppRead?.(from);
      if (app) setFound({ path: from, app });
    });

  const count = found?.app.hosts.length ?? 0;
  return (
    <Modal
      title="Import from another app"
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy || count === 0}
            onClick={() =>
              found &&
              void run(async () => onImported((await client.otherAppImport?.(found.path)) ?? 0))
            }
          >
            {busy && <Spinner />} Import {count === 1 ? "1 host" : `${count} hosts`}
          </button>
        </>
      }
    >
      <div className="form-stack">
        <p className="muted small">
          Reads sessions from PuTTY (.reg), MobaXterm (.mxtsessions) or WindTerm (user.sessions),
          and tables with a host column (.csv), such as Termius writes. Passwords in the file stay
          there.
        </p>
        {files.length > 0 && !found && (
          <ul className="device-list" aria-label="Files on this computer">
            {files.map((f) => (
              <li key={f}>
                <button type="button" className="btn btn-ghost" onClick={() => void read(f)}>
                  {f}
                </button>
              </li>
            ))}
          </ul>
        )}
        <Form
          className="field-row"
          onSubmit={(e) => {
            e.preventDefault();
            if (path.trim()) void read(path.trim());
          }}
        >
          <PathField
            client={client}
            what="other_app"
            label="Path of the file"
            quiet
            placeholder="~/Downloads/sessions.reg"
            value={path}
            onChange={setPath}
          />
          <button type="submit" className="btn" disabled={busy || !path.trim()}>
            Read
          </button>
        </Form>
        {found && (
          <>
            <p role="status">
              Found {count} new {count === 1 ? "host" : "hosts"} in {found.app.source}
              {found.app.alreadyThere > 0 && `, and ${found.app.alreadyThere} you already have`}.
            </p>
            {count > 0 && (
              <ul className="device-list" aria-label="New hosts">
                {found.app.hosts.map((h, i) => (
                  <li key={i}>
                    {h.name}{" "}
                    <span className="muted small">
                      {h.username ? `${h.username}@` : ""}
                      {h.address}
                      {h.port === 22 ? "" : `:${h.port}`}
                    </span>
                  </li>
                ))}
              </ul>
            )}
            {found.app.secretsIgnored > 0 && (
              <div className="alert alert-warn" role="status">
                The file holds passwords or keys. They were not imported. Add them in Keychain, then
                delete the file.
              </div>
            )}
            <SkippedLines warnings={found.app.skipped} />
          </>
        )}
        {error && (
          <div className="alert alert-error" role="alert">
            {error}
          </div>
        )}
      </div>
    </Modal>
  );
}
