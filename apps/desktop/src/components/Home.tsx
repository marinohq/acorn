import { Plus, TriangleAlert } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { envAttributes, envName } from "../lib/environment";
import { fullName } from "../lib/sessions";
import { type Commands, useSituations } from "../lib/standing";
import type { HostSummary } from "../types";
import { EnvPill } from "./EnvironmentPicker";
import { Mascot } from "./Logo";
import { ServerIcon } from "./ServerIcon";
import { recentFirst } from "./StartPage";
import type { SessionActivity, SessionTabState } from "./TerminalTab";

/** How many lines show at first. Sessions that need you are never hidden. */
const LINES = 6;

/** What a card says to a screen reader, which would run its parts together. */
const said = (...parts: (string | false | undefined | null)[]) => parts.filter(Boolean).join(", ");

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
  const [showAll, setShowAll] = useState(false);
  const listRef = useRef<HTMLUListElement>(null);
  const focusId = useRef<string | null>(null);
  const { groups, on } = useSituations(tabs, activity, commands);
  const sessions = groups.flatMap((g) => g.sessions);
  const needs = sessions.filter((s) => s.is === "needs").length;
  // By their places, not by what they want now: no other one may slip under the pointer.
  const room = Math.max(0, LINES - sessions.filter((s) => s.in === "needs").length);
  let others = 0;
  const shown = showAll ? sessions : sessions.filter((s) => s.in === "needs" || ++others <= room);
  const hidden = sessions.length - shown.length;
  const firstMore = hidden > 0 ? sessions.find((s) => !shown.includes(s))?.tab.id : undefined;
  useEffect(() => {
    const id = focusId.current;
    if (!id || !showAll) return;
    focusId.current = null;
    const item = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-tab-id]") ?? [])].find(
      (el) => el.dataset.tabId === id,
    );
    item?.querySelector<HTMLElement>(".home-card")?.focus();
  }, [showAll]);
  const open = new Set(tabs.map((t) => t.hostId));
  const used = new Set(recentIds);
  // Nothing to pick up yet: then it is simply a list of servers.
  const fresh = tabs.length === 0 && !hosts.some((h) => used.has(h.id));
  const recent = recentFirst(
    hosts.filter((h) => !open.has(h.id) && (fresh || used.has(h.id))),
    recentIds,
  ).slice(0, Math.max(0, LINES - shown.length));
  const host = (id?: string) => hosts.find((h) => h.id === id);
  return (
    <div className="home">
      <p className="home-cap">{greeting(now.getHours())}</p>
      <div className="home-room">
        <Mascot />
        <div className="home-list" {...on}>
          <h1>
            {needs > 0
              ? `${needs} ${needs === 1 ? "session needs" : "sessions need"} you`
              : fresh
                ? "Your servers"
                : "Pick up where you were"}
          </h1>
          <ul ref={listRef}>
            {shown.map(({ tab, is, text }) => {
              const h = host(tab.hostId);
              const env = h?.environment ?? tab.environment;
              return (
                <li key={tab.id} data-tab-id={tab.id} {...envAttributes(env)}>
                  <button
                    type="button"
                    className="home-card"
                    data-is={is}
                    aria-label={said(
                      fullName(tab, tabs),
                      env && envName(env),
                      is === "needs" && "Needs you",
                      text,
                    )}
                    onClick={() => onSession(tab.id)}
                  >
                    {h && <ServerIcon host={h} size="sm" />}
                    <strong>{fullName(tab, tabs)}</strong>
                    {env && envName(env) && <EnvPill env={env} />}
                    {is === "needs" && (
                      <span className="home-needs">
                        <TriangleAlert size={13} aria-hidden="true" /> Needs you
                      </span>
                    )}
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
                  aria-label={said(
                    `Connect to ${h.label}`,
                    envName(h.environment),
                    lastConnected(h),
                  )}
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
            {hidden > 0 && (
              <button
                type="button"
                className="btn"
                onClick={() => {
                  focusId.current = firstMore ?? null;
                  setShowAll(true);
                }}
              >
                Show {hidden} more {hidden === 1 ? "session" : "sessions"}
              </button>
            )}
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
