import { Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import type { CredentialSummary, GroupInput, GroupSummary, HostSummary } from "../types";
import { Form } from "./Form";
import { Select } from "./Select";
import { ConfirmDialog, errorText, SaveError, Sheet } from "./ui";
import { WayEditor } from "./WayEditor";

/** A group: its name, and what its hosts use when they don't say it themselves. */
export function GroupPanel({
  group,
  groups,
  hosts,
  credentials,
  onSave,
  onDelete,
  onLoadNewer,
  onClose,
}: {
  /** null: a new one. */
  group: GroupSummary | null;
  groups: readonly GroupSummary[];
  hosts: readonly HostSummary[];
  credentials: readonly CredentialSummary[];
  onSave: (input: GroupInput) => Promise<unknown>;
  onDelete: (id: string) => Promise<void>;
  onLoadNewer: (group: GroupSummary) => void;
  onClose: () => void;
}) {
  const [label, setLabel] = useState(group?.label ?? "");
  const [username, setUsername] = useState(group?.username ?? "");
  const [credentialId, setCredentialId] = useState(group?.credentialId ?? "");
  const [jumpHosts, setJumpHosts] = useState(group?.jumpHosts ?? []);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const newer = group && groups.find((g) => g.id === group.id && g.revision !== group.revision);
  const inside = group ? hosts.filter((h) => h.groupId === group.id).length : 0;

  async function run(what: () => Promise<unknown>) {
    setBusy(true);
    setError(null);
    try {
      await what();
      onClose();
    } catch (err) {
      setError(errorText(err));
      setConfirming(false);
    } finally {
      setBusy(false);
    }
  }

  function submit(e: FormEvent) {
    e.preventDefault();
    void run(() =>
      onSave({
        id: group?.id,
        revision: group?.revision,
        label: label.trim(),
        username: username.trim() || null,
        credentialId: credentialId || null,
        jumpHosts,
      }),
    );
  }

  return (
    <Sheet
      label={group ? "Edit group" : "New group"}
      title={group ? group.label : "New group"}
      subtitle="Hosts in it use what you set here, unless they have their own."
      onClose={onClose}
      footer={
        <>
          {group && (
            <button
              type="button"
              className="btn btn-ghost-danger"
              disabled={busy}
              onClick={() => setConfirming(true)}
            >
              <Trash2 size={15} aria-hidden="true" /> Delete group
            </button>
          )}
          <span className="spacer" />
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" form="group-form" className="btn btn-primary" disabled={busy}>
            Save group
          </button>
        </>
      }
    >
      {error && (
        <SaveError error={error} onLoadNewer={newer ? () => onLoadNewer(newer) : undefined} />
      )}
      <Form id="group-form" onSubmit={submit} className="form-stack">
        <label className="field">
          <span>Name</span>
          <input
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            placeholder="Production"
            required
            // biome-ignore lint/a11y/noAutofocus: first field of an explicitly opened editor
            autoFocus={!group}
          />
        </label>
        <fieldset className="form-section">
          <legend>For its hosts</legend>
          <label className="field">
            <span>Username</span>
            <input
              value={username}
              onChange={(e) => setUsername(e.target.value)}
              placeholder="Set on each host"
              spellCheck={false}
              autoCapitalize="off"
            />
          </label>
          <Select
            label="Credential"
            value={credentialId}
            onChange={setCredentialId}
            options={[
              { value: "", label: "Set on each host" },
              ...credentials.map((c) => ({
                value: c.id,
                label: c.label,
                note: c.method.replace("_", " "),
              })),
            ]}
          />
          <WayEditor hops={jumpHosts} hosts={hosts} end="Its hosts" onChange={setJumpHosts} />
          <p className="muted small">
            A jump host can be in the group as well. It is reached directly.
          </p>
        </fieldset>
      </Form>
      {confirming && group && (
        <ConfirmDialog
          title={`Delete ${group.label}?`}
          body={
            inside === 0
              ? "No host is in it."
              : `${inside === 1 ? "Its host stays" : `Its ${inside} hosts stay`}, without a group and without what the group set for ${inside === 1 ? "it" : "them"}.`
          }
          confirmLabel="Delete"
          busy={busy}
          onConfirm={() => void run(() => onDelete(group.id))}
          onCancel={() => setConfirming(false)}
        />
      )}
    </Sheet>
  );
}
