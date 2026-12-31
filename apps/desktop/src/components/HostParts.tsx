// What belongs to one server, for the panel beside the list and for the server's own page.
import { ChevronRight, Play, Square } from "lucide-react";
import type { ReactNode } from "react";
import { useLayoutEffect, useRef } from "react";
import { landTile } from "../lib/motion";
import { parseTunnelSummary } from "../lib/tunnel";
import { type TunnelOptions, useTunnels } from "../lib/useTunnels";
import { jumpsOf } from "../lib/ways";
import type { CredentialSummary, HostSummary, SnippetSummary } from "../types";
import { Route } from "./Route";
import { ServerIcon } from "./ServerIcon";
import { ACTIVITY_LABEL, sessionLabel } from "./Shell";
import type { SessionActivity, SessionTabState } from "./TerminalTab";
import { Facts, IconButton, Spinner } from "./ui";

export interface HostLinks {
  tabs: readonly SessionTabState[];
  activity: ReadonlyMap<string, SessionActivity>;
  onSession: (id: string) => void;
  tunnels: TunnelOptions;
  snippets: readonly SnippetSummary[];
  onSnippets: (host: HostSummary) => void;
  onSnippet: (host: HostSummary, snippet: SnippetSummary) => void;
}

const SNIPPETS_SHOWN = 5;

export function HostRoute({
  host,
  hosts,
  open,
  busy,
  onSelect,
}: {
  host: HostSummary;
  hosts: readonly HostSummary[];
  open: boolean;
  busy: boolean;
  onSelect: (h: HostSummary) => void;
}) {
  const byId = new Map(hosts.map((h) => [h.id, h]));
  const via = jumpsOf(host, byId).map((id) => {
    const h = byId.get(id);
    return h ? { label: h.label, host: h, onOpen: () => onSelect(h) } : { label: "Deleted host" };
  });
  const tile = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    landTile(tile.current, host.id, ".host-section");
  }, [host.id]);
  const state = open ? "open" : busy ? "live" : "idle";
  return (
    <Route
      stops={[...via, { label: host.label, host }]}
      state={state}
      tile={tile}
      label={`Way to ${host.label}, ${open ? "connected" : busy ? "connecting" : "not connected"}`}
    />
  );
}

/** Sessions, tunnels, snippets and the servers behind this one. Leaves out what there isn't. */
export function HostWork({
  host,
  hosts,
  links,
  onSelect,
}: {
  host: HostSummary;
  hosts: readonly HostSummary[];
  links: HostLinks;
  onSelect: (h: HostSummary) => void;
}) {
  const { tunnels, runOf, busyId, start, stop } = useTunnels(links.tunnels);
  const sessions = links.tabs.filter((t) => t.hostId === host.id);
  const connected = sessions.some((t) => !t.disconnectedReason);
  const mine = tunnels.filter((t) => t.hostId === host.id);
  const fitting = links.snippets.filter((s) => s.tags.some((t) => host.tags.includes(t)));
  const others = links.snippets.length - fitting.length;
  const behind = hosts.filter((h) => h.jumpHosts?.includes(host.id));
  return (
    <>
      {sessions.length > 0 && (
        <Part title="Sessions">
          {sessions.map((t, i) => {
            const act = links.activity.get(t.id) ?? "connected";
            return (
              <li key={t.id}>
                <button type="button" className="part-row" onClick={() => links.onSession(t.id)}>
                  <span className={`led led-${act}`} aria-hidden="true" />
                  <span className="part-name">{sessionLabel(t, i, sessions)}</span>
                  <span className="part-note">{ACTIVITY_LABEL[act]}</span>
                </button>
              </li>
            );
          })}
        </Part>
      )}
      {mine.length > 0 && (
        <Part title="Tunnels">
          {mine.map((t) => {
            const run = runOf(t);
            const { bind, target } = parseTunnelSummary(t.summary);
            return (
              <li key={t.id} className="part-row">
                <span className={`led led-${run ? "connected" : "closed"}`} aria-hidden="true" />
                <span className="part-name">
                  {t.label}
                  <code>
                    {run?.boundAddr ?? bind}
                    {target && ` → ${target}`}
                  </code>
                </span>
                <IconButton
                  label={`${run ? "Stop" : connected ? "Start" : "Connect and start"} ${t.label}`}
                  disabled={busyId === t.id}
                  onClick={() => void (run ? stop(t) : start(t))}
                >
                  {busyId === t.id ? (
                    <Spinner size={13} />
                  ) : run ? (
                    <Square size={12} fill="currentColor" />
                  ) : (
                    <Play size={14} />
                  )}
                </IconButton>
              </li>
            );
          })}
        </Part>
      )}
      {links.snippets.length > 0 && (
        <Part
          title="Snippets"
          note={connected || fitting.length === 0 ? undefined : "Connect to run one here"}
        >
          {fitting.slice(0, SNIPPETS_SHOWN).map((s) => (
            <li key={s.id}>
              <button
                type="button"
                className="part-row"
                disabled={!connected}
                onClick={() => links.onSnippet(host, s)}
              >
                <span className="part-name">
                  {s.label}
                  <code>{s.command}</code>
                </span>
              </button>
            </li>
          ))}
          {others > 0 && (
            <li>
              <button type="button" className="part-row" onClick={() => links.onSnippets(host)}>
                <span className="part-name muted">
                  {fitting.length === 0 ? "All" : `${others} more`} snippets
                </span>
                <ChevronRight size={15} aria-hidden="true" />
              </button>
            </li>
          )}
        </Part>
      )}
      {behind.length > 0 && (
        <Part title="Reached through this server">
          {behind.map((h) => (
            <li key={h.id}>
              <button type="button" className="part-row" onClick={() => onSelect(h)}>
                <ServerIcon host={h} size="sm" />
                <span className="part-name">{h.label}</span>
              </button>
            </li>
          ))}
        </Part>
      )}
    </>
  );
}

export function HostFacts({
  host,
  uplink,
  credentials,
  last,
}: {
  host: HostSummary;
  /** The device it is plugged into. */
  uplink?: HostSummary;
  credentials: readonly CredentialSummary[];
  last: string;
}) {
  return (
    <Facts
      items={[
        ["Last connected", last],
        [
          "Signs in with",
          host.credentialId
            ? (credentials.find((c) => c.id === host.credentialId)?.label ?? "A deleted credential")
            : "System SSH agent",
        ],
        uplink !== undefined && [
          "Plugged into",
          host.uplinkPort ? `${uplink.label}, port ${host.uplinkPort}` : uplink.label,
        ],
        Boolean(host.tmuxAutoAttach) && ["Opens tmux session", host.tmuxAutoAttach],
        host.preferMosh && ["Connection", "Mosh"],
        host.tags.length > 0 && ["Tags", host.tags.join(", ")],
      ]}
    />
  );
}

function Part({ title, note, children }: { title: string; note?: string; children: ReactNode }) {
  return (
    <section className="part">
      <h3>
        {title} {note && <span>{note}</span>}
      </h3>
      <ul>{children}</ul>
    </section>
  );
}
