import { Plus } from "lucide-react";
import { envAttributes } from "../lib/environment";
import { fullName } from "../lib/sessions";
import { type Commands, useSituations } from "../lib/standing";
import type { HostSummary } from "../types";
import { EnvPill } from "./EnvironmentPicker";
import { Mascot } from "./Logo";
import { ServerIcon } from "./ServerIcon";
import { recentFirst } from "./StartPage";
import type { SessionActivity, SessionTabState } from "./TerminalTab";

/** With this many lines it still fits a small window without scrolling. */
const LINES = 6;

const greeting = (hour: number) =>
  hour < 5
    ? "Good night"
    : hour < 12
      ? "Good morning"
      : hour < 18
        ? "Good afternoon"
        : "Good evening";

/** The start page of Den and Watch: what is going on, and the servers used last. */
export function Home({
  hosts,
  tabs,
  activity,
  commands,
  recentIds,
  lastConnected,
  onSession,
  onOpen,
  onBrowse,
  onAdd,
  now = new Date(),
}: {
  hosts: readonly HostSummary[];
  tabs: readonly SessionTabState[];
  activity: ReadonlyMap<string, SessionActivity>;
  commands: Commands;
  recentIds: readonly string[];
  lastConnected: (h: HostSummary) => string;
  onSession: (id: string) => void;
  onOpen: (h: HostSummary) => void;
  onBrowse: () => void;
  onAdd: () => void;
  now?: Date;
}) {
  const { groups, on } = useSituations(tabs, activity, commands);
  const sessions = groups.flatMap((g) => g.sessions);
  const needs = sessions.filter((s) => s.is === "needs").length;
  const open = new Set(tabs.map((t) => t.hostId));
  const used = new Set(recentIds);
  // Nothing to pick up yet: then it is simply a list of servers.
  const fresh = tabs.length === 0 && !hosts.some((h) => used.has(h.id));
  const recent = recentFirst(
    hosts.filter((h) => !open.has(h.id) && (fresh || used.has(h.id))),
    recentIds,
  ).slice(0, Math.max(0, LINES - sessions.length));
  const host = (id?: string) => hosts.find((h) => h.id === id);
  return (
    <div className="home">
      <p className="home-cap">{greeting(now.getHours())}</p>
      <div className="home-room">
        <Mascot />
        <div className="home-list">
          <h1>
            {needs > 0
              ? `${needs} ${needs === 1 ? "session needs" : "sessions need"} you`
              : fresh
                ? "Your servers"
                : "Pick up where you were"}
          </h1>
          <ul {...on}>
            {sessions.map(({ tab, is, text }) => {
              const h = host(tab.hostId);
              return (
                <li key={tab.id} {...envAttributes(h?.environment ?? tab.environment)}>
                  <button
                    type="button"
                    className="home-card"
                    data-is={is}
                    onClick={() => onSession(tab.id)}
                  >
                    {h && <ServerIcon host={h} size="sm" />}
                    <strong>{fullName(tab, tabs)}</strong>
                    {h && <EnvPill env={h.environment} />}
                    <span className="home-note">{text}</span>
                  </button>
                </li>
              );
            })}
            {recent.map((h) => (
              <li key={h.id} {...envAttributes(h.environment)}>
                <button
                  type="button"
                  className="home-card"
                  aria-label={`Connect to ${h.label}`}
                  onClick={() => onOpen(h)}
                >
                  <ServerIcon host={h} size="sm" />
                  <strong>{h.label}</strong>
                  <EnvPill env={h.environment} />
                  <span className="home-note">{lastConnected(h)}</span>
                </button>
              </li>
            ))}
          </ul>
          <div className="home-acts">
            <button type="button" className="btn" onClick={onBrowse}>
              All servers
            </button>
            <button type="button" className="btn" onClick={onAdd}>
              <Plus size={15} aria-hidden="true" /> Add a server
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
