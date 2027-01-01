import { ArrowLeftRight } from "lucide-react";
import { useState } from "react";
import type { BackendClient } from "../api/client";
import type { HostSummary, Neighbour } from "../types";
import { Select } from "./Select";
import { errorText, IconButton, Modal, Spinner } from "./ui";

export interface AskableSession {
  id: string;
  host: HostSummary;
}

interface Props {
  client: BackendClient;
  sessions: readonly AskableSession[];
  hosts: readonly HostSummary[];
  onPlace: (host: HostSummary, uplink: string | null, port: string | null) => Promise<void>;
  /** Open the form for a new host with this address. */
  onAdd: (address: string) => void;
  onClose: () => void;
}

/** Ask a connected server what it is plugged into, and take over what is right. */
export function NeighboursDialog({ client, sessions, hosts, onPlace, onAdd, onClose }: Props) {
  const [sessionId, setSessionId] = useState(sessions[0]?.id ?? "");
  const [found, setFound] = useState<Neighbour[] | null>(null);
  const [turned, setTurned] = useState<ReadonlySet<number>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const asked = sessions.find((s) => s.id === sessionId)?.host;
  // As it is now: placing it gave it a new revision.
  const me = hosts.find((h) => h.id === asked?.id);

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
  const ask = () =>
    run(async () => {
      setFound(null);
      setTurned(new Set());
      setFound((await client.neighbours?.(sessionId)) ?? []);
    });

  return (
    <Modal
      title="Ask what a server is plugged into"
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Close
          </button>
          <button
            type="button"
            className={`btn${found ? "" : " btn-primary"}`}
            disabled={busy || !sessionId}
            onClick={() => void ask()}
          >
            {busy && <Spinner />} {found ? "Ask again" : "Ask"}
          </button>
        </>
      }
    >
      <div className="form-stack">
        <p className="muted small">
          Switches and routers introduce themselves over LLDP. Acorn asks <code>lldpd</code> on the
          server for what it heard, and changes nothing there. Anybody on the same cable can claim a
          name, so check before you save.
        </p>
        <Select
          label="Connected server"
          value={sessionId}
          onChange={(id) => {
            setSessionId(id);
            setFound(null);
            setError(null);
          }}
          options={sessions.map((s) => ({
            value: s.id,
            label: s.host.label,
            note: s.host.hostname,
          }))}
        />
        {found?.length === 0 && (
          <p role="status">
            It heard nobody. A switch without management doesn't introduce itself, and a virtual
            machine usually hears only its host.
          </p>
        )}
        {found && found.length > 0 && me && (
          <ul className="device-list" aria-label="Neighbours">
            {found.map((n, i) => {
              const other = hosts.find((h) => h.id === n.hostId);
              // A switch passes on for others, so usually the server hangs on it.
              const meIntoIt = n.forwards !== turned.has(i);
              const [device, into, port] = meIntoIt
                ? [me, other, n.port]
                : [other, me, n.interface || null];
              const saved =
                device && into && device.uplink === into.id && (device.uplinkPort ?? null) === port;
              return (
                <li key={i} className="neighbour">
                  <span>
                    {n.name}{" "}
                    <span className="muted small">
                      {[
                        n.addresses[0],
                        n.port && `port ${n.port}`,
                        n.interface && `on ${n.interface}`,
                      ]
                        .filter(Boolean)
                        .join(", ")}
                    </span>
                  </span>
                  {device && into && other?.id !== me.id ? (
                    <span className="row">
                      <IconButton
                        label={`Turn around: ${into.label} into ${device.label}`}
                        disabled={busy}
                        onClick={() =>
                          setTurned((t) => {
                            const next = new Set(t);
                            if (!next.delete(i)) next.add(i);
                            return next;
                          })
                        }
                      >
                        <ArrowLeftRight size={14} />
                      </IconButton>
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={busy || saved}
                        onClick={() => void run(() => onPlace(device, into.id, port))}
                      >
                        {saved
                          ? `${device.label} is plugged into ${into.label}`
                          : `Plug ${device.label} into ${into.label}`}
                      </button>
                    </span>
                  ) : (
                    !other && (
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => onAdd(n.addresses[0] ?? n.name)}
                      >
                        Add {n.name}
                      </button>
                    )
                  )}
                </li>
              );
            })}
          </ul>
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
