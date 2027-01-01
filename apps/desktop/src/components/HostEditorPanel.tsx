import { CopyPlus, KeyRound, Plus, ShieldCheck, Trash2 } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { customEnvironments, isProtected } from "../lib/environment";
import { parseAddress } from "../lib/findHost";
import { completeHosts } from "../lib/groups";
import { HOST_COLORS, type HostColor } from "../lib/hostColor";
import type { CustomIcon } from "../lib/images";
import { terminalName } from "../lib/terminals";
import type {
  CredentialSummary,
  DetectedBackend,
  Environment,
  GroupSummary,
  HostInput,
  HostSummary,
  NewCredentialInput,
} from "../types";
import { CredentialForm } from "./CredentialForm";
import { EnvironmentPicker } from "./EnvironmentPicker";
import { Form } from "./Form";
import { IconPicker } from "./IconPicker";
import { PlaceFields } from "./PlaceDialog";
import { Select } from "./Select";
import { ServerIcon } from "./ServerIcon";
import { ConfirmDialog, errorText, SaveError, Sheet } from "./ui";
import { WayEditor } from "./WayEditor";

interface Props {
  host: HostSummary | null;
  /** For a new host: the one it starts as a copy of. */
  copyOf?: HostSummary;
  /** Typed before the form opened: a new host starts with it. */
  address?: string;
  allHosts?: HostSummary[];
  groups?: GroupSummary[];
  onCreateGroup?: (label: string) => Promise<GroupSummary | undefined>;
  credentials: CredentialSummary[];
  detectTerminals?: () => Promise<DetectedBackend[]>;
  /** Resolves to the saved host, so a new host's colour can be stored by id. */
  onSave: (input: HostInput) => Promise<HostSummary | undefined>;
  color?: HostColor | null;
  onColorChange?: (hostId: string, color: HostColor | null) => void;
  icons?: readonly CustomIcon[];
  icon?: string | null;
  onIconChange?: (hostId: string, iconId: string | null) => void;
  onAddIcon?: (icon: CustomIcon) => boolean;
  onDeleteIcon?: (id: string) => void;
  onDelete?: (id: string) => Promise<void>;
  onDuplicate?: (host: HostSummary) => void;
  /** Opens the form again with the version the vault has by now. */
  onLoadNewer?: (host: HostSummary) => void;
  onCreateCredential: (input: NewCredentialInput) => Promise<CredentialSummary>;
  onClose: () => void;
}

/** "web copy", or "web copy 2" if there is one already. */
/** Not an id: opens the field for a name. */
const NEW_GROUP = "new";

export function copyName(label: string, taken: readonly string[]): string {
  const base = `${label.replace(/ copy( \d+)?$/, "")} copy`;
  let name = base;
  for (let n = 2; taken.includes(name); n++) name = `${base} ${n}`;
  return name;
}

export function HostEditorPanel({
  host,
  copyOf,
  address,
  allHosts = [],
  groups = [],
  onCreateGroup,
  credentials,
  detectTerminals,
  onSave,
  onDelete,
  onDuplicate,
  onLoadNewer,
  onCreateCredential,
  color: initialColor = null,
  onColorChange,
  icons = [],
  icon: initialIcon = null,
  onIconChange,
  onAddIcon,
  onDeleteIcon,
  onClose,
}: Props) {
  const [color, setColor] = useState<HostColor | null>(initialColor);
  // What the fields start with. A copy is a new host, so it has no id and no revision.
  const from = host ?? copyOf;
  const [typed] = useState(() => (from || !address ? null : parseAddress(address)));
  const [label, setLabel] = useState(() =>
    copyOf
      ? copyName(
          copyOf.label,
          allHosts.map((h) => h.label),
        )
      : (host?.label ?? ""),
  );
  const [hostname, setHostname] = useState(from?.hostname ?? typed?.hostname ?? "");
  const [port, setPort] = useState(String(from?.port ?? typed?.port ?? 22));
  const [username, setUsername] = useState(from?.username ?? typed?.username ?? "");
  const [environment, setEnvironment] = useState<Environment>(from?.environment ?? "none");
  const [groupId, setGroupId] = useState(from?.groupId ?? "");
  const [tagsText, setTagsText] = useState(from?.tags.join(", ") ?? "");
  const [credentialId, setCredentialId] = useState(from?.credentialId ?? "");
  const [notes, setNotes] = useState(from?.notes ?? "");
  const [otherText, setOtherText] = useState(host?.otherAddresses?.join("\n") ?? "");
  const [uplink, setUplink] = useState(from?.uplink ?? "");
  const [uplinkPort, setUplinkPort] = useState(host?.uplinkPort ?? "");
  const [jumpHosts, setJumpHosts] = useState<string[]>(from?.jumpHosts ?? []);
  const [osc52Clipboard, setOsc52Clipboard] = useState(from?.osc52Clipboard ?? false);
  const [confirmPaste, setConfirmPaste] = useState<boolean>(
    from?.confirmMultilinePaste ?? isProtected(from?.environment),
  );
  const [confirmPasteTouched, setConfirmPasteTouched] = useState(
    from?.confirmMultilinePaste != null,
  );
  const [preferMosh, setPreferMosh] = useState(from?.preferMosh ?? false);
  const [preferredTerminal, setPreferredTerminal] = useState(from?.preferredTerminal ?? "");
  const [terminals, setTerminals] = useState<DetectedBackend[]>([]);
  useEffect(() => {
    detectTerminals?.()
      .then(setTerminals)
      .catch(() => {});
  }, [detectTerminals]);
  const installed = terminals.filter((t) => t.available);
  const terminalOptions = [
    { value: "", label: "Built-in terminal" },
    ...installed.map((t) => ({ value: t.id, label: t.label, note: t.note })),
    // Saved on another computer, or removed here since.
    ...(preferredTerminal && !installed.some((t) => t.id === preferredTerminal)
      ? [
          {
            value: preferredTerminal,
            label: terminalName(preferredTerminal),
            note: "not found on this computer",
          },
        ]
      : []),
  ];
  const [tmux, setTmux] = useState(from?.tmuxAutoAttach ?? "");
  const [startup, setStartup] = useState(from?.startupCommand ?? "");
  const [proxy, setProxy] = useState(from?.proxy ?? "");
  const [envText, setEnvText] = useState(() =>
    Object.entries(from?.env ?? {})
      .map(([k, v]) => `${k}=${v}`)
      .join("\n"),
  );
  const [icon, setIcon] = useState<string | null>(
    // One of the user's images, which only this computer knows, or one of the app's.
    icons.some((i) => i.id === initialIcon) ? initialIcon : (from?.icon ?? null),
  );
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [addingCred, setAddingCred] = useState(false);
  const [namingGroup, setNamingGroup] = useState(false);
  const [groupName, setGroupName] = useState("");
  const [confirmDelete, setConfirmDelete] = useState(false);

  const newer = host && allHosts.find((h) => h.id === host.id && h.revision !== host.revision);
  const group = groups.find((g) => g.id === groupId);
  // What the fields that are left empty stand for.
  const bare: HostSummary = {
    id: host?.id ?? "",
    revision: 0,
    label,
    hostname,
    port: 22,
    username: null,
    groupId: groupId || null,
    tags: [],
    environment,
    credentialId: null,
    notes: null,
  };
  const shared =
    completeHosts([...allHosts.filter((h) => h.id !== bare.id), bare], groups, credentials).at(
      -1,
    ) ?? bare;
  const sharedCredential = credentials.find((c) => c.id === shared.credentialId);

  async function createGroup() {
    const name = groupName.trim();
    if (!name || !onCreateGroup) return;
    setBusy(true);
    setError(null);
    try {
      const made = await onCreateGroup(name);
      if (made) setGroupId(made.id);
      setNamingGroup(false);
      setGroupName("");
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }
  const tags = tagsText
    .split(",")
    .map((t) => t.trim())
    .filter(Boolean);
  const ownIcon = icons.find((i) => i.id === icon);
  const preview = {
    label: label || hostname || "new-host",
    hostname,
    username,
    tags,
    os: from?.os,
  };

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    const parsedPort = Number(port);
    if (!Number.isInteger(parsedPort) || parsedPort < 1 || parsedPort > 65535) {
      setError("Port must be a whole number between 1 and 65535.");
      return;
    }
    if (/\s/.test(hostname.trim())) {
      setError("Hostname cannot contain spaces.");
      return;
    }
    const env: Record<string, string> = {};
    for (const line of envText.split("\n")) {
      if (!line.trim()) continue;
      const [, name, value] = /^\s*([A-Za-z_]\w*)=(.*)$/.exec(line) ?? [];
      if (name === undefined || value === undefined) {
        setError(`Write each variable as NAME=value. This one can't be read: ${line.trim()}`);
        return;
      }
      env[name] = value;
    }
    setBusy(true);
    try {
      const saved = await onSave({
        id: host?.id,
        revision: host?.revision,
        label: label.trim() || hostname.trim(),
        hostname: hostname.trim(),
        port: parsedPort,
        username: username.trim() || null,
        groupId: groupId || null,
        tags,
        environment,
        credentialId: credentialId || null,
        notes: notes.trim() || null,
        jumpHosts,
        otherAddresses: otherText
          .split(/[\n,]/)
          .map((a) => a.trim())
          .filter(Boolean),
        uplink: uplink || null,
        uplinkPort: uplinkPort.trim() || null,
        osc52Clipboard,
        // Unless somebody chose, it goes on following the environment.
        confirmMultilinePaste: confirmPasteTouched ? confirmPaste : null,
        tmuxAutoAttach: tmux.trim() || null,
        startupCommand: startup.trim() || null,
        proxy: proxy.trim() || null,
        env,
        preferMosh,
        preferredTerminal: preferredTerminal || null,
        // An own image stays on this computer. The others go on showing the icon they had.
        icon: ownIcon ? (from?.icon ?? null) : icon,
      });
      const savedId = saved?.id || host?.id;
      if (savedId && onColorChange && color !== (host ? initialColor : null))
        onColorChange(savedId, color);
      const own = ownIcon?.id ?? null;
      if (savedId && own !== (host ? initialIcon : null)) onIconChange?.(savedId, own);
      onClose();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  async function doDelete() {
    if (!host || !onDelete) return;
    setBusy(true);
    try {
      await onDelete(host.id);
      onClose();
    } catch (err) {
      setError(errorText(err));
      setConfirmDelete(false);
    } finally {
      setBusy(false);
    }
  }

  return (
    <Sheet
      label={host ? "Edit host" : "Add host"}
      title={
        <span className="sheet-title-row">
          <ServerIcon host={{ ...preview, icon }} iconUrl={ownIcon?.url ?? null} size="md" />
          {host ? host.label : "New host"}
        </span>
      }
      subtitle={
        host
          ? "Changes are encrypted into your vault on save."
          : copyOf
            ? `A copy of ${copyOf.label}. Change what is different.`
            : "Add a server to your vault."
      }
      onClose={onClose}
      footer={
        <>
          {host && onDelete && (
            <button
              type="button"
              className="btn btn-ghost-danger"
              disabled={busy}
              onClick={() => setConfirmDelete(true)}
            >
              <Trash2 size={15} aria-hidden="true" /> Delete host
            </button>
          )}
          {host && onDuplicate && (
            <button type="button" className="btn btn-ghost" onClick={() => onDuplicate(host)}>
              <CopyPlus size={15} aria-hidden="true" /> Duplicate
            </button>
          )}
          <span className="spacer" />
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" form="host-form" className="btn btn-primary" disabled={busy}>
            Save host
          </button>
        </>
      }
    >
      {error && (
        <SaveError
          error={error}
          onLoadNewer={newer && onLoadNewer ? () => onLoadNewer(newer) : undefined}
        />
      )}
      <Form id="host-form" onSubmit={handleSubmit} className="form-stack">
        <fieldset className="form-section">
          <legend>Connection</legend>
          <div className="grid-3-1">
            <label className="field">
              <span>Hostname</span>
              <input
                value={hostname}
                onChange={(e) => setHostname(e.target.value)}
                placeholder="10.0.0.5 or server.example.com"
                spellCheck={false}
                autoCapitalize="off"
                required
                // biome-ignore lint/a11y/noAutofocus: first field of an explicitly opened editor
                autoFocus={!host}
                // In a copy the address is what differs.
                onFocus={copyOf && ((e) => e.target.value === copyOf.hostname && e.target.select())}
              />
            </label>
            <label className="field">
              <span>Port</span>
              <input
                type="number"
                inputMode="numeric"
                min={1}
                max={65535}
                value={port}
                onChange={(e) => setPort(e.target.value)}
                required
              />
            </label>
          </div>
          <label className="field">
            <span>Other addresses of the same server</span>
            <textarea
              className="mono"
              rows={2}
              value={otherText}
              onChange={(e) => setOtherText(e.target.value)}
              placeholder={"One per line, such as its VPN address"}
              spellCheck={false}
            />
          </label>
          <label className="field">
            <span>Username</span>
            <input
              value={username}
              onChange={(e) => setUsername(e.target.value)}
              placeholder={
                shared.username
                  ? `${shared.username}, from ${group?.label}`
                  : "defaults to your OpenSSH user"
              }
              spellCheck={false}
              autoCapitalize="off"
            />
          </label>
          <label className="field">
            <span>Label</span>
            <input
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              placeholder={hostname.trim() || "The hostname, if empty"}
            />
          </label>
        </fieldset>

        <fieldset className="form-section">
          <legend>Authentication</legend>
          <Select
            label="Credential"
            value={credentialId}
            onChange={setCredentialId}
            options={[
              {
                value: "",
                label: sharedCredential
                  ? `${sharedCredential.label}, from ${group?.label}`
                  : "System SSH agent",
              },
              ...credentials.map((c) => ({
                value: c.id,
                label: c.label,
                note: c.method.replace("_", " "),
              })),
            ]}
          />
          {!addingCred && (
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              onClick={() => setAddingCred(true)}
            >
              <Plus size={14} aria-hidden="true" /> New credential
            </button>
          )}
        </fieldset>
      </Form>

      {addingCred && (
        <div className="inline-panel">
          <h3>
            <KeyRound size={14} aria-hidden="true" /> New credential
          </h3>
          <CredentialForm
            onCreate={onCreateCredential}
            onCreated={(c) => {
              setCredentialId(c.id);
              setAddingCred(false);
            }}
            onCancel={() => setAddingCred(false)}
          />
        </div>
      )}

      <div className="form-stack">
        <fieldset className="form-section" form="host-form">
          <legend>Organize</legend>
          <div className="field">
            <span id="env-label">Environment</span>
            <EnvironmentPicker
              value={environment}
              existing={customEnvironments(allHosts)}
              onChange={(v) => {
                setEnvironment(v);
                if (!confirmPasteTouched) setConfirmPaste(isProtected(v));
              }}
            />
          </div>
          {onColorChange && (
            <div className="field">
              <span id="color-label">Colour</span>
              <div className="swatches" role="radiogroup" aria-labelledby="color-label">
                {[{ key: null, label: "No colour" }, ...HOST_COLORS].map((c) => (
                  // biome-ignore lint/a11y/useSemanticElements: swatch radios need button styling and keyboard parity
                  <button
                    key={c.key ?? "none"}
                    type="button"
                    role="radio"
                    aria-checked={color === c.key}
                    aria-label={c.label}
                    title={c.label}
                    className={`swatch${c.key ? "" : " swatch-none"}`}
                    data-color={c.key ?? undefined}
                    onClick={() => setColor(c.key)}
                  />
                ))}
              </div>
            </div>
          )}
          {onAddIcon && onDeleteIcon && (
            <IconPicker
              host={preview}
              icons={icons}
              value={icon}
              onChange={setIcon}
              onAdd={onAddIcon}
              onDelete={onDeleteIcon}
            />
          )}
          <div className="grid-2">
            {(groups.length > 0 || onCreateGroup) && (
              <Select
                label="Group"
                value={groupId}
                onChange={(id) => (id === NEW_GROUP ? setNamingGroup(true) : setGroupId(id))}
                options={[
                  { value: "", label: "No group" },
                  ...groups.map((g) => ({ value: g.id, label: g.label })),
                  ...(onCreateGroup ? [{ value: NEW_GROUP, label: "New group…" }] : []),
                ]}
              />
            )}
            <label className="field">
              <span>Tags (comma-separated)</span>
              <input
                value={tagsText}
                form="host-form"
                placeholder="ubuntu, postgres, eu-west"
                onChange={(e) => setTagsText(e.target.value)}
              />
            </label>
          </div>
          {namingGroup && (
            <div className="inline-panel">
              <label className="field">
                <span>Name of the new group</span>
                <input
                  value={groupName}
                  placeholder="Production"
                  // biome-ignore lint/a11y/noAutofocus: opened by choosing "New group"
                  autoFocus
                  onChange={(e) => setGroupName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key !== "Enter") return;
                    e.preventDefault();
                    void createGroup();
                  }}
                />
              </label>
              <div className="row-end">
                <button type="button" className="btn" onClick={() => setNamingGroup(false)}>
                  Cancel
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={busy || !groupName.trim()}
                  onClick={() => void createGroup()}
                >
                  Create group
                </button>
              </div>
            </div>
          )}
          <p className="muted small">
            Tags like ubuntu, postgres, k8s or aws pick the automatic icon.
          </p>
        </fieldset>

        <fieldset className="form-section">
          <legend>Place in the network</legend>
          <PlaceFields
            id={host?.id}
            hosts={allHosts}
            uplink={uplink}
            port={uplinkPort}
            onUplink={setUplink}
            onPort={setUplinkPort}
            form="host-form"
          />
          <p className="muted small">
            Only for the drawing in Hosts, Network. How Acorn connects is set below.
          </p>
        </fieldset>

        <fieldset className="form-section">
          <legend>Routing &amp; terminal</legend>
          <WayEditor hops={jumpHosts} hosts={allHosts} self={host?.id} onChange={setJumpHosts} />
          {jumpHosts.length === 0 && !!shared.jumpHosts?.length && (
            <p className="muted small">
              {`Connects through ${shared.jumpHosts.map((id) => allHosts.find((h) => h.id === id)?.label ?? "a deleted host").join(", ")}, from ${group?.label}. Add a jump host to choose another way.`}
            </p>
          )}
          <Select
            label="Preferred terminal"
            value={preferredTerminal}
            onChange={setPreferredTerminal}
            options={terminalOptions}
          />
          <label className="field">
            <span>Keep programs running in tmux</span>
            <input
              value={tmux}
              form="host-form"
              placeholder="Session name, for example main"
              pattern="[A-Za-z0-9_][A-Za-z0-9_\-]*"
              maxLength={64}
              spellCheck={false}
              onChange={(e) => setTmux(e.target.value)}
            />
          </label>
          <p className="muted small">
            Opens this tmux session on connect, so a dropped connection picks up where it was. Needs
            tmux on the server.
          </p>
          <label className="field">
            <span>Run after connecting</span>
            <input
              className="mono"
              value={startup}
              form="host-form"
              placeholder="cd /srv/app && ls"
              maxLength={1024}
              spellCheck={false}
              disabled={tmux.trim() !== ""}
              onChange={(e) => setStartup(e.target.value)}
            />
          </label>
          {tmux.trim() !== "" && startup.trim() !== "" && (
            <p className="muted small">
              Not used with tmux: it would be typed into what runs there.
            </p>
          )}
          <label className="field">
            <span>Proxy</span>
            <input
              className="mono"
              value={proxy}
              form="host-form"
              placeholder="socks5://127.0.0.1:1080"
              spellCheck={false}
              onChange={(e) => setProxy(e.target.value)}
            />
          </label>
          <p className="muted small">
            SOCKS5 or HTTP, for example Tor or a company proxy. With a jump host, it is used to
            reach the jump host.
          </p>
          <label className="field">
            <span>Environment variables</span>
            <textarea
              className="mono"
              value={envText}
              form="host-form"
              rows={Math.min(6, Math.max(2, envText.split("\n").length))}
              placeholder={"LANG=en_US.UTF-8\nLC_PROJECT=shop"}
              spellCheck={false}
              onChange={(e) => setEnvText(e.target.value)}
            />
          </label>
          <p className="muted small">
            One per line. Servers accept only the names they allow, often just LANG and LC_*.
          </p>
          <label className="check">
            <input
              type="checkbox"
              form="host-form"
              checked={preferMosh}
              onChange={(e) => setPreferMosh(e.target.checked)}
            />
            <span>
              Use Mosh{" "}
              <span className="muted">
                (survives sleep and network changes. Needs mosh-server and UDP ports 60000–61000;
                without them, SSH is used)
              </span>
            </span>
          </label>
        </fieldset>

        <fieldset className="form-section">
          <legend>
            <ShieldCheck size={13} aria-hidden="true" /> Safety
          </legend>
          <label className="check">
            <input
              type="checkbox"
              form="host-form"
              checked={confirmPaste}
              onChange={(e) => {
                setConfirmPaste(e.target.checked);
                setConfirmPasteTouched(true);
              }}
            />
            <span>
              Confirm multi-line paste <span className="muted">(on by default for production)</span>
            </span>
          </label>
          <label className="check">
            <input
              type="checkbox"
              form="host-form"
              checked={osc52Clipboard}
              onChange={(e) => setOsc52Clipboard(e.target.checked)}
            />
            <span>
              Allow OSC 52 clipboard writes{" "}
              <span className="muted">(lets remote programs set your clipboard)</span>
            </span>
          </label>
        </fieldset>

        <label className="field">
          <span>Notes</span>
          <textarea
            rows={3}
            value={notes}
            form="host-form"
            onChange={(e) => setNotes(e.target.value)}
          />
        </label>
      </div>

      {confirmDelete && host && (
        <ConfirmDialog
          title={`Delete ${host.label}?`}
          body="The host is removed from your vault. Credentials and known host keys are kept."
          confirmLabel="Delete"
          busy={busy}
          onConfirm={() => void doDelete()}
          onCancel={() => setConfirmDelete(false)}
        />
      )}
    </Sheet>
  );
}
