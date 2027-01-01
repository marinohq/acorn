// The server list, and the page of one server.
import { ChevronRight, Plus, Search, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type ReactNode, useLayoutEffect, useMemo, useRef, useState } from "react";
import { envAttributes, envName, isProtected } from "../lib/environment";
import { address, findHosts } from "../lib/findHost";
import { clampTo, type Layout, LIST_WIDTH } from "../lib/layout";
import { FOLD, landTile } from "../lib/motion";
import { search } from "../lib/search";
import { fullName } from "../lib/sessions";
import { shortcutLabel } from "../lib/shortcuts";
import { type Commands, useSituations } from "../lib/standing";
import type { CredentialSummary, GroupSummary, HostSummary } from "../types";
import { EnvPill } from "./EnvironmentPicker";
import { HostFacts, type HostLinks, HostRoute, HostWork } from "./HostParts";
import { LongList } from "./LongList";
import { InTurn } from "./later";
import { Marker } from "./Marker";
import { ServerIcon } from "./ServerIcon";
import { ACTIVITY_LABEL, SidebarToggle, sessionLabel, TabRename, tabLabel } from "./Shell";
import type { SessionActivity, SessionTabState } from "./TerminalTab";
import { Found, IconButton } from "./ui";
import { WayLine } from "./WayLine";

const ORDER = ["prod", "staging", "dev"];
const GROUP_NAME: Record<string, string> = {
  prod: "Production",
  staging: "Staging",
  dev: "Development",
  "": "No group",
};

interface HostGroup {
  key: string;
  title: string;
  hosts: HostSummary[];
}

/** Production first, then staging, development, the user's own environments and groups, the rest. */
export function byEnvironment(
  hosts: readonly HostSummary[],
  groups: readonly GroupSummary[],
): HostGroup[] {
  const found = new Map<string, HostGroup>();
  for (const h of hosts) {
    const env = envName(h.environment);
    const group = env ? undefined : groups.find((g) => g.id === h.groupId);
    const key = group ? `group:${group.id}` : env;
    const entry = found.get(key) ?? {
      key,
      title: group?.label ?? GROUP_NAME[env] ?? env,
      hosts: [],
    };
    entry.hosts.push(h);
    found.set(key, entry);
  }
  const at = (k: string) => (k === "" ? 99 : ORDER.includes(k) ? ORDER.indexOf(k) : 50);
  return [...found.values()].sort(
    (a, b) => at(a.key) - at(b.key) || a.title.localeCompare(b.title),
  );
}

/** Drag, or arrow keys, to size the panel beside it. */
export function PanelHandle({
  label,
  width,
  range,
  side,
  onWidth,
}: {
  label: string;
  width: number;
  range: { min: number; max: number };
  /** Where the panel is, seen from the handle. */
  side: "left" | "right";
  onWidth: (rem: number) => void;
}) {
  const grow = side === "left" ? 1 : -1;
  // The list can sit on either side of the window.
  const direction = () =>
    document.documentElement.dataset.sidebar === "right" && side === "left" ? -grow : grow;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a draggable separator has no native element
    <div
      className="panel-handle"
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={Math.round(width)}
      aria-valuemin={range.min}
      aria-valuemax={range.max}
      tabIndex={0}
      onKeyDown={(e) => {
        const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
        if (step) onWidth(clampTo(width + step * direction(), range));
      }}
      onPointerDown={(e) => {
        const from = e.clientX;
        const rem = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
        const dir = direction();
        const move = (ev: PointerEvent) =>
          onWidth(clampTo(width + (dir * (ev.clientX - from)) / rem, range));
        const up = () => {
          window.removeEventListener("pointermove", move);
          window.removeEventListener("pointerup", up);
          document.body.classList.remove("is-resizing");
        };
        document.body.classList.add("is-resizing");
        window.addEventListener("pointermove", move);
        window.addEventListener("pointerup", up);
      }}
    />
  );
}

const sessionList = (of: string, children: ReactNode) => (
  <div className="tree-sessions" role="tablist" aria-label={of} aria-orientation="vertical">
    {children}
  </div>
);

function neighbourOf(el: HTMLElement): HTMLElement | undefined {
  const list = el.closest(".tree-list");
  if (!list) return undefined;
  const tabs = [...list.querySelectorAll<HTMLElement>(".tree-session [role=tab]")];
  const at = tabs.indexOf(el);
  const tab = tabs[at + 1] ?? tabs[at - 1];
  if (tab) return tab;
  return (
    el.closest(".tree-item")?.querySelector<HTMLElement>(".tree-server") ??
    list.querySelector<HTMLElement>("section:not(.tree-situation) h2 button, .tree-server") ??
    list.closest(".tree")?.querySelector<HTMLElement>("input[type=search]") ??
    undefined
  );
}

/** Apart from the tree, so that a command that ends draws these few lines and not every server. */
function SortedSessions({
  tabs,
  hosts,
  shownHostIds,
  query,
  folded,
  onFold,
  activity,
  commands,
  list,
  children,
}: {
  tabs: readonly SessionTabState[];
  hosts: readonly HostSummary[];
  shownHostIds: ReadonlySet<string>;
  query: string;
  folded: readonly string[];
  onFold: (key: string) => void;
  activity: ReadonlyMap<string, SessionActivity>;
  commands: Commands;
  list: { current: Element | null };
  children: (t: SessionTabState, note: string) => ReactNode;
}) {
  const { groups } = useSituations(tabs, activity, commands, list);
  const q = query.trim();
  const visible = useMemo(() => {
    if (!q) return groups;
    const hostById = new Map(hosts.map((h) => [h.id, h]));
    const all = groups.flatMap((g) => g.sessions);
    const direct = new Set(
      search(all, q, ({ tab: t, text }) => {
        const h = t.hostId ? hostById.get(t.hostId) : undefined;
        const env = h?.environment ?? t.environment;
        return [
          fullName(t, tabs),
          t.customTitle,
          t.subtitle,
          t.remoteTitle,
          h ? address(h) : "",
          h?.otherAddresses?.join(" "),
          h?.tags.join(" "),
          env ? envName(env) : "",
          text,
        ];
      }).map((s) => s.tab.id),
    );
    const matches = (t: SessionTabState) =>
      (t.hostId !== undefined && shownHostIds.has(t.hostId)) || direct.has(t.id);
    return groups
      .map((g) => ({ ...g, sessions: g.sessions.filter((s) => matches(s.tab)) }))
      .filter((g) => g.sessions.length > 0);
  }, [groups, hosts, q, shownHostIds, tabs]);
  // What they want now, also while their places are held.
  const needs = groups.flatMap((g) => g.sessions).filter((s) => s.is === "needs").length;
  return (
    <div>
      <p className="sr-only" role="status">
        {needs > 0 && `${needs} ${needs === 1 ? "session needs" : "sessions need"} you`}
      </p>
      {visible.map((g) => {
        const key = `situation:${g.is}`;
        // Someone who is looking for a session sees it, folded or not.
        const isOpen = q !== "" || !folded.includes(key);
        return (
          <section key={g.is} className="tree-situation" data-is={g.is}>
            <h2>
              <button type="button" aria-expanded={isOpen} onClick={() => onFold(key)}>
                <ChevronRight size={12} aria-hidden="true" />
                <span className="tree-name">{g.title}</span>
                <span className="tree-count">{g.sessions.length}</span>
              </button>
            </h2>
            <AnimatePresence initial={false}>
              {isOpen && (
                <motion.div className="tree-fold" {...FOLD}>
                  {sessionList(
                    g.title,
                    g.sessions.map((s) => children(s.tab, s.text)),
                  )}
                </motion.div>
              )}
            </AnimatePresence>
          </section>
        );
      })}
    </div>
  );
}

export function ServerTree({
  hosts,
  unread,
  groups,
  tabs,
  activity,
  selectedId,
  focusedId,
  showSessions,
  order,
  commands,
  width,
  folded,
  onFold,
  onToggle,
  open,
  onWidth,
  onSelect,
  onSession,
  onCloseSession,
  onRenameSession,
  onAdd,
  onPalette,
}: {
  hosts: readonly HostSummary[];
  /** The vault hasn't been read, so that there are none says nothing. */
  unread?: boolean;
  groups: readonly GroupSummary[];
  tabs: SessionTabState[];
  activity: ReadonlyMap<string, SessionActivity>;
  selectedId: string | null;
  /** The session on screen, if one is. */
  focusedId: string | null;
  showSessions: boolean;
  /** "needs": sessions first, sorted by what they want. Only while they are in the list. */
  order: Layout["order"];
  commands: Commands;
  width: number;
  /** Keys of the groups that are folded up. */
  folded: readonly string[];
  onFold: (key: string) => void;
  /** Hide the sidebar, or keep it when it is only here for a moment. */
  onToggle: () => void;
  /** False while it is only here for a moment. */
  open: boolean;
  onWidth: (rem: number) => void;
  onSelect: (h: HostSummary) => void;
  onSession: (id: string) => void;
  onCloseSession: (t: SessionTabState) => void;
  onRenameSession: (id: string, title: string | null) => void;
  onAdd: () => void;
  onPalette: () => void;
}) {
  const [query, setQuery] = useState("");
  const [renaming, setRenaming] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const shown = useMemo(() => findHosts(hosts, query), [hosts, query]);
  const shownIds = useMemo(() => new Set(shown.map((h) => h.id)), [shown]);
  const hostById = useMemo(() => new Map(hosts.map((h) => [h.id, h])), [hosts]);
  const known = new Set(hosts.map((h) => h.id));
  const loose = tabs.filter((t) => !t.hostId || !known.has(t.hostId));
  const sorted = showSessions && order === "needs";

  const row = (t: SessionTabState, name: ReactNode, note?: string, showEnv = false) => {
    const act = activity.get(t.id) ?? "connected";
    if (renaming === t.id)
      return (
        <TabRename
          key={t.id}
          initial={tabLabel(t)}
          onDone={(value) => {
            setRenaming(null);
            if (value !== null) onRenameSession(t.id, value.trim() || null);
          }}
        />
      );
    const env = showEnv
      ? ((t.hostId ? hostById.get(t.hostId)?.environment : undefined) ?? t.environment)
      : undefined;
    const envLabel = env ? envName(env) : "";
    const guarded = showEnv && isProtected(env);
    const full = fullName(t, tabs);
    const tip = note
      ? `${full}${envLabel ? ` (${envLabel})` : ""}: ${note}. Double-click to rename.`
      : `${t.subtitle ?? t.title} (${ACTIVITY_LABEL[act]}). Double-click to rename.`;
    return (
      <div
        key={t.id}
        data-tab-id={t.id}
        {...(showEnv ? envAttributes(env) : {})}
        className={`tree-session${t.id === focusedId ? " is-on" : ""}${note ? " has-note" : ""}${guarded ? " is-protected" : ""}`}
      >
        <button
          type="button"
          role="tab"
          aria-selected={t.id === focusedId}
          aria-keyshortcuts="Delete F2"
          title={tip}
          onClick={() => onSession(t.id)}
          onDoubleClick={() => setRenaming(t.id)}
          onKeyDown={(e) => {
            if (e.key === "Delete") {
              e.preventDefault();
              const next = neighbourOf(e.currentTarget);
              onCloseSession(t);
              next?.focus();
            } else if (e.key === "F2") {
              setRenaming(t.id);
            }
          }}
        >
          <span className={`led led-${act}`} aria-hidden="true" />
          <span className="tree-name">
            {showEnv ? (
              <span className="tree-row-head">
                <span className="tree-title">{name}</span>
                {env && envLabel && (
                  <>
                    {" "}
                    <EnvPill env={env} withIcon={guarded} />
                  </>
                )}
              </span>
            ) : (
              name
            )}
            {note && (
              <>
                {" "}
                <span className="tree-note">{note}</span>
              </>
            )}
          </span>
        </button>
        {/* For the mouse; the keyboard has Delete and the close shortcut. */}
        <button
          type="button"
          className="tree-close"
          tabIndex={-1}
          aria-hidden="true"
          title={`Close (${shortcutLabel("closeTab")})`}
          onClick={() => onCloseSession(t)}
        >
          <X size={13} />
        </button>
      </div>
    );
  };
  const sessions = (list: SessionTabState[], of: string) =>
    showSessions &&
    !sorted &&
    list.length > 0 &&
    sessionList(
      of,
      list.map((t, i) =>
        row(
          t,
          t.customTitle || !t.hostId ? (
            tabLabel(t)
          ) : (
            // The server's name is right above. The shell says what it is doing.
            <>
              <span className="sr-only">{t.title}</span> {sessionLabel(t, i, list)}
            </>
          ),
        ),
      ),
    );

  const openOn = new Map<string, SessionTabState[]>();
  for (const t of tabs) if (t.hostId) openOn.set(t.hostId, [...(openOn.get(t.hostId) ?? []), t]);

  const server = (h: HostSummary) => {
    const open = openOn.get(h.id) ?? [];
    const acts = open.map((t) => activity.get(t.id) ?? "connected");
    const act = acts.includes("attention") ? "attention" : acts[0];
    return (
      <div key={h.id} className="tree-item" data-host={h.id}>
        <button
          type="button"
          className="tree-server"
          aria-label={`Open ${h.label}`}
          aria-current={h.id === selectedId || undefined}
          title={address(h)}
          onClick={() => onSelect(h)}
        >
          <ServerIcon host={h} size="sm" />
          <span className="tree-name">
            <Found text={h.label} query={query} />
          </span>
          {act && (!showSessions || sorted) && (
            <span className={`led led-${act}`} title={ACTIVITY_LABEL[act]} />
          )}
        </button>
        {sessions(open, `Sessions on ${h.label}`)}
      </div>
    );
  };

  return (
    <aside className="tree" aria-label="Servers" style={{ width: `${width}rem` }}>
      <div className="tree-head">
        <SidebarToggle open={open} onToggle={onToggle} />
        <label className="tree-filter">
          <Search size={15} aria-hidden="true" />
          <input
            type="search"
            aria-label="Filter servers"
            placeholder="Find a server"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && shown[0]) onSelect(shown[0]);
            }}
          />
        </label>
        <IconButton label="Add a server" onClick={onAdd}>
          <Plus size={16} />
        </IconButton>
      </div>
      <div className="tree-list" ref={listRef}>
        <InTurn>
          {sorted && (
            <SortedSessions
              tabs={tabs}
              hosts={hosts}
              shownHostIds={shownIds}
              query={query}
              folded={folded}
              onFold={onFold}
              activity={activity}
              commands={commands}
              list={listRef}
            >
              {(t, note) => row(t, fullName(t, tabs), note, true)}
            </SortedSessions>
          )}
          {loose.length > 0 && showSessions && !sorted && (
            <section>
              <h2>Quick connections</h2>
              {sessions(loose, "Quick connections")}
            </section>
          )}
          {byEnvironment(shown, groups).map(({ key, title, hosts: list }) => {
            // Someone who is looking for a server sees it, folded or not.
            const isOpen = query.trim() !== "" || !folded.includes(key);
            const live = list.reduce((n, h) => n + (openOn.get(h.id)?.length ?? 0), 0);
            return (
              <section key={key}>
                <h2 {...envAttributes(list[0]?.environment)}>
                  <button type="button" aria-expanded={isOpen} onClick={() => onFold(key)}>
                    <ChevronRight size={12} aria-hidden="true" />
                    <span className="tree-name">{title}</span>
                    {!isOpen && (
                      <span className="tree-count">
                        {live > 0 && (
                          <span className="led led-connected" title="Has open sessions" />
                        )}
                        {list.length}
                      </span>
                    )}
                  </button>
                </h2>
                <AnimatePresence initial={false}>
                  {isOpen && (
                    <motion.div className="tree-fold" {...FOLD}>
                      <LongList as="div" items={list}>
                        {server}
                      </LongList>
                    </motion.div>
                  )}
                </AnimatePresence>
              </section>
            );
          })}
          {shown.length === 0 && (
            <p className="tree-none">
              {hosts.length > 0
                ? `No server matches “${query}”.`
                : unread
                  ? ""
                  : "Your servers will be listed here."}
            </p>
          )}
        </InTurn>
      </div>
      <button
        type="button"
        className="tree-palette"
        aria-label="Command palette"
        onClick={onPalette}
      >
        <span>Search all</span> <kbd className="kbd">{shortcutLabel("palette")}</kbd>
      </button>
      <PanelHandle
        label="Resize the server list"
        side="left"
        width={width}
        range={LIST_WIDTH}
        onWidth={onWidth}
      />
    </aside>
  );
}

export type ServerSection = "terminal" | "files" | "details";
const SECTIONS: Array<[ServerSection, string]> = [
  ["terminal", "Terminal"],
  ["files", "Files"],
  ["details", "Details"],
];

/** Shared by every page of one server, so its name and environment are always in the same place. */
export function ServerHeader({
  host,
  session,
  section,
  connected,
  connecting,
  onSection,
  onConnect,
  onEdit,
  way,
  tools,
  toolsRef,
}: {
  host: HostSummary | null;
  /** The session on screen; the only thing known about a quick connection. */
  session: SessionTabState | null;
  section: ServerSection;
  connected: boolean;
  connecting: boolean;
  onSection: (s: ServerSection) => void;
  onConnect: () => void;
  onEdit: () => void;
  /** Draw the way here instead of the address. */
  way?: boolean;
  tools?: ReactNode;
  /** Gets the place for the focused terminal's own buttons. */
  toolsRef?: (el: HTMLElement | null) => void;
}) {
  const tile = useRef<HTMLSpanElement>(null);
  const sessionId = session?.id;
  // Connected: the tile goes from the end of the way to its place up here.
  // biome-ignore lint/correctness/useExhaustiveDependencies: another session of the same server lands too
  useLayoutEffect(() => {
    if (host) landTile(tile.current, host.id, ".connect");
  }, [host, sessionId]);
  const name = host?.label ?? session?.title ?? "";
  const env = host?.environment ?? session?.environment;
  const where = host ? address(host) : session?.subtitle;
  return (
    <header className="server-head" {...envAttributes(env)}>
      {host && (
        <span ref={tile} className="route-tile">
          <ServerIcon host={host} size="md" />
        </span>
      )}
      <div className="server-id">
        <h1>
          <span className="tree-name">{name}</span> {env && <EnvPill env={env} />}
        </h1>
        {/* The shell's own title often says the folder. The address is one pointer away. */}
        {way && section !== "details" && session?.way ? (
          <WayLine
            stops={session.way}
            broken={session.broken}
            ended={!!session.disconnectedReason}
            address={where}
          />
        ) : (
          <span className="mono" title={where}>
            {(section !== "details" && session?.remoteTitle) || where}
          </span>
        )}
      </div>
      <nav className="server-sections" aria-label={`Pages of ${name}`}>
        {SECTIONS.filter(([s]) => host || s !== "details").map(([s, label]) => (
          <button
            key={s}
            type="button"
            aria-current={section === s ? "page" : undefined}
            disabled={!connected && s !== "details"}
            onClick={() => onSection(s)}
          >
            {label}
            {section === s && <Marker className="section-mark" />}
          </button>
        ))}
      </nav>
      {tools && (
        <div className="head-tools">
          <div className="head-slot" ref={toolsRef} />
          {tools}
        </div>
      )}
      {host && (
        <>
          <button
            type="button"
            className={`btn head-edit${section === "details" ? " is-needed" : ""}`}
            onClick={onEdit}
          >
            Edit
          </button>
          <button
            type="button"
            className={`btn${connected ? "" : " btn-primary"}`}
            disabled={connecting}
            onClick={onConnect}
          >
            {connected ? "New session" : connecting ? "Connecting…" : "Connect"}
          </button>
        </>
      )}
    </header>
  );
}

export function ServerDetails({
  host,
  hosts,
  credentials,
  last,
  connected,
  connecting,
  links,
  onSelect,
}: {
  host: HostSummary;
  hosts: readonly HostSummary[];
  credentials: readonly CredentialSummary[];
  last: string;
  connected: boolean;
  connecting: boolean;
  links: HostLinks;
  onSelect: (h: HostSummary) => void;
}) {
  return (
    <div className="server-details">
      <h2 className="sr-only">Details</h2>
      <div className="server-way">
        <HostRoute
          host={host}
          hosts={hosts}
          open={connected}
          busy={connecting}
          onSelect={onSelect}
        />
        {host.notes && <p className="detail-notes">{host.notes}</p>}
      </div>
      <div className="server-parts">
        <HostWork host={host} hosts={hosts} links={links} onSelect={onSelect} />
        <section className="part">
          <h3>Settings</h3>
          <HostFacts host={host} credentials={credentials} last={last} />
        </section>
      </div>
    </div>
  );
}

/** The start page of Focus: type to connect, or pick from every server at once. */
export function Launcher({
  hosts,
  groups,
  tabs,
  activity,
  lastConnected,
  onOpen,
  onQuickConnect,
  onAdd,
}: {
  hosts: readonly HostSummary[];
  groups: readonly GroupSummary[];
  tabs: SessionTabState[];
  activity: ReadonlyMap<string, SessionActivity>;
  lastConnected: (h: HostSummary) => string;
  onOpen: (h: HostSummary) => void;
  onQuickConnect: (target: string) => void;
  onAdd: () => void;
}) {
  const [query, setQuery] = useState("");
  const shown = findHosts(hosts, query);
  const target = /^[^\s@]+@[^\s@]+$/.test(query.trim()) ? query.trim() : null;
  return (
    <div className="launch">
      <div className="launch-top">
        <label className="launch-go">
          <Search size={18} aria-hidden="true" />
          <input
            // biome-ignore lint/a11y/noAutofocus: the page is a prompt to type into
            autoFocus
            aria-label="Connect to"
            placeholder="Server name, or user@host"
            spellCheck={false}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key !== "Enter" || !query.trim()) return;
              if (shown[0]) onOpen(shown[0]);
              else if (target) onQuickConnect(target);
            }}
          />
        </label>
        <button type="button" className="btn" onClick={onAdd}>
          <Plus size={15} aria-hidden="true" /> New host
        </button>
      </div>
      {shown.length === 0 && (
        <p className="muted">
          {target ? `Press Enter to connect to ${target}.` : `No server matches “${query}”.`}
        </p>
      )}
      <div className="launch-columns">
        {byEnvironment(shown, groups).map(({ key, title, hosts: list }) => (
          <section key={key} {...envAttributes(list[0]?.environment)}>
            <h2>{title}</h2>
            {list.map((h) => {
              const t = tabs.find((x) => x.hostId === h.id);
              return (
                <button
                  key={h.id}
                  type="button"
                  className={`launch-row${query.trim() && h === shown[0] ? " is-on" : ""}`}
                  onClick={() => onOpen(h)}
                >
                  <ServerIcon host={h} size="sm" />
                  <span className="launch-id">
                    <span className="tree-name">
                      {h.label}{" "}
                      {t && <span className={`led led-${activity.get(t.id) ?? "connected"}`} />}
                    </span>
                    <span className="mono muted small">{address(h)}</span>
                  </span>
                  <span className="muted small">{lastConnected(h)}</span>
                </button>
              );
            })}
          </section>
        ))}
      </div>
    </div>
  );
}
