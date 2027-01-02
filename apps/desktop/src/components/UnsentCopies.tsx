import { Copy, Trash2 } from "lucide-react";
import { useState } from "react";
import { formatAgo } from "../lib/hostColor";
import { shownName } from "../lib/shownName";
import type { UnsentCopy } from "../types";
import { type Notify, PathText } from "./Toasts";
import { ConfirmDialog, errorText, IconButton, Modal } from "./ui";

/** Files of servers that were edited on this computer and never sent back. */
export function UnsentCopies({
  copies: initial,
  onDiscard,
  onClose,
  notify,
}: {
  copies: readonly UnsentCopy[];
  onDiscard?: (id: string) => Promise<void>;
  onClose: () => void;
  notify: Notify;
}) {
  const [copies, setCopies] = useState(initial);
  const [deleting, setDeleting] = useState<UnsentCopy | null>(null);
  const [busy, setBusy] = useState(false);

  async function discard(copy: UnsentCopy) {
    setBusy(true);
    try {
      await onDiscard?.(copy.id);
      const left = copies.filter((c) => c.id !== copy.id);
      setCopies(left);
      if (left.length === 0) onClose();
    } catch (err) {
      notify(errorText(err), "error");
    } finally {
      setBusy(false);
      setDeleting(null);
    }
  }

  return (
    <Modal
      title="Edited files that were not sent"
      description="Your changes are only on this computer. To send one, open the server under Files and upload it from the folder below."
      onClose={onClose}
      footer={
        <button type="button" className="btn" onClick={onClose}>
          Close
        </button>
      }
    >
      <ul className="rows" aria-label="Files that were not sent">
        {copies.map((c) => (
          <li key={c.id} className="row-item">
            <span className="row-text">
              <strong>{shownName(c.name)}</strong>
              <span className="muted">Changed {formatAgo(c.changedAt * 1000).toLowerCase()}</span>
              <PathText path={c.path} />
            </span>
            <IconButton
              label={`Copy the path of ${shownName(c.name)}`}
              onClick={() => {
                void navigator.clipboard?.writeText(c.path);
                notify("Copied path", "success");
              }}
            >
              <Copy size={15} />
            </IconButton>
            {onDiscard && (
              <IconButton label={`Delete ${shownName(c.name)}`} onClick={() => setDeleting(c)}>
                <Trash2 size={15} />
              </IconButton>
            )}
          </li>
        ))}
      </ul>
      {deleting && (
        <ConfirmDialog
          title={`Delete your copy of ${shownName(deleting.name)}?`}
          body="The changes in it never reached the server. They are lost for good."
          confirmLabel="Delete"
          busy={busy}
          onCancel={() => setDeleting(null)}
          onConfirm={() => void discard(deleting)}
        />
      )}
    </Modal>
  );
}
