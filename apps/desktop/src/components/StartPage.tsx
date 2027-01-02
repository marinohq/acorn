import { Server } from "lucide-react";
import { envName } from "../lib/environment";
import { shortcutLabel } from "../lib/shortcuts";
import type { HostSummary } from "../types";
import { EnvPill } from "./EnvironmentPicker";
import { Mascot } from "./Logo";
import { ServerIcon } from "./ServerIcon";

/** Up to six hosts: the ones used last, then the rest by name. */
export function recentFirst(
  hosts: readonly HostSummary[],
  recentIds: readonly string[],
): HostSummary[] {
  const rank = (h: HostSummary) => {
    const i = recentIds.indexOf(h.id);
    return i < 0 ? recentIds.length : i;
  };
  return [...hosts].sort((a, b) => rank(a) - rank(b) || a.label.localeCompare(b.label)).slice(0, 6);
}

/** What Terminals shows with no session: the hosts you'd most likely open. */
export function StartPage({
  hosts,
  onConnect,
  onBrowse,
  onAdd,
  onQuickConnect,
  title = "Open a terminal",
  body,
}: {
  hosts: HostSummary[];
  onConnect: (h: HostSummary) => void;
  onBrowse: () => void;
  onAdd: () => void;
  onQuickConnect?: () => void;
  title?: string;
  body?: string;
}) {
  return (
    <div className="start">
      {hosts.length === 0 && (
        <div className="first-way" aria-hidden="true">
          <span className="first-way-server">
            <Server size={26} />
          </span>
          <span className="first-way-line" />
          <Mascot />
        </div>
      )}
      <h2>{hosts.length > 0 ? title : "No hosts yet"}</h2>
      {hosts.length === 0 ? (
        <p className="muted">Add a server once. After that, one click here connects to it.</p>
      ) : (
        body && <p className="muted">{body}</p>
      )}
      {hosts.length > 0 && (
        <ul className="start-hosts">
          {hosts.map((h) => (
            <li key={h.id}>
              <button
                type="button"
                aria-label={`Connect to ${h.label}`}
                onClick={() => onConnect(h)}
              >
                <ServerIcon host={h} size="sm" />
                <strong>{h.label}</strong>
                <span className="host-addr">{h.hostname}</span>
                <span className="spacer" />
                {envName(h.environment) && <EnvPill env={h.environment} />}
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="empty-actions">
        {hosts.length > 0 ? (
          <button type="button" className="btn" onClick={onBrowse}>
            All hosts
          </button>
        ) : (
          <button type="button" className="btn btn-primary" onClick={onAdd}>
            Add a host
          </button>
        )}
        {onQuickConnect && (
          <button type="button" className="btn" onClick={onQuickConnect}>
            Connect to an address ({shortcutLabel("palette")})
          </button>
        )}
      </div>
    </div>
  );
}
