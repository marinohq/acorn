import { useState } from "react";
import type { BackendClient } from "../api/client";
import { BUNDLED_EXTENSIONS, commandsOf, EXAMPLE_EXTENSION } from "../lib/extensions";
import type { Extension } from "../types";
import type { Notify } from "./Toasts";
import { errorText, Modal, Spinner, ViewHeader } from "./ui";

interface Props {
  client: BackendClient;
  added: Extension[];
  onChange: (added: Extension[]) => void;
  notify: Notify;
}

export function ExtensionsView({ client, added, onChange, notify }: Props) {
  const [reviewing, setReviewing] = useState<Extension | null>(null);
  const [importing, setImporting] = useState(false);
  const available = BUNDLED_EXTENSIONS.filter((b) => !added.some((a) => a.id === b.id));

  function add(ext: Extension) {
    onChange([...added.filter((a) => a.id !== ext.id), ext]);
    setReviewing(null);
    notify(`Added ${ext.name}. Open it from a terminal's Server tools button.`, "success");
  }

  return (
    <div className="view">
      <ViewHeader
        title="Extensions"
        subtitle="Lists and one-click commands for the server you're connected to."
        actions={
          <button type="button" className="btn" onClick={() => setImporting(true)}>
            Add your own
          </button>
        }
      />
      <div className="view-body">
        {added.length > 0 && (
          <section className="block" aria-labelledby="ext-added">
            <h2 id="ext-added">Added</h2>
            <ul className="rows">
              {added.map((e) => {
                const bundled = BUNDLED_EXTENSIONS.find((b) => b.id === e.id);
                // Same id and author, but the copy that came with this version of the app differs.
                const update =
                  bundled &&
                  bundled.author === e.author &&
                  JSON.stringify(commandsOf(bundled)) !== JSON.stringify(commandsOf(e));
                return (
                  <ExtensionRow key={e.id} ext={e}>
                    {update && (
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => setReviewing(bundled)}
                      >
                        Review update
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-sm"
                      aria-label={`Remove ${e.name}`}
                      onClick={() => {
                        onChange(added.filter((a) => a.id !== e.id));
                        notify(`Removed ${e.name}`);
                      }}
                    >
                      Remove
                    </button>
                  </ExtensionRow>
                );
              })}
            </ul>
          </section>
        )}
        {available.length > 0 && (
          <section className="block" aria-labelledby="ext-available">
            <h2 id="ext-available">Included with Acorn</h2>
            <ul className="rows">
              {available.map((e) => (
                <ExtensionRow key={e.id} ext={e}>
                  <button
                    type="button"
                    className="btn btn-sm"
                    aria-label={`Add ${e.name}`}
                    onClick={() => setReviewing(e)}
                  >
                    Add
                  </button>
                </ExtensionRow>
              ))}
            </ul>
          </section>
        )}
      </div>
      {importing && (
        <ImportDialog
          client={client}
          onClose={() => setImporting(false)}
          onRead={(e) => {
            setImporting(false);
            setReviewing(e);
          }}
        />
      )}
      {reviewing && (
        <ReviewDialog
          ext={reviewing}
          replaces={added.some((a) => a.id === reviewing.id)}
          onAdd={() => add(reviewing)}
          onClose={() => setReviewing(null)}
        />
      )}
    </div>
  );
}

function ExtensionRow({ ext, children }: { ext: Extension; children: React.ReactNode }) {
  const lists = (ext.views ?? []).map((v) => v.title);
  return (
    <li className="row-item">
      <div className="row-text">
        <strong>{ext.name}</strong>
        <span className="muted">{ext.description}</span>
        {lists.length > 1 && <span className="muted small">Shows {lists.join(", ")}</span>}
      </div>
      <div className="item-actions">{children}</div>
    </li>
  );
}

/** Nothing is added before its commands have been on screen. */
function ReviewDialog({
  ext,
  replaces,
  onAdd,
  onClose,
}: {
  ext: Extension;
  replaces: boolean;
  onAdd: () => void;
  onClose: () => void;
}) {
  return (
    <Modal
      title={`${replaces ? "Replace" : "Add"} ${ext.name}?`}
      description={`By ${ext.author}. It can run these commands on servers you open it on, as the user you signed in with.`}
      size="lg"
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="button" className="btn btn-primary" onClick={onAdd}>
            {replaces ? "Replace" : "Add"} {ext.name}
          </button>
        </>
      }
    >
      <dl className="command-list">
        {commandsOf(ext).map((c, i) => (
          <div key={i}>
            <dt>{c.title}</dt>
            <dd>
              <code>{c.command}</code>
            </dd>
          </div>
        ))}
      </dl>
    </Modal>
  );
}

function ImportDialog({
  client,
  onRead,
  onClose,
}: {
  client: BackendClient;
  onRead: (ext: Extension) => void;
  onClose: () => void;
}) {
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const isUrl = /^https?:\/\//i.test(input.trim());

  async function submit() {
    setBusy(true);
    setError(null);
    try {
      const text = isUrl ? await client.fetchLooks?.(input.trim()) : input;
      if (!text || !client.readExtension) throw new Error("This only works in the desktop app.");
      onRead(await client.readExtension(text));
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }

  return (
    <Modal
      title="Add your own extension"
      description="Paste the file, or the https address of one. You'll see its commands before it's added."
      size="lg"
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={() => setInput(EXAMPLE_EXTENSION)}>
            Start from an example
          </button>
          <span className="spacer" />
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy || !input.trim()}
            onClick={() => void submit()}
          >
            {busy && <Spinner />} {isUrl ? "Download and review" : "Review"}
          </button>
        </>
      }
    >
      <label className="field">
        <span>Extension file or address</span>
        <textarea
          className="mono"
          rows={16}
          spellCheck={false}
          value={input}
          onChange={(e) => setInput(e.target.value)}
        />
      </label>
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
    </Modal>
  );
}
