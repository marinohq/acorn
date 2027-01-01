import { KeyRound, Pencil, Plus, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import { search } from "../lib/search";
import type {
  CredentialSummary,
  HostSummary,
  KnownHostSummary,
  NewCredentialInput,
} from "../types";
import { CredentialForm } from "./CredentialForm";
import { KeyDialog } from "./KeyDialog";
import { ServerIcon } from "./ServerIcon";
import type { SftpSession } from "./SftpView";
import type { Notify } from "./Toasts";
import {
  ConfirmDialog,
  DetailPane,
  errorText,
  Facts,
  Found,
  NotRead,
  PickRow,
  SEARCH_FROM,
  SearchField,
  Sheet,
  ViewHeader,
} from "./ui";

interface Props {
  /** Set while the vault hasn't been read, with the reason if that failed. */
  unread?: { error: string | null } | null;
  onReadAgain?: () => void;
  client: BackendClient;
  credentials: CredentialSummary[];
  onCreateCredential: (input: NewCredentialInput) => Promise<CredentialSummary>;
  hosts?: HostSummary[];
  onEditHost?: (h: HostSummary) => void;
  notify: Notify;
  /** Connected servers, for installing a key. */
  sessions?: SftpSession[];
  onCredentialsChanged?: () => void;
}

const METHOD_LABEL = {
  password: "Password",
  private_key: "Private key",
  agent: "SSH agent",
} as const;

const NO_SESSIONS: SftpSession[] = [];
const NO_HOSTS: HostSummary[] = [];
const addressOf = (k: KnownHostSummary) => `${k.pattern}${k.port !== 22 ? `:${k.port}` : ""}`;

export function KeychainView({
  unread,
  onReadAgain,
  client,
  credentials,
  onCreateCredential,
  hosts = NO_HOSTS,
  onEditHost,
  notify,
  sessions = NO_SESSIONS,
  onCredentialsChanged = () => {},
}: Props) {
  const [known, setKnown] = useState<KnownHostSummary[]>([]);
  const [query, setQuery] = useState("");
  const [adding, setAdding] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [removing, setRemoving] = useState<KnownHostSummary | null>(null);
  const [editing, setEditing] = useState<CredentialSummary | null>(null);
  const [deleting, setDeleting] = useState<CredentialSummary | null>(null);

  const [keyDialog, setKeyDialog] = useState<{
    credential?: CredentialSummary;
    publicKey?: string;
  } | null>(null);

  async function showPublicKey(credential: CredentialSummary) {
    try {
      setKeyDialog({ credential, publicKey: await client.publicKey?.(credential.id) });
    } catch (err) {
      notify(errorText(err), "error");
    }
  }

  const loadKnown = useCallback(async () => {
    try {
      setKnown(await client.listKnownHosts());
    } catch (err) {
      notify(errorText(err), "error");
    }
  }, [client, notify]);

  useEffect(() => {
    void loadKnown();
  }, [loadKnown]);

  const credentialsFound = search(credentials, query, (c) => [
    c.label,
    c.username,
    METHOD_LABEL[c.method],
  ]);
  const knownFound = search(known, query, (k) => [addressOf(k), k.algorithm, k.marker]);
  const searches = credentials.length + known.length >= SEARCH_FROM;

  const key = known.find((k) => k.id === selectedId);
  const credential = key
    ? undefined
    : (credentials.find((c) => c.id === selectedId) ?? credentials[0]);
  const shownKey = key ?? (credential ? undefined : known[0]);

  return (
    <div className="view with-detail">
      <div className="view-main">
        <ViewHeader
          title="Keychain"
          subtitle="What you sign in with, and the servers you trust."
          actions={
            <>
              {client.generateKey && (
                <button
                  type="button"
                  id="create-key"
                  className="btn"
                  onClick={() => setKeyDialog({})}
                >
                  <KeyRound size={15} aria-hidden="true" /> Create SSH key
                </button>
              )}
              <button type="button" className="btn btn-primary" onClick={() => setAdding(true)}>
                <Plus size={15} aria-hidden="true" /> New credential
              </button>
            </>
          }
        >
          {searches && (
            <div className="hosts-toolbar">
              <SearchField
                label="Search credentials and known hosts"
                placeholder="Find a credential or known host"
                value={query}
                onChange={setQuery}
              />
            </div>
          )}
        </ViewHeader>
        <div className="view-body">
          <section aria-labelledby="cred-title">
            <h2 id="cred-title" className="group-title">
              Credentials <span className="group-count">{credentials.length}</span>
            </h2>
            {credentials.length === 0 && unread ? (
              <NotRead what="credentials" error={unread.error} onRetry={() => onReadAgain?.()} />
            ) : credentials.length === 0 ? (
              <p className="muted">
                No credentials yet. Hosts without one use your system SSH agent.
              </p>
            ) : (
              <ul className="pick-list">
                {credentialsFound.map((c) => (
                  <PickRow
                    key={c.id}
                    selected={c.id === credential?.id}
                    onSelect={() => setSelectedId(c.id)}
                    title={<Found text={c.label} query={query} />}
                    note={METHOD_LABEL[c.method]}
                    aside={<span className="pick-state">{usage(hosts, c.id)}</span>}
                  />
                ))}
                {credentialsFound.length === 0 && <li className="muted">No credential matches.</li>}
              </ul>
            )}
          </section>

          <section aria-labelledby="kh-title">
            <h2 id="kh-title" className="group-title">
              Known hosts <span className="group-count">{known.length}</span>
            </h2>
            {known.length === 0 ? (
              <p className="muted">
                No trusted servers yet. You confirm each server's fingerprint the first time you
                connect.
              </p>
            ) : (
              <ul className="pick-list">
                {knownFound.map((k) => (
                  <PickRow
                    key={k.id}
                    selected={k.id === shownKey?.id}
                    onSelect={() => setSelectedId(k.id)}
                    title={
                      <span className="mono">
                        <Found text={addressOf(k)} query={query} />
                      </span>
                    }
                    note={k.algorithm}
                    aside={
                      k.marker === "revoked" ? (
                        <span className="env-pill env-prod">Revoked</span>
                      ) : k.marker === "cert_authority" ? (
                        <span className="pick-state">Authority</span>
                      ) : undefined
                    }
                  />
                ))}
                {knownFound.length === 0 && <li className="muted">No known host matches.</li>}
              </ul>
            )}
          </section>
        </div>
      </div>

      {credential && (
        <DetailPane
          label={credential.label}
          title={credential.label}
          subtitle="The secret stays encrypted in your vault and is never shown here."
          actions={
            <>
              {credential.method === "private_key" && client.publicKey && (
                <button
                  type="button"
                  className="btn"
                  onClick={() => void showPublicKey(credential)}
                >
                  Show public key
                </button>
              )}
              {client.updateCredential && (
                <button type="button" className="btn" onClick={() => setEditing(credential)}>
                  <Pencil size={14} aria-hidden="true" /> Edit
                </button>
              )}
              {client.deleteCredential && (
                <button type="button" className="btn" onClick={() => setDeleting(credential)}>
                  <Trash2 size={14} aria-hidden="true" /> Delete
                </button>
              )}
            </>
          }
        >
          <Facts
            items={[
              ["Type", METHOD_LABEL[credential.method]],
              ["Username", credential.username ?? "Set on each host"],
            ]}
          />
          <HostLinks
            title="Used by"
            empty="No host uses this yet. Choose it when you edit a host."
            hosts={hosts.filter((h) => h.credentialId === credential.id)}
            onEditHost={onEditHost}
          />
        </DetailPane>
      )}
      {shownKey && (
        <DetailPane
          label={addressOf(shownKey)}
          title={<span className="mono">{addressOf(shownKey)}</span>}
          subtitle={
            shownKey.marker === "revoked"
              ? "This key is revoked. Connections that present it are blocked."
              : "Connections are blocked if this server ever presents a different key."
          }
          actions={
            <button type="button" className="btn" onClick={() => setRemoving(shownKey)}>
              <Trash2 size={14} aria-hidden="true" /> Forget this key
            </button>
          }
        >
          <Facts
            items={[
              ["Key type", <code key="k">{shownKey.algorithm}</code>],
              ["Fingerprint", <code key="f">{shownKey.fingerprint}</code>],
            ]}
          />
          <HostLinks
            title="Hosts at this address"
            empty="None of your saved hosts use this address."
            hosts={hosts.filter(
              (h) =>
                [h.hostname, ...(h.otherAddresses ?? [])].includes(shownKey.pattern) &&
                h.port === shownKey.port,
            )}
            onEditHost={onEditHost}
          />
        </DetailPane>
      )}

      {adding && (
        <Sheet label="New credential" title="New credential" onClose={() => setAdding(false)}>
          <CredentialForm
            onCreate={onCreateCredential}
            onCreated={(c) => {
              setAdding(false);
              notify(`Saved ${c.label}`, "success");
            }}
            onCancel={() => setAdding(false)}
          />
        </Sheet>
      )}
      {editing && (
        <Sheet
          label="Edit credential"
          title={`Edit ${editing.label}`}
          onClose={() => setEditing(null)}
        >
          <CredentialForm
            credential={editing}
            onCreate={onCreateCredential}
            onUpdate={async (label, username, secret) => {
              if (!client.updateCredential) throw new Error("Not available here.");
              return client.updateCredential(editing.id, editing.revision, label, username, secret);
            }}
            onCreated={(c) => {
              setEditing(null);
              notify(`Saved ${c.label}`, "success");
              onCredentialsChanged();
            }}
            onCancel={() => setEditing(null)}
          />
        </Sheet>
      )}
      {deleting && (
        <ConfirmDialog
          title={`Delete ${deleting.label}?`}
          body={`${deletionNote(hosts, deleting.id)} It is also deleted on computers that sync with this one. Public keys installed on servers stay there.`}
          confirmLabel="Delete credential"
          onCancel={() => setDeleting(null)}
          onConfirm={async () => {
            const c = deleting;
            setDeleting(null);
            try {
              await client.deleteCredential?.(c.id);
              notify(`Deleted ${c.label}`);
              onCredentialsChanged();
            } catch (err) {
              notify(errorText(err), "error");
            }
          }}
        />
      )}
      {keyDialog && (
        <KeyDialog
          client={client}
          credential={keyDialog.credential}
          initialPublicKey={keyDialog.publicKey}
          sessions={sessions}
          onCreated={onCredentialsChanged}
          onClose={() => setKeyDialog(null)}
          notify={notify}
        />
      )}
      {removing && (
        <ConfirmDialog
          title={`Forget host key for ${removing.pattern}?`}
          body="You will be asked to verify the fingerprint again on the next connection. Do this only if you know the server's key changed legitimately."
          confirmLabel="Forget key"
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            const k = removing;
            setRemoving(null);
            try {
              await client.removeKnownHost(k.pattern, k.port);
              notify(`Forgot key for ${k.pattern}`);
            } catch (err) {
              notify(errorText(err), "error");
            }
            await loadKnown();
          }}
        />
      )}
    </div>
  );
}

function usage(hosts: HostSummary[], credentialId: string): string {
  const n = hosts.filter((h) => h.credentialId === credentialId).length;
  return n === 0 ? "Not used" : n === 1 ? "1 host" : `${n} hosts`;
}

function deletionNote(hosts: HostSummary[], credentialId: string): string {
  const names = hosts.filter((h) => h.credentialId === credentialId).map((h) => h.label);
  if (names.length === 0) return "No host uses it.";
  const shown = names.slice(0, 3).join(", ");
  const more = names.length > 3 ? ` and ${names.length - 3} more` : "";
  return `${shown}${more} ${names.length === 1 ? "signs" : "sign"} in with it, and will ask you how to sign in instead.`;
}

function HostLinks({
  title,
  empty,
  hosts,
  onEditHost,
}: {
  title: string;
  empty: string;
  hosts: HostSummary[];
  onEditHost?: (h: HostSummary) => void;
}) {
  return (
    <div>
      <h3 className="detail-sub">{title}</h3>
      {hosts.length === 0 ? (
        <p className="muted">{empty}</p>
      ) : (
        <ul className="host-links">
          {hosts.map((h) => (
            <li key={h.id}>
              <button type="button" onClick={() => onEditHost?.(h)} aria-label={`Edit ${h.label}`}>
                <ServerIcon host={h} size="sm" />
                <span>{h.label}</span>
                <span className="host-addr">{h.hostname}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
