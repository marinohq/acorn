import {
  Cable,
  Check,
  ChevronDown,
  Copy,
  ExternalLink,
  FileDown,
  Info,
  LayoutGrid,
  List,
  Network,
  Pencil,
  Plug,
  Plus,
  Search,
  Tag,
  Waypoints,
  X,
} from "lucide-react";
import {
  type FormEvent,
  type ReactNode,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { flushSync } from "react-dom";
import type { BackendClient } from "../api/client";
import { envAttributes, envName, isProtected } from "../lib/environment";
import { address as addressOf, findHosts, whyFound } from "../lib/findHost";
import { formatAgo, type HostColor } from "../lib/hostColor";
import { takeTile } from "../lib/motion";
import { latencyOf, onLatency } from "../lib/quickEcho";
import type { HostsLayout, Workspace } from "../lib/settings";
import { terminalName } from "../lib/terminals";
import { jumpsOf, waysOf } from "../lib/ways";
import type { CredentialSummary, Environment, GroupSummary, HostSummary } from "../types";
import { looksLikeQuickConnect } from "./CommandPalette";
import { EnvPill } from "./EnvironmentPicker";
import { FirstHost } from "./FirstHost";
import { Form } from "./Form";
import { HostMap } from "./HostMap";
import { HostFacts, type HostLinks, HostRoute, HostWork } from "./HostParts";
import { LongList } from "./LongList";
import { Menu } from "./Menu";
import { type AskableSession, NeighboursDialog } from "./NeighboursDialog";
import { NetworkMap } from "./NetworkMap";
import { PlaceDialog } from "./PlaceDialog";
import { WayGlyph } from "./Route";
import { Select } from "./Select";
import { ServerIcon } from "./ServerIcon";
import {
  DetailPane,
  EmptyState,
  Found,
  IconButton,
  NotRead,
  Segmented,
  Spinner,
  ViewHeader,
  Why,
} from "./ui";

interface Props {
  hosts: HostSummary[];
  /** Set while the hosts haven't been read, with the reason if that failed. */
  unread?: { error: string | null } | null;
  onReadAgain?: () => void;
  groups: GroupSummary[];
  credentials?: CredentialSummary[];
  /** Whether the details pane is open, and how to change that. */
  details?: boolean;
  onDetailsChange?: (open: boolean) => void;
  layout: HostsLayout;
  recentHostIds: string[];
  hostColors?: Readonly<Record<string, HostColor>>;
  lastConnected?: Readonly<Record<string, number>>;
  connectingIds: ReadonlySet<string>;
  openSessionsByHost: ReadonlyMap<string, number>;
  onLayoutChange: (l: HostsLayout) => void;
  onConnect: (h: HostSummary) => void;
  onEdit: (h: HostSummary) => void;
  onEditGroup?: (g: GroupSummary) => void;
  onDuplicate?: (h: HostSummary) => void;
  /** Connect to every server of a group. */
  onOpenAll?: (group: GroupSummary) => void;
  /** With an address to start from, if there is one. */
  onAdd: (address?: string) => void;
  /** Sessions, tunnels and snippets, for the details. */
  links: HostLinks;
  onImport: () => void;
  onImportOther?: () => void;
  onFromMessage?: () => void;
  onFindDevices?: () => void;
  onQuickConnect: (target: string) => void;
  onLaunchExternal?: (h: HostSummary) => void;
  /** Say what a device is plugged into. */
  onPlace?: (h: HostSummary, uplink: string | null, port: string | null) => Promise<void>;
  /** Reach a server at another of its addresses from now on. */
  onAddress?: (h: HostSummary, address: string) => void;
  /** For asking a connected server about its neighbours. */
  client?: BackendClient;
  workspaces?: readonly Workspace[];
  onOpenWorkspace?: (w: Workspace) => void;
  onDeleteWorkspace?: (id: string) => void;
}

export function HostsView({
  unread,
  onReadAgain,
  hosts,
  groups,
  credentials = [],
  details = false,
  onDetailsChange,
  layout,
  recentHostIds,
  hostColors = {},
  lastConnected = {},
  connectingIds,
  openSessionsByHost,
  onLayoutChange,
  onConnect,
  onEdit,
  onEditGroup,
  onDuplicate,
  onOpenAll,
  onAdd,
  links,
  onImport,
  onImportOther,
  onFromMessage,
  onFindDevices,
  onQuickConnect,
  onLaunchExternal,
  onPlace,
  onAddress,
  client,
  workspaces = [],
  onOpenWorkspace,
  onDeleteWorkspace,
}: Props) {
  const [search, setSearch] = useState("");
  /** The result that Enter has marked. Enter again connects to it. */
  const [best, setBest] = useState<string | null>(null);
  const [groupFilter, setGroupFilter] = useState<string | null>(null);
  const [tagFilter, setTagFilter] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [placing, setPlacing] = useState<HostSummary | null>(null);
  const [asking, setAsking] = useState(false);
  const viewRef = useRef<HTMLDivElement>(null);
  const [tagsOpen, setTagsOpen] = useState(false);
  const [copiedHostId, setCopiedHostId] = useState<string | null>(null);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) clearTimeout(copyTimerRef.current);
    };
  }, []);

  const groupCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const h of hosts) {
      if (h.groupId) map.set(h.groupId, (map.get(h.groupId) ?? 0) + 1);
    }
    return map;
  }, [hosts]);

  const byId = useMemo(() => new Map(hosts.map((h) => [h.id, h])), [hosts]);
  const allTags = useMemo(
    () => Array.from(new Set(hosts.flatMap((h) => h.tags))).sort((a, b) => a.localeCompare(b)),
    [hosts],
  );
  // The letter shows at once, the list follows.
  const q = useDeferredValue(search.trim());
  const byName = useMemo(() => [...hosts].sort((a, b) => a.label.localeCompare(b.label)), [hosts]);
  const candidates = useMemo(
    () =>
      byName.filter(
        (h) =>
          (!groupFilter || h.groupId === groupFilter) && (!tagFilter || h.tags.includes(tagFilter)),
      ),
    [byName, groupFilter, tagFilter],
  );
  const filtered = useMemo(() => findHosts(candidates, q), [candidates, q]);

  const recent = recentHostIds
    .map((id) => byId.get(id))
    .filter((h): h is HostSummary => Boolean(h))
    .slice(0, 4);
  const filtering = Boolean(q || groupFilter || tagFilter);

  const sections: Array<{
    id: string;
    title: string;
    hosts: HostSummary[];
    group?: GroupSummary;
    /** What all of them share. The heading says it once, so the rows needn't. */
    env?: Environment;
  }> = [];
  // Results come best first, which headings would break up.
  if (groups.length > 0 && !groupFilter && !q) {
    for (const g of groups) {
      const list = filtered.filter((h) => h.groupId === g.id);
      // An empty one shows too, or nobody could fill or delete it.
      if (list.length || !filtering)
        sections.push({ id: g.id, title: g.label, hosts: list, group: g });
    }
    const known = new Set(groups.map((g) => g.id));
    const rest = filtered.filter((h) => !h.groupId || !known.has(h.groupId));
    if (rest.length) sections.push({ id: "__ungrouped", title: "No group", hosts: rest });
  } else {
    sections.push({ id: "__all", title: "", hosts: filtered });
  }

  const ways = useMemo(
    () => (layout === "map" ? waysOf(filtered, hosts, groups) : []),
    [layout, filtered, hosts, groups],
  );
  /** Groups the map has no place for, or nobody could change them there. */
  const unseen = filtering ? [] : groups.filter((g) => !ways.some((w) => w.group?.id === g.id));
  // By name, so that an event in a terminal doesn't draw every row again.
  const lostKey = links.tabs
    .filter((t) => t.hostId && t.disconnectedReason && !openSessionsByHost.has(t.hostId))
    .map((t) => t.hostId)
    .join();
  const lost = useMemo(() => new Set(lostKey.split(",").filter(Boolean)), [lostKey]);
  const useKey = links.tabs.map((t) => t.hostId ?? "").join();
  const inUse = useMemo(() => new Set(useKey.split(",").filter(Boolean)), [useKey]);

  for (const s of sections) {
    const env = s.hosts[0]?.environment;
    if (
      s.title &&
      env &&
      envName(env) &&
      s.hosts.every((h) => envName(h.environment) === envName(env))
    )
      s.env = env;
  }

  const shown = details
    ? filtering
      ? // Beside results, one of them: the one that was picked, or the best.
        (filtered.find((h) => h.id === selectedId) ?? filtered[0])
      : (selectedId && byId.get(selectedId)) || recent[0] || sections[0]?.hosts[0]
    : undefined;

  // One box for both jobs (Termius): Enter connects to user@host, or to the
  // only host left after filtering.
  function submitSearch(e: FormEvent) {
    e.preventDefault();
    const t = search.trim();
    if (!t) return;
    const chosen = best && hosts.find((h) => h.id === best);
    // For what is typed now: the list may still show the letter before.
    const found = findHosts(candidates, t);
    if (looksLikeQuickConnect(t) && found.length === 0) {
      onQuickConnect(t);
      setSearch("");
    } else if (found.length === 1) {
      onConnect(found[0]);
    } else if (chosen) {
      onConnect(chosen);
    } else if (found[0] && !looksLikeQuickConnect(t)) {
      // Not at once: the best of several can be the wrong one, and in production.
      setBest(found[0].id);
      const id = found[0].id;
      requestAnimationFrame(() =>
        viewRef.current
          ?.querySelector(`[data-host="${CSS.escape(id)}"]`)
          ?.scrollIntoView?.({ block: "nearest" }),
      );
    } else if (looksLikeQuickConnect(t)) {
      onQuickConnect(t);
      setSearch("");
    }
  }

  const renderHost = (h: HostSummary, said: boolean, lead?: ReactNode, place?: string) => {
    const busy = connectingIds.has(h.id);
    const open = openSessionsByHost.get(h.id) ?? 0;
    const jump = h.jumpHosts?.[0] ? byId.get(h.jumpHosts[0]) : undefined;
    const address = addressOf(h);
    return (
      <li
        key={h.id}
        className={`host${open > 0 ? " is-open" : ""}${shown?.id === h.id ? " is-shown" : ""}${best === h.id ? " is-best" : ""}`}
        data-host={h.id}
        data-color={hostColors[h.id]}
      >
        {lead}
        <button
          type="button"
          className="host-main"
          aria-label={`Connect to ${h.label}`}
          aria-describedby={`about-${h.id}`}
          aria-busy={busy}
          onClick={() => {
            if (!busy) onConnect(h);
          }}
        >
          <ServerIcon host={h} size={layout === "grid" ? "lg" : "sm"} />
          <span className="host-name">
            <span className="host-label" title={h.label}>
              <Found text={h.label} query={q} />
            </span>
            {hostColors[h.id] && <span className="host-color" aria-hidden="true" />}
            {!said && <EnvPill env={h.environment} query={q} />}
            {q && <Why texts={whyFound(h, q)} query={q} />}
          </span>
          <span className="host-addr" title={address}>
            <Found text={address} query={q} />
          </span>
          <span className="host-route">
            {jump && (
              <>
                <WayGlyph /> {jump.label}
              </>
            )}
          </span>
          <span className="host-tags" title={h.tags.join(", ")}>
            <Found text={h.tags.join(", ")} query={q} />
          </span>
          <span className="host-state">
            {busy ? (
              <>
                <Spinner size={13} /> Connecting
              </>
            ) : open > 0 ? (
              <>
                <span className="led led-connected" aria-hidden="true" />
                {open === 1 ? "Open" : `${open} open`}
                <Slow
                  tabs={links.tabs.flatMap((t) =>
                    t.hostId === h.id && !t.disconnectedReason ? [t.id] : [],
                  )}
                />
              </>
            ) : lost.has(h.id) ? (
              <>
                <span className="led led-closed" aria-hidden="true" /> Disconnected
              </>
            ) : lastConnected[h.id] ? (
              <span
                className="host-ago"
                title={`Last connected ${new Date(lastConnected[h.id]).toLocaleString()}`}
              >
                {formatAgo(lastConnected[h.id])}
              </span>
            ) : (
              <span className="sr-only">Never connected</span>
            )}
          </span>
        </button>
        <span id={`about-${h.id}`} className="sr-only">
          {[
            place,
            envName(h.environment),
            h.jumpHosts?.length
              ? `through ${jumpsOf(h, byId)
                  .map((id) => byId.get(id)?.label ?? "a deleted host")
                  .join(", ")}`
              : h.proxy && "through a proxy",
            busy
              ? "connecting"
              : open > 0
                ? `${open} open`
                : lost.has(h.id)
                  ? "disconnected"
                  : lastConnected[h.id]
                    ? `last connected ${formatAgo(lastConnected[h.id])}`
                    : "never connected",
          ]
            .filter(Boolean)
            .join(", ")}
        </span>
        <div className="host-actions">
          <IconButton
            label={
              copiedHostId === h.id
                ? `Copied SSH command for ${h.label}`
                : `Copy SSH command for ${h.label}`
            }
            active={copiedHostId === h.id}
            onClick={() => {
              const portFlag = h.port !== 22 ? ` -p ${h.port}` : "";
              const target = h.username ? `${h.username}@${h.hostname}` : h.hostname;
              void navigator.clipboard?.writeText(`ssh${portFlag} ${target}`);
              setCopiedHostId(h.id);
              if (copyTimerRef.current !== null) clearTimeout(copyTimerRef.current);
              copyTimerRef.current = setTimeout(() => setCopiedHostId(null), 1400);
            }}
          >
            {copiedHostId === h.id ? (
              <Check size={15} className="ic-check-morph" aria-hidden="true" />
            ) : (
              <Copy size={15} aria-hidden="true" />
            )}
          </IconButton>
          {onLaunchExternal && h.preferredTerminal && (
            <IconButton
              label={`Open ${h.label} in ${terminalName(h.preferredTerminal)}`}
              onClick={() => onLaunchExternal(h)}
            >
              <ExternalLink size={15} />
            </IconButton>
          )}
          {onDetailsChange && (
            <IconButton
              label={`Show details of ${h.label}`}
              onClick={() => {
                takeTile(h.id, ".host-section");
                flushSync(() => {
                  setSelectedId(h.id);
                  onDetailsChange(true);
                });
                // In a small window they are below the list.
                viewRef.current?.querySelector(".detail")?.scrollIntoView?.({ block: "nearest" });
              }}
            >
              <Info size={15} />
            </IconButton>
          )}
          {layout === "network" && onPlace && (
            <IconButton
              label={`Say where ${h.label} is plugged in`}
              className="net-place"
              onClick={() => setPlacing(h)}
            >
              <Cable size={15} />
            </IconButton>
          )}
          <IconButton label={`Edit ${h.label}`} onClick={() => onEdit(h)}>
            <Pencil size={15} />
          </IconButton>
        </div>
      </li>
    );
  };

  const row = (h: HostSummary) => renderHost(h, false);
  const netRow = (h: HostSummary, lead?: ReactNode, place?: string) =>
    renderHost(h, false, lead, place);
  const askable: AskableSession[] = links.tabs.flatMap((t) => {
    const host = t.hostId && !t.disconnectedReason ? byId.get(t.hostId) : undefined;
    return host ? [{ id: t.id, host }] : [];
  });
  const canAsk = Boolean(client?.neighbours && onPlace && askable.length > 0);
  const sayingEnv = (h: HostSummary) => renderHost(h, true);
  const lastSeen = (h: HostSummary) =>
    lastConnected[h.id] ? formatAgo(lastConnected[h.id]) : "Never";
  const quickTarget = looksLikeQuickConnect(search.trim()) ? search.trim() : null;
  function clearFilters() {
    setSearch("");
    setGroupFilter(null);
    setTagFilter(null);
  }

  return (
    <div ref={viewRef} className="view view-hosts with-detail">
      <div className="view-main">
        {hosts.length === 0 ? (
          <h1 className="sr-only">Hosts</h1>
        ) : (
          <ViewHeader
            title="Hosts"
            search={
              hosts.length > 0 && (
                <Form className="omnibox" onSubmit={submitSearch}>
                  <Search size={16} aria-hidden="true" />
                  <input
                    type="search"
                    aria-label="Search hosts or connect"
                    placeholder="Search hosts, or type user@host to connect"
                    value={search}
                    spellCheck={false}
                    autoComplete="off"
                    onChange={(e) => {
                      setSearch(e.target.value);
                      setBest(null);
                    }}
                  />
                  {quickTarget ? (
                    <button type="submit" className="btn btn-sm btn-primary">
                      <Plug size={14} aria-hidden="true" /> Connect to {quickTarget}
                    </button>
                  ) : (
                    <>
                      <kbd className="kbd">⏎</kbd>
                      <span className="sr-only" role="status">
                        {best &&
                          `${hosts.find((h) => h.id === best)?.label}. Press Enter again to connect.`}
                      </span>
                    </>
                  )}
                </Form>
              )
            }
            actions={
              hosts.length > 0 && (
                <>
                  <Menu
                    label="Import hosts"
                    icon={<FileDown size={16} />}
                    items={[
                      { id: "ssh", label: "From ~/.ssh/config", run: onImport },
                      ...(onImportOther
                        ? [{ id: "other", label: "From another app", run: onImportOther }]
                        : []),
                      ...(onFromMessage
                        ? [{ id: "message", label: "From a copied message", run: onFromMessage }]
                        : []),
                      ...(onFindDevices
                        ? [
                            {
                              id: "network",
                              label: "From Tailscale or NetBird",
                              run: onFindDevices,
                            },
                          ]
                        : []),
                    ]}
                  />
                  <button
                    type="button"
                    className={`btn${shown ? "" : " btn-primary"}`}
                    onClick={() => onAdd()}
                  >
                    <Plus size={15} aria-hidden="true" /> New host
                  </button>
                </>
              )
            }
          >
            {hosts.length > 0 && (
              <div className="filter-stack">
                {/* biome-ignore lint/a11y/useSemanticElements: a toolbar of toggle chips, not a form fieldset */}
                <div className="filter-row" role="group" aria-label="Filters">
                  <div className="filter-chips">
                    <button
                      type="button"
                      className={`filter-chip${groupFilter === null && tagFilter === null ? " is-on" : ""}`}
                      aria-pressed={groupFilter === null && tagFilter === null}
                      onClick={clearFilters}
                    >
                      All <span className="chip-count">{hosts.length}</span>
                    </button>
                    {groups.map((g) => (
                      <button
                        key={g.id}
                        type="button"
                        className={`filter-chip${groupFilter === g.id ? " is-on" : ""}`}
                        aria-pressed={groupFilter === g.id}
                        onClick={() => setGroupFilter(groupFilter === g.id ? null : g.id)}
                      >
                        {g.label} <span className="chip-count">{groupCounts.get(g.id) ?? 0}</span>
                      </button>
                    ))}
                    {allTags.length > 0 && (
                      <button
                        type="button"
                        className={`filter-chip filter-tags-toggle${tagsOpen || tagFilter ? " is-on" : ""}`}
                        aria-expanded={tagsOpen}
                        onClick={() => setTagsOpen((v) => !v)}
                      >
                        <Tag size={12} aria-hidden="true" />
                        <span>{tagFilter ? `#${tagFilter}` : `Tags (${allTags.length})`}</span>
                        <ChevronDown
                          size={12}
                          className={`chev${tagsOpen ? " is-open" : ""}`}
                          aria-hidden="true"
                        />
                      </button>
                    )}
                    {(groupFilter !== null || tagFilter !== null) && (
                      <IconButton label="Reset filters" onClick={clearFilters}>
                        <X size={14} />
                      </IconButton>
                    )}
                  </div>
                  <Segmented
                    label="Layout"
                    value={layout}
                    onChange={onLayoutChange}
                    options={[
                      {
                        value: "map",
                        label: "Map",
                        title: "Map: how Acorn gets there",
                        icon: <Waypoints size={14} aria-hidden="true" />,
                      },
                      {
                        value: "network",
                        label: "Network",
                        title: "Network: what is plugged into what",
                        icon: <Network size={14} aria-hidden="true" />,
                      },
                      {
                        value: "list",
                        label: "List",
                        title: "List: one row per host",
                        icon: <List size={14} aria-hidden="true" />,
                      },
                      {
                        value: "grid",
                        label: "Grid",
                        title: "Grid: a card per host",
                        icon: <LayoutGrid size={14} aria-hidden="true" />,
                      },
                    ]}
                  />
                </div>
                {tagsOpen && allTags.length > 0 && (
                  // biome-ignore lint/a11y/useSemanticElements: tag filter drawer
                  <div className="tag-drawer" role="group" aria-label="Filter by tag">
                    {allTags.map((t) => (
                      <button
                        key={t}
                        type="button"
                        className={`filter-chip filter-tag${tagFilter === t ? " is-on" : ""}`}
                        aria-pressed={tagFilter === t}
                        onClick={() => setTagFilter(tagFilter === t ? null : t)}
                      >
                        #{t}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}
          </ViewHeader>
        )}

        <div className="view-body">
          {hosts.length === 0 && unread ? (
            <NotRead what="hosts" error={unread.error} onRetry={() => onReadAgain?.()} />
          ) : hosts.length === 0 ? (
            <FirstHost
              onQuickConnect={onQuickConnect}
              onAdd={onAdd}
              onImport={onImport}
              onImportOther={onImportOther}
              onFromMessage={onFromMessage}
              onFindDevices={onFindDevices}
            />
          ) : filtered.length === 0 ? (
            <EmptyState
              title={quickTarget ? `Connect to ${quickTarget}?` : "No matching hosts"}
              body={
                quickTarget
                  ? "No saved host matches. Press Enter to open a one-off session; it won't be saved."
                  : q
                    ? `Nothing matches “${search.trim()}”. Try a hostname, user or tag.`
                    : "No hosts match these filters."
              }
              actions={
                <button type="button" className="btn" onClick={clearFilters}>
                  Reset filters
                </button>
              }
            />
          ) : (
            <>
              {!filtering && workspaces.length > 0 && (
                <section className="host-section recent" aria-label="Workspaces">
                  <h2 className="group-title">Workspaces</h2>
                  <ul className="recent-strip">
                    {workspaces.map((w) => (
                      <li key={w.id} className="workspace-pill">
                        <button
                          type="button"
                          className="recent-pill"
                          onClick={() => onOpenWorkspace?.(w)}
                          aria-label={`Open workspace ${w.name}`}
                        >
                          <span className="workspace-icons" aria-hidden="true">
                            {w.tabs.slice(0, 3).map((t, i) => {
                              const h = t.hostId ? byId.get(t.hostId) : undefined;
                              return h ? <ServerIcon key={i} host={h} size="sm" /> : null;
                            })}
                          </span>
                          <span>{w.name}</span>
                          <span className="muted small">{w.tabs.length}</span>
                        </button>
                        <IconButton
                          label={`Delete workspace ${w.name}`}
                          onClick={() => onDeleteWorkspace?.(w.id)}
                        >
                          <X size={13} />
                        </IconButton>
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              {!filtering && recent.length > 0 && hosts.length > 4 && (
                <section className="host-section recent" aria-label="Recent">
                  <h2 className="group-title">Recent</h2>
                  <ul className="recent-strip">
                    {recent.map((h) => (
                      <li key={h.id}>
                        <button
                          type="button"
                          className="recent-pill"
                          onClick={() => onConnect(h)}
                          aria-label={`Reconnect to ${h.label}`}
                        >
                          <ServerIcon host={h} size="sm" />
                          <span>{h.label}</span>
                          {isProtected(h.environment) && <EnvPill env={h.environment} />}
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              {layout === "map" && (
                <section className="host-section" aria-label="Map">
                  <HostMap
                    ways={ways}
                    filtering={filtering}
                    inUse={inUse}
                    lost={lost}
                    onEditGroup={onEditGroup}
                  >
                    {row}
                  </HostMap>
                  {unseen.length > 0 && onEditGroup && (
                    <p className="map-groups">
                      <span>Groups without a line of their own</span>
                      {unseen.map((g) => (
                        <button
                          key={g.id}
                          type="button"
                          className="btn btn-sm"
                          aria-label={`Edit group ${g.label}`}
                          onClick={() => onEditGroup(g)}
                        >
                          <Pencil size={13} aria-hidden="true" /> {g.label}
                        </button>
                      ))}
                    </p>
                  )}
                </section>
              )}
              {layout === "network" && (
                <section className="host-section" aria-label="Network">
                  {canAsk && (
                    <p className="net-ask">
                      <button type="button" className="btn btn-sm" onClick={() => setAsking(true)}>
                        <Cable size={13} aria-hidden="true" /> Ask a connected server
                      </button>
                    </p>
                  )}
                  <NetworkMap shown={filtered} hosts={hosts} filtering={filtering} row={netRow} />
                </section>
              )}
              {(layout === "map" || layout === "network" ? [] : sections).map((s) => (
                <section key={s.id} className="host-section" aria-label={s.title || "Hosts"}>
                  {s.title && (
                    <h2 className="group-title" {...envAttributes(s.env)}>
                      {s.title}
                      {s.env && !s.title.toLowerCase().startsWith(envName(s.env)) && (
                        <EnvPill env={s.env} />
                      )}
                      <span className="group-count">{s.hosts.length}</span>
                      {s.group && onOpenAll && s.hosts.length > 1 && (
                        <button
                          type="button"
                          className="btn btn-sm btn-ghost"
                          onClick={() => s.group && onOpenAll(s.group)}
                        >
                          Open all
                        </button>
                      )}
                      {s.group && onEditGroup && (
                        <IconButton
                          label={`Edit group ${s.title}`}
                          onClick={() => s.group && onEditGroup(s.group)}
                        >
                          <Pencil size={13} />
                        </IconButton>
                      )}
                    </h2>
                  )}
                  <ul className={layout === "grid" ? "host-grid" : "host-table"}>
                    <LongList as="li" items={s.hosts}>
                      {/* Cards and results are read one by one, far from the heading. */}
                      {s.env && layout === "list" && !filtering ? sayingEnv : row}
                    </LongList>
                  </ul>
                </section>
              ))}
            </>
          )}
        </div>
      </div>
      {shown && (
        <DetailPane
          label={`Details of ${shown.label}`}
          title={
            <span className="detail-host">
              {shown.label}
              {envName(shown.environment) !== "" && <EnvPill env={shown.environment} />}
            </span>
          }
          subtitle={<span className="mono">{addressOf(shown)}</span>}
          onClose={() => onDetailsChange?.(false)}
          actions={
            <>
              <button
                type="button"
                className="btn btn-primary"
                disabled={connectingIds.has(shown.id)}
                onClick={() => onConnect(shown)}
              >
                {openSessionsByHost.has(shown.id) ? "New session" : "Connect"}
              </button>
              <button type="button" className="btn" onClick={() => onEdit(shown)}>
                Edit
              </button>
              {onDuplicate && (
                <button type="button" className="btn" onClick={() => onDuplicate(shown)}>
                  Duplicate
                </button>
              )}
            </>
          }
        >
          <HostRoute
            host={shown}
            hosts={hosts}
            open={openSessionsByHost.has(shown.id)}
            busy={connectingIds.has(shown.id)}
            onSelect={(h) => setSelectedId(h.id)}
          />
          {onAddress && Boolean(shown.otherAddresses?.length) && (
            <Select
              label="Connect to this address"
              value={shown.hostname}
              onChange={(a) => onAddress(shown, a)}
              options={[shown.hostname, ...(shown.otherAddresses ?? [])]
                .sort()
                .map((a) => ({ value: a, label: a }))}
            />
          )}
          {shown.notes && <p className="detail-notes">{shown.notes}</p>}
          <HostWork
            host={shown}
            hosts={hosts}
            links={links}
            onSelect={(h) => setSelectedId(h.id)}
          />
          <HostFacts
            host={shown}
            uplink={shown.uplink ? byId.get(shown.uplink) : undefined}
            credentials={credentials}
            last={lastSeen(shown)}
          />
        </DetailPane>
      )}
      {placing && onPlace && (
        <PlaceDialog
          host={placing}
          hosts={hosts}
          onSave={onPlace}
          onClose={() => setPlacing(null)}
        />
      )}
      {asking && client && onPlace && (
        <NeighboursDialog
          client={client}
          sessions={askable}
          hosts={hosts}
          onPlace={onPlace}
          onAdd={(address) => {
            setAsking(false);
            onAdd(address);
          }}
          onClose={() => setAsking(false)}
        />
      )}
    </div>
  );
}

/** How long a slow connection takes to answer a key. Measured while typing; fast ones say nothing. */
function Slow({ tabs }: { tabs: readonly string[] }) {
  const ms = useSyncExternalStore(onLatency, () =>
    Math.max(0, ...tabs.map((t) => latencyOf(t) ?? 0)),
  );
  return ms > 0 ? <span title="Time from a key to the server's answer">{ms} ms</span> : null;
}
