import { Copy, Laptop, Play, Plus, Square, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import { search } from "../lib/search";
import { type ParsedTunnel, parseTunnelSummary, sshOption } from "../lib/tunnel";
import { type TunnelOptions, useTunnels } from "../lib/useTunnels";
import type { ActiveTunnel, HostSummary, TunnelInput, TunnelSummary } from "../types";
import { Form } from "./Form";
import { Select } from "./Select";
import { ServerIcon } from "./ServerIcon";
import type { Notify } from "./Toasts";
import {
  ConfirmDialog,
  DetailPane,
  EmptyState,
  errorText,
  Facts,
  Found,
  formatBytes,
  IconButton,
  NotRead,
  PickRow,
  SEARCH_FROM,
  SearchField,
  Segmented,
  Sheet,
  Spinner,
  ViewHeader,
} from "./ui";

type Mode = TunnelInput["mode"];

interface Props extends TunnelOptions {
  hosts: HostSummary[];
  /** A tunnel needs a host to go through. */
  onAddHost: () => void;
}

export function TunnelsView({
  client,
  hosts,
  sessionForHost,
  connectForTunnel,
  onAddHost,
  notify,
}: Props) {
  const { tunnels, loaded, failed, runOf, busyId, load, start, stop } = useTunnels({
    client,
    hosts,
    sessionForHost,
    connectForTunnel,
    notify,
  });
  const [creating, setCreating] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [deleting, setDeleting] = useState<TunnelSummary | null>(null);

  const hostById = new Map(hosts.map((h) => [h.id, h]));

  const noteOf = (t: TunnelSummary) =>
    `${KIND[parseTunnelSummary(t.summary).mode]}, through ${hostById.get(t.hostId)?.label ?? "a deleted host"}`;
  const found = search(tunnels, query, (t) => [t.label, noteOf(t), t.summary]);
  const current = tunnels.find((t) => t.id === selectedId) ?? tunnels[0];
  const supported = Boolean(client.listTunnels && client.saveTunnel);

  return (
    <div className="view with-detail">
      <div className="view-main">
        <ViewHeader
          title="Port forwarding"
          subtitle="Reach a service on a server as if it ran here, or the other way around."
          actions={
            supported && (
              <button
                type="button"
                className="btn btn-primary"
                disabled={hosts.length === 0}
                title={hosts.length === 0 ? "Add a host first" : undefined}
                onClick={() => setCreating(true)}
              >
                <Plus size={15} aria-hidden="true" /> New tunnel
              </button>
            )
          }
        >
          {tunnels.length >= SEARCH_FROM && (
            <div className="hosts-toolbar">
              <SearchField
                label="Search tunnels"
                placeholder="Find a tunnel, port or host"
                value={query}
                onChange={setQuery}
              />
            </div>
          )}
        </ViewHeader>
        <div className="view-body">
          {!supported ? (
            <EmptyState title="Tunnels unavailable" body="This backend does not support tunnels." />
          ) : (failed !== null || !loaded) && tunnels.length === 0 ? (
            <NotRead what="tunnels" error={failed} onRetry={() => void load()} />
          ) : tunnels.length === 0 ? (
            <EmptyState
              title="No tunnels yet"
              body="Reach a database behind a bastion, expose a local port to a server, or browse through a SOCKS proxy."
              actions={
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => (hosts.length > 0 ? setCreating(true) : onAddHost())}
                >
                  <Plus size={15} aria-hidden="true" />{" "}
                  {hosts.length > 0 ? "New tunnel" : "Add a host first"}
                </button>
              }
            />
          ) : (
            <ul className="pick-list" aria-label="Tunnels">
              {found.length === 0 && <li className="muted">No tunnel matches.</li>}
              {found.map((t) => {
                const live = Boolean(runOf(t));
                return (
                  <PickRow
                    key={t.id}
                    selected={t.id === current?.id}
                    onSelect={() => setSelectedId(t.id)}
                    title={<Found text={t.label} query={query} />}
                    note={noteOf(t)}
                    aside={
                      <span className={`pick-state${live ? " is-live" : ""}`}>
                        {live && <span className="status-dot is-live" aria-hidden="true" />}
                        {live ? "Running" : "Stopped"}
                      </span>
                    }
                  />
                );
              })}
            </ul>
          )}
        </div>
      </div>

      {supported && current && (
        <TunnelDetail
          tunnel={current}
          host={hostById.get(current.hostId)}
          run={runOf(current)}
          busy={busyId === current.id}
          connected={sessionForHost(current.hostId) !== null}
          onStart={() => void start(current)}
          onStop={() => void stop(current)}
          onDelete={client.deleteTunnel ? () => setDeleting(current) : undefined}
          notify={notify}
        />
      )}

      {creating && (
        <TunnelEditor
          hosts={hosts}
          onClose={() => setCreating(false)}
          onSave={async (input) => {
            await client.saveTunnel?.(input);
            setCreating(false);
            notify("Tunnel saved", "success");
            await load();
          }}
        />
      )}
      {deleting && (
        <ConfirmDialog
          title={`Delete ${deleting.label}?`}
          body="The tunnel definition is removed from your vault."
          confirmLabel="Delete"
          onCancel={() => setDeleting(null)}
          onConfirm={async () => {
            try {
              await client.deleteTunnel?.(deleting.id);
            } catch (err) {
              notify(errorText(err), "error");
            }
            setDeleting(null);
            await load();
          }}
        />
      )}
    </div>
  );
}

const KIND: Record<Mode, string> = {
  local: "Server to here",
  remote: "Here to server",
  dynamic: "SOCKS proxy",
};

function TunnelDetail({
  tunnel,
  host,
  run,
  busy,
  connected,
  onStart,
  onStop,
  onDelete,
  notify,
}: {
  tunnel: TunnelSummary;
  host: HostSummary | undefined;
  run: ActiveTunnel | undefined;
  busy: boolean;
  connected: boolean;
  onStart: () => void;
  onStop: () => void;
  onDelete?: () => void;
  notify: Notify;
}) {
  const p = parseTunnelSummary(tunnel.summary);
  const address = run?.boundAddr ?? p.bind;
  return (
    <DetailPane
      label={tunnel.label}
      title={tunnel.label}
      subtitle={USE[p.mode]}
      actions={
        <>
          <button type="button" className="btn" disabled={busy} onClick={run ? onStop : onStart}>
            {busy ? (
              <Spinner />
            ) : run ? (
              <Square size={13} aria-hidden="true" />
            ) : (
              <Play size={13} aria-hidden="true" />
            )}{" "}
            {run ? "Stop" : connected ? "Start" : "Connect and start"}
          </button>
          <span className="spacer" />
          {onDelete && (
            <IconButton
              label={run ? "Stop the tunnel to delete it" : `Delete ${tunnel.label}`}
              disabled={Boolean(run)}
              onClick={onDelete}
            >
              <Trash2 size={15} />
            </IconButton>
          )}
        </>
      }
    >
      <TunnelFlow parsed={p} host={host} live={Boolean(run)} />
      <Facts
        items={[
          [
            p.mode === "remote" ? "Listens on the server" : "Address to use",
            <span key="a" className="fact-copy">
              <code>{address}</code>
              <IconButton
                label="Copy address"
                onClick={() => {
                  void navigator.clipboard?.writeText(address);
                  notify("Copied address", "success");
                }}
              >
                <Copy size={14} />
              </IconButton>
            </span>,
          ],
          run && ["Connections", `${run.activeConnections} open, ${run.totalConnections} so far`],
          run && ["Sent", formatBytes(run.bytesTx)],
          run && ["Received", formatBytes(run.bytesRx)],
          ["OpenSSH option", <code key="t">{sshOption(p)}</code>],
        ]}
      />
    </DetailPane>
  );
}

const USE: Record<Mode, string> = {
  local: "Point a program on this computer at the address below to reach the server's side.",
  remote: "Programs on the server can use the address below to reach this computer.",
  dynamic: "Set the address below as a SOCKS5 proxy to browse through the server.",
};

/** Ports people forward most, so they needn't be looked up. */
const COMMON: Array<[string, string]> = [
  ["PostgreSQL", "5432"],
  ["MySQL", "3306"],
  ["Redis", "6379"],
  ["Grafana", "3000"],
  ["Web app", "8080"],
  ["Proxmox", "8006"],
];

function TunnelFlow({
  parsed,
  host,
  live,
}: {
  parsed: ParsedTunnel;
  host: HostSummary | undefined;
  live: boolean;
}) {
  const hostNode = (
    <div className="flow-node flow-host">
      {host ? <ServerIcon host={host} size="sm" /> : null}
      <span className="flow-label">{host?.label ?? "unknown host"}</span>
      <span className="flow-sub mono">SSH</span>
    </div>
  );
  const local = (addr: string, sub: string) => (
    <div className="flow-node">
      <Laptop size={14} aria-hidden="true" />
      <span className="flow-label mono">{addr}</span>
      <span className="flow-sub">{sub}</span>
    </div>
  );
  const remote = (addr: string, sub: string) => (
    <div className="flow-node">
      <span className="flow-label mono">{addr}</span>
      <span className="flow-sub">{sub}</span>
    </div>
  );
  const arrow = (
    <span className={`flow-link${live ? " is-live" : ""}`} aria-hidden="true">
      <svg
        className="flow-svg"
        viewBox="0 0 44 14"
        width="44"
        height="14"
        fill="none"
        aria-hidden="true"
      >
        <line
          className="flow-track"
          x1="2"
          y1="7"
          x2="38"
          y2="7"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
        />
        <path
          d="M34 3.5L39.5 7L34 10.5"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
    </span>
  );
  return (
    <div className="flow">
      {parsed.mode === "local" && (
        <>
          {local(parsed.bind, "this computer")}
          {arrow}
          {hostNode}
          {arrow}
          {remote(parsed.target ?? "?", "target")}
        </>
      )}
      {parsed.mode === "remote" && (
        <>
          {remote(parsed.bind, "listens on server")}
          {arrow}
          {hostNode}
          {arrow}
          {local(parsed.target ?? "?", "reached from here")}
        </>
      )}
      {parsed.mode === "dynamic" && (
        <>
          {local(parsed.bind, "SOCKS5 proxy")}
          {arrow}
          {hostNode}
          {arrow}
          {remote("*", "any destination")}
        </>
      )}
    </div>
  );
}

function TunnelEditor({
  hosts,
  onClose,
  onSave,
}: {
  hosts: HostSummary[];
  onClose: () => void;
  onSave: (input: TunnelInput) => Promise<void>;
}) {
  const [label, setLabel] = useState("");
  const [hostId, setHostId] = useState(hosts[0]?.id ?? "");
  const [mode, setMode] = useState<Mode>("local");
  const [bindHost, setBindHost] = useState("127.0.0.1");
  const [bindPort, setBindPort] = useState("5432");
  const [targetHost, setTargetHost] = useState("127.0.0.1");
  const [targetPort, setTargetPort] = useState("5432");
  const [autoStart, setAutoStart] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const portOk = (p: string) => /^\d+$/.test(p) && Number(p) >= 1 && Number(p) <= 65535;
  const preview: ParsedTunnel = {
    mode,
    bind: `${bindHost}:${bindPort}`,
    target: mode === "dynamic" ? null : `${targetHost}:${targetPort}`,
  };

  async function submit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    if (!portOk(bindPort) || (mode !== "dynamic" && !portOk(targetPort))) {
      setError("Ports must be between 1 and 65535.");
      return;
    }
    setBusy(true);
    try {
      await onSave({
        label: label.trim(),
        hostId,
        mode,
        bindHost: bindHost.trim(),
        bindPort: Number(bindPort),
        targetHost: mode === "dynamic" ? undefined : targetHost.trim(),
        targetPort: mode === "dynamic" ? undefined : Number(targetPort),
        autoStart,
      });
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  const exposed = !["127.0.0.1", "localhost", "::1"].includes(bindHost.trim());

  return (
    <Sheet
      label="New tunnel"
      title="New tunnel"
      onClose={onClose}
      footer={
        <>
          <span className="spacer" />
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" form="tunnel-form" className="btn btn-primary" disabled={busy}>
            Save tunnel
          </button>
        </>
      }
    >
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
      <Form id="tunnel-form" className="form-stack" onSubmit={submit}>
        <Segmented<Mode>
          label="Tunnel type"
          value={mode}
          onChange={setMode}
          options={[
            { value: "local", label: "Server to here", title: "ssh -L" },
            { value: "remote", label: "Here to server", title: "ssh -R" },
            { value: "dynamic", label: "SOCKS proxy", title: "ssh -D" },
          ]}
        />
        <TunnelFlow parsed={preview} host={hosts.find((h) => h.id === hostId)} live={false} />
        {mode !== "dynamic" && (
          <fieldset className="quick-picks">
            <legend className="small muted">Fill in the port for</legend>
            {COMMON.map(([name, port]) => (
              <button
                key={name}
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  setBindPort(port);
                  setTargetPort(port);
                  if (!label.trim() || COMMON.some(([n]) => n === label)) setLabel(name);
                }}
              >
                {name}
              </button>
            ))}
          </fieldset>
        )}
        <label className="field">
          <span>Tunnel label</span>
          <input
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            placeholder="Prod Postgres"
            required
            // biome-ignore lint/a11y/noAutofocus: explicitly opened editor
            autoFocus
          />
        </label>
        <Select
          label="Through host"
          value={hostId}
          onChange={setHostId}
          options={hosts.map((h) => ({ value: h.id, label: h.label, note: h.hostname }))}
        />
        <div className="grid-3-1">
          <label className="field">
            <span>{mode === "remote" ? "Address on the server" : "Address here"}</span>
            <input
              value={bindHost}
              spellCheck={false}
              onChange={(e) => setBindHost(e.target.value)}
            />
          </label>
          <label className="field">
            <span>{mode === "remote" ? "Port on the server" : "Port here"}</span>
            <input
              inputMode="numeric"
              value={bindPort}
              onChange={(e) => setBindPort(e.target.value)}
            />
          </label>
        </div>
        {exposed && mode !== "remote" && (
          <p className="alert alert-warn small">
            Binding to {bindHost || "this address"} lets other machines on your network use this
            tunnel.
          </p>
        )}
        {mode !== "dynamic" && (
          <div className="grid-3-1">
            <label className="field">
              <span>
                {mode === "remote"
                  ? "Goes to (seen from this computer)"
                  : "Goes to (seen from the server)"}
              </span>
              <input
                value={targetHost}
                spellCheck={false}
                onChange={(e) => setTargetHost(e.target.value)}
              />
            </label>
            <label className="field">
              <span>Its port</span>
              <input
                inputMode="numeric"
                value={targetPort}
                onChange={(e) => setTargetPort(e.target.value)}
              />
            </label>
          </div>
        )}
        <label className="check">
          <input
            type="checkbox"
            checked={autoStart}
            onChange={(e) => setAutoStart(e.target.checked)}
          />
          <span>Start when the host connects</span>
        </label>
      </Form>
    </Sheet>
  );
}
