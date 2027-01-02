import {
  ArrowLeftRight,
  Code,
  Columns2,
  EyeOff,
  FolderTree,
  House,
  Keyboard,
  KeyRound,
  LayoutGrid,
  Lock,
  Maximize2,
  Menu as MenuIcon,
  Minimize2,
  Palette,
  PanelLeft,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  Puzzle,
  Radio,
  Repeat2,
  Rows2,
  Search,
  Server,
  ShieldCheck,
  SquareTerminal,
  Timer,
  TriangleAlert,
  Vault,
  X,
} from "lucide-react";
import { AnimatePresence, motion, Reorder } from "motion/react";
import { type ReactNode, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { envAttributes } from "../lib/environment";
import type { HostColor } from "../lib/hostColor";
import { FOLD, GLIDE } from "../lib/motion";
import { type Arrangement, MAX_PANES, type SplitDir } from "../lib/panes";
import { latencyOf, onLatency } from "../lib/quickEcho";
import { isMac, shortcutLabel } from "../lib/shortcuts";
import { EnvPill } from "./EnvironmentPicker";
import { InTurn } from "./later";
import { Marker } from "./Marker";
import { MascotBadge } from "./MascotBadge";
import { Menu } from "./Menu";
import { SafetyDialog } from "./SafetyDialog";
import type { SessionActivity, SessionTabState } from "./TerminalTab";
import { IconButton, Modal } from "./ui";

export type View =
  /** Whatever the layout starts with: a server, a prompt, or all hosts. */
  | "start"
  /** One server's page. */
  | "server"
  | "hosts"
  | "terminal"
  | "sftp"
  | "tunnels"
  | "snippets"
  | "keychain"
  | "vault"
  | "appearance"
  | "extensions";

interface NavItem {
  view: View;
  label: string;
  icon: ReactNode;
}

const NAV: NavItem[] = [
  { view: "hosts", label: "Hosts", icon: <Server size={16} /> },
  { view: "terminal", label: "Terminals", icon: <SquareTerminal size={16} /> },
  { view: "sftp", label: "Files", icon: <FolderTree size={16} /> },
  { view: "tunnels", label: "Port forwarding", icon: <ArrowLeftRight size={16} /> },
  { view: "snippets", label: "Snippets", icon: <Code size={16} /> },
  { view: "keychain", label: "Keychain", icon: <KeyRound size={16} /> },
];
const NAV_BOTTOM: NavItem[] = [
  { view: "vault", label: "Vault & sync", icon: <Vault size={16} /> },
  { view: "appearance", label: "Appearance", icon: <Palette size={16} /> },
  { view: "extensions", label: "Extensions", icon: <Puzzle size={16} /> },
];

export const ACTIVITY_LABEL: Record<SessionActivity, string> = {
  attention: "needs attention",
  working: "output streaming",
  connected: "connected",
  closed: "disconnected",
};
/** Shows or hides the sidebar. The same button in the same corner, whichever it does. */
export function SidebarToggle({ open, onToggle }: { open: boolean; onToggle: () => void }) {
  return (
    <IconButton
      label={open ? "Hide the sidebar" : "Show the sidebar"}
      shortcut={shortcutLabel("list")}
      className="sidebar-toggle"
      aria-expanded={open}
      onClick={onToggle}
    >
      {open ? <PanelLeftClose size={16} /> : <PanelLeftOpen size={16} />}
    </IconButton>
  );
}

const PEEK_AFTER_MS = 140;
const PEEK_STAYS_MS = 260;

/** The hidden sidebar, over the page while the pointer is at the window's edge or on it. */
export function SidebarPeek({
  open,
  onOpen,
  children,
}: {
  open: boolean;
  onOpen: (open: boolean) => void;
  children: ReactNode;
}) {
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const soon = (next: boolean) => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => onOpen(next), next ? PEEK_AFTER_MS : PEEK_STAYS_MS);
  };
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onOpen(false);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onOpen]);
  return (
    <>
      {/* For the mouse only. The keyboard has the button and the shortcut. */}
      <div
        className="peek-edge"
        aria-hidden="true"
        // Pressing means dragging or selecting something, not looking for the sidebar.
        onPointerEnter={(e) => e.buttons === 0 && soon(true)}
        onPointerLeave={() => !open && clearTimeout(timer.current)}
      />
      <AnimatePresence>
        {open && (
          <motion.div
            className="sidebar is-peek"
            initial={{ opacity: 0, x: isSidebarRight() ? 16 : -16 }}
            animate={{ opacity: 1, x: 0 }}
            exit={{ opacity: 0, x: isSidebarRight() ? 16 : -16 }}
            transition={FOLD.transition}
            onPointerEnter={() => clearTimeout(timer.current)}
            onPointerLeave={() => soon(false)}
          >
            {children}
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}
const isSidebarRight = () => document.documentElement.dataset.sidebar === "right";

/** Every page, as a narrow strip of icons beside the server list. */
/** Locking ends the sessions. Who points at the button should know. */
const lockLabel = (sessions: number) =>
  sessions === 0
    ? "Lock vault"
    : `Lock vault and close ${sessions} ${sessions === 1 ? "session" : "sessions"}`;

export function NavRail({
  view,
  mascotUrl,
  sessionCount,
  start = false,
  onShowList,
  onView,
  onLock,
}: {
  view: View;
  mascotUrl?: string;
  sessionCount: number;
  /** There is a start page of its own to go back to. */
  start?: boolean;
  /** Set while the server list is hidden. */
  onShowList?: () => void;
  onView: (v: View) => void;
  onLock: () => void;
}) {
  const item = (r: NavItem) => (
    <button
      key={r.view}
      type="button"
      className="rail-btn"
      aria-label={r.label}
      aria-current={view === r.view ? "page" : undefined}
      title={r.label}
      onClick={() => onView(r.view)}
    >
      {view === r.view && <Marker className="rail-mark" />}
      {r.icon}
      <span className="sr-only">{r.label}</span>
      {r.view === "terminal" && sessionCount > 0 && (
        <span className="rail-count">{sessionCount}</span>
      )}
    </button>
  );
  return (
    <nav className="rail" aria-label="Main">
      {/* Room for the macOS traffic lights; drags the window. Hidden elsewhere. */}
      <div className="titlebar-drag" data-tauri-drag-region aria-hidden="true" />
      <MascotBadge mascotUrl={mascotUrl} size="sm" />
      {onShowList && <SidebarToggle open={false} onToggle={onShowList} />}
      {start && item({ view: "start", label: "Start", icon: <House size={16} /> })}
      {NAV.map(item)}
      <span className="spacer" />
      {NAV_BOTTOM.map(item)}
      <button
        type="button"
        className="rail-btn"
        aria-label="Lock vault"
        title={`${lockLabel(sessionCount)} (${shortcutLabel("lock")})`}
        onClick={onLock}
      >
        <Lock size={16} />
      </button>
    </nav>
  );
}

/** One bar on top; everything else belongs to the terminal. */
export function TopBar({
  view,
  mascotUrl,
  tabs,
  onShowList,
  onView,
  onPalette,
  onLock,
}: {
  view: View;
  mascotUrl?: string;
  /** The tab strip, once there are sessions. */
  tabs: ReactNode;
  onShowList: () => void;
  onView: (v: View) => void;
  onPalette: () => void;
  onLock: () => void;
}) {
  return (
    <div className="topbar" data-tauri-drag-region>
      <button
        type="button"
        className="topbar-home"
        aria-label="Start page"
        aria-current={view === "start" ? "page" : undefined}
        title="Start page"
        onClick={() => onView("start")}
      >
        <MascotBadge mascotUrl={mascotUrl} size="sm" />
      </button>
      <SidebarToggle open={false} onToggle={onShowList} />
      <InTurn waiting={<span className="spacer" data-tauri-drag-region />}>
        {tabs || <span className="spacer" data-tauri-drag-region />}
      </InTurn>
      <InTurn>
        <button
          type="button"
          className="topbar-search"
          aria-label="Command palette"
          onClick={onPalette}
        >
          <Search size={14} aria-hidden="true" /> Search
          <kbd className="kbd">{shortcutLabel("palette")}</kbd>
        </button>
        <Menu
          label="All pages"
          icon={<MenuIcon size={16} />}
          items={[
            ...[...NAV, ...NAV_BOTTOM].map((n) => ({
              id: n.view,
              label: n.label,
              icon: n.icon,
              current: n.view === view,
              run: () => onView(n.view),
            })),
            { id: "lock", label: "Lock vault", icon: <Lock size={16} />, run: onLock },
          ]}
        />
      </InTurn>
    </div>
  );
}

/** What acts on the terminals as a whole. */
export function PaneTools({
  count,
  zoomed,
  broadcast,
  onSplit,
  onZoom,
  onArrange,
  onMove,
  onHide,
  onBroadcast,
  onZen,
}: {
  /** Panels on screen. */
  count: number;
  zoomed: boolean;
  broadcast: boolean;
  onSplit: (dir: SplitDir) => void;
  onZoom: () => void;
  onArrange: (kind: Arrangement) => void;
  onMove: () => void;
  onHide: () => void;
  onBroadcast: () => void;
  onZen: () => void;
}) {
  const full = count >= MAX_PANES;
  return (
    <div className="tabstrip-tools">
      <IconButton
        label="Split right"
        shortcut={shortcutLabel("split")}
        disabled={full}
        onClick={() => onSplit("row")}
      >
        <Columns2 size={16} />
      </IconButton>
      <IconButton
        label="Split down"
        shortcut={shortcutLabel("splitDown")}
        disabled={full}
        onClick={() => onSplit("column")}
      >
        <Rows2 size={16} />
      </IconButton>
      {count > 1 && (
        <InTurn>
          <Menu
            label="Panels"
            icon={<LayoutGrid size={16} />}
            items={[
              {
                id: "zoom",
                label: zoomed ? "Show all panels" : "Zoom this panel",
                icon: zoomed ? <Minimize2 size={16} /> : <Maximize2 size={16} />,
                run: onZoom,
              },
              { id: "move", label: "Swap with the next", icon: <Repeat2 size={16} />, run: onMove },
              { id: "hide", label: "Hide this panel", icon: <EyeOff size={16} />, run: onHide },
              {
                id: "columns",
                label: "Side by side",
                icon: <Columns2 size={16} />,
                run: () => onArrange("columns"),
              },
              {
                id: "rows",
                label: "Stacked",
                icon: <Rows2 size={16} />,
                run: () => onArrange("rows"),
              },
              {
                id: "grid",
                label: "Grid",
                icon: <LayoutGrid size={16} />,
                run: () => onArrange("grid"),
              },
              {
                id: "main",
                label: "One large, others beside",
                icon: <PanelLeft size={16} />,
                run: () => onArrange("main"),
              },
            ]}
          />
        </InTurn>
      )}
      {count > 1 && !zoomed && (
        <IconButton
          label={broadcast ? "Stop broadcasting input" : "Broadcast input to all panels"}
          active={broadcast}
          className={broadcast ? "is-danger" : ""}
          onClick={onBroadcast}
        >
          <Radio size={16} />
        </IconButton>
      )}
      <IconButton label="Zen mode" shortcut={shortcutLabel("zen")} onClick={onZen}>
        <Maximize2 size={16} />
      </IconButton>
    </div>
  );
}

interface TabStripProps {
  tabs: SessionTabState[];
  hostColors?: Readonly<Record<string, HostColor>>;
  focusedId: string | null;
  inTerminalView: boolean;
  activity: ReadonlyMap<string, SessionActivity>;
  tools: ReactNode;
  onSelect: (id: string) => void;
  onClose: (tab: SessionTabState) => void;
  onNew: () => void;
  /** New order of tab ids after a drag or Alt+Shift+Arrow. */
  onReorder: (ids: string[]) => void;
  /** A custom tab name, or null to go back to the host's name. */
  onRename: (id: string, title: string | null) => void;
}

export const tabLabel = (t: SessionTabState) => t.customTitle || t.title;
/** What the shell reports beside its own "user@host:", which is mostly the folder. */
export const folderOf = (t: SessionTabState) => t.remoteTitle?.replace(/^\S+@\S+:\s*/, "") ?? "";
/**
 * Beside the server's name, where repeating it says nothing: what the shell reports, or a number.
 * Both if several of its sessions report the same, or five rows would just say "~".
 */
export const sessionLabel = (t: SessionTabState, index: number, all: SessionTabState[] = []) => {
  if (t.customTitle) return t.customTitle;
  const where = folderOf(t);
  const number = t.number ?? index + 1;
  if (!where) return `Session ${number}`;
  const same = all.some((o) => o !== t && !o.customTitle && folderOf(o) === where);
  return same ? `${number} · ${where}` : where;
};

export function TabStrip({
  tabs,
  focusedId,
  inTerminalView,
  activity,
  tools,
  onSelect,
  onClose,
  onNew,
  onReorder,
  onRename,
  hostColors = {},
}: TabStripProps) {
  const [editing, setEditing] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const move = (id: string, by: number) => {
    const ids = tabs.map((t) => t.id);
    const from = ids.indexOf(id);
    const to = from + by;
    if (from < 0 || to < 0 || to >= ids.length) return;
    ids.splice(to, 0, ...ids.splice(from, 1));
    onReorder(ids);
    // Keep focus on the tab that moved, wherever it lands.
    requestAnimationFrame(() =>
      listRef.current?.querySelector<HTMLElement>(`[data-tab-id="${id}"] [role="tab"]`)?.focus(),
    );
  };
  return (
    <div className="tabstrip">
      <Reorder.Group
        as="div"
        axis="x"
        ref={listRef}
        className="tabs"
        role="tablist"
        aria-label="Open sessions"
        values={tabs}
        onReorder={(next: SessionTabState[]) => onReorder(next.map((t) => t.id))}
      >
        <AnimatePresence initial={false} mode="popLayout">
          {tabs.map((t, i) => {
            const selected = inTerminalView && t.id === focusedId;
            const act = activity.get(t.id) ?? "connected";
            const name = tabLabel(t);
            return (
              <Reorder.Item
                as="div"
                key={t.id}
                value={t}
                data-tab-id={t.id}
                data-color={t.hostId ? hostColors[t.hostId] : undefined}
                {...envAttributes(t.environment)}
                // Motion gives reorder items their own roving tabindex. Inside a tablist the
                // tab button is the keyboard stop (Alt+Shift+Arrow moves it), so the wrapper
                // must not be focusable at all; undefined drops the attribute.
                tabIndex={undefined}
                className={`tab${selected ? " is-active" : ""}${t.isProd ? " is-prod" : ""}`}
                initial={{ opacity: 0, scale: 0.94 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.94 }}
                transition={GLIDE}
                whileDrag={{ scale: 1.03, zIndex: 2 }}
                onAuxClick={(e) => {
                  if (e.button === 1) onClose(t);
                }}
              >
                {editing === t.id ? (
                  <TabRename
                    initial={name}
                    onDone={(value) => {
                      setEditing(null);
                      if (value !== null) onRename(t.id, value.trim() || null);
                    }}
                  />
                ) : (
                  <button
                    type="button"
                    role="tab"
                    aria-selected={selected}
                    title={`${t.subtitle ?? t.title}${i < 9 ? `  (Ctrl+${i + 1})` : ""}. Double-click to rename.`}
                    aria-keyshortcuts="Delete F2 Alt+Shift+ArrowLeft Alt+Shift+ArrowRight"
                    onClick={() => onSelect(t.id)}
                    onDoubleClick={() => setEditing(t.id)}
                    onKeyDown={(e) => {
                      if (e.key === "Delete") {
                        e.preventDefault();
                        onClose(t);
                      } else if (e.key === "F2") {
                        e.preventDefault();
                        setEditing(t.id);
                      } else if (
                        e.altKey &&
                        e.shiftKey &&
                        (e.key === "ArrowLeft" || e.key === "ArrowRight")
                      ) {
                        e.preventDefault();
                        move(t.id, e.key === "ArrowLeft" ? -1 : 1);
                      }
                    }}
                  >
                    <span className={`activity-dot act-${act}`} aria-hidden="true" />
                    {t.isProd && (
                      <TriangleAlert size={12} className="tab-prod-ic" aria-label="production" />
                    )}
                    <span className="tab-title">{name}</span>
                  </button>
                )}
                {/* Mouse affordance; keyboard users press Delete on the tab or the close-tab shortcut. */}
                <button
                  type="button"
                  className="tab-close"
                  tabIndex={-1}
                  aria-hidden="true"
                  title={`Close (${shortcutLabel("closeTab")})`}
                  onClick={() => onClose(t)}
                >
                  <X size={13} />
                </button>
              </Reorder.Item>
            );
          })}
        </AnimatePresence>
      </Reorder.Group>
      <IconButton label="New connection" shortcut={shortcutLabel("newConnection")} onClick={onNew}>
        <Plus size={16} />
      </IconButton>
      {/* Empty strip space moves the window, like a native title bar (Tauri only; inert in the browser). */}
      <span className="spacer" data-tauri-drag-region />
      {tools}
    </div>
  );
}

export function StatusBar({
  focused,
  sessionCount,
  onShortcuts,
}: {
  focused: SessionTabState | null;
  sessionCount: number;
  onShortcuts?: () => void;
}) {
  const [showSafety, setShowSafety] = useState(false);
  const wait = useSyncExternalStore(onLatency, () => (focused ? latencyOf(focused.id) : null));

  return (
    <>
      <footer
        className={`statusbar${focused?.isProd ? " is-protected" : ""}`}
        {...envAttributes(focused?.environment)}
      >
        {focused?.environment && <EnvPill env={focused.environment} />}
        <span className="sb-item">
          {sessionCount} session{sessionCount === 1 ? "" : "s"}
        </span>
        {focused && !focused.disconnectedReason && (
          <button
            type="button"
            className="sb-btn sb-key"
            title="How this connection is protected"
            onClick={() => setShowSafety(true)}
          >
            <ShieldCheck size={12} aria-hidden="true" />
            <span>Host key verified</span>
            <span className="mono">{shortFingerprint(focused.hostFingerprint)}</span>
          </button>
        )}
        {wait !== null && !focused?.disconnectedReason && (
          <span
            className="sb-item sb-slow"
            title="Time from a key to the server's answer. Wi-Fi is the usual reason."
          >
            <Timer size={12} aria-hidden="true" /> Slow connection <b>{wait} ms</b>
          </span>
        )}
        <span className="spacer" />
        {onShortcuts && (
          <button
            type="button"
            className="sb-btn"
            title="Keyboard shortcuts (?)"
            onClick={onShortcuts}
          >
            <Keyboard size={11} aria-hidden="true" /> Shortcuts
          </button>
        )}
      </footer>
      {/* Outside, or it takes over the small text on one line. */}
      {showSafety && focused && <SafetyDialog tab={focused} onClose={() => setShowSafety(false)} />}
    </>
  );
}

export function ShortcutsModal({ onClose }: { onClose: () => void }) {
  const groups = [
    {
      title: "Navigation",
      rows: [
        { label: "Command palette & quick connect", keys: shortcutLabel("palette") },
        { label: "New connection", keys: shortcutLabel("newConnection") },
        { label: "Show or hide the sidebar", keys: shortcutLabel("list") },
        { label: "Toggle Zen mode", keys: shortcutLabel("zen") },
        { label: "Compose a command", keys: shortcutLabel("compose") },
        { label: "Lock vault", keys: shortcutLabel("lock") },
      ],
    },
    {
      title: "Terminals & splits",
      rows: [
        { label: "Split right", keys: shortcutLabel("split") },
        { label: "Split down", keys: shortcutLabel("splitDown") },
        {
          label: "Next or previous panel",
          keys: `${shortcutLabel("nextPane")} / ${shortcutLabel("prevPane")}`,
        },
        { label: "Zoom the panel", keys: shortcutLabel("zoomPane") },
        { label: "Find in terminal", keys: shortcutLabel("find") },
        { label: "Clear the scrollback", keys: shortcutLabel("clear") },
        { label: "Previous or next command", keys: isMac ? "⌘↑ / ⌘↓" : "Ctrl+Shift+↑ / ↓" },
        { label: "Copy selection", keys: shortcutLabel("copy") },
        { label: "Paste", keys: isMac ? "⌘V" : "Ctrl+Shift+V" },
        { label: "Close active tab", keys: shortcutLabel("closeTab") },
      ],
    },
    {
      title: "Tabs",
      rows: [
        { label: "Jump to tab 1–9, outside a terminal", keys: "Ctrl+1–9" },
        { label: "Rename focused tab", keys: "F2 or Double-click" },
        { label: "Reorder tabs left / right", keys: "Alt+Shift+← / →" },
      ],
    },
  ];
  return (
    <Modal title="Keyboard shortcuts" onClose={onClose}>
      <div className="shortcuts-grid">
        {groups.map((g) => (
          <section key={g.title} className="shortcuts-group">
            <h3>{g.title}</h3>
            <ul>
              {g.rows.map((r) => (
                <li key={r.label}>
                  <span>{r.label}</span>
                  <kbd className="kbd">{r.keys}</kbd>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </Modal>
  );
}

function shortFingerprint(fp: string): string {
  const [algo, rest] = fp.includes(":")
    ? [fp.slice(0, fp.indexOf(":") + 1), fp.slice(fp.indexOf(":") + 1)]
    : ["", fp];
  return rest.length > 14 ? `${algo}${rest.slice(0, 10)}…` : fp;
}

export function TabRename({
  initial,
  onDone,
}: {
  initial: string;
  onDone: (v: string | null) => void;
}) {
  const done = useRef(false);
  const finish = (v: string | null) => {
    if (done.current) return;
    done.current = true;
    onDone(v);
  };
  return (
    <input
      className="tab-rename"
      aria-label="Tab name"
      defaultValue={initial}
      maxLength={60}
      // biome-ignore lint/a11y/noAutofocus: the field appears because the user asked to rename.
      autoFocus
      onFocus={(e) => e.currentTarget.select()}
      onKeyDown={(e) => {
        if (e.key === "Enter") finish(e.currentTarget.value);
        else if (e.key === "Escape") finish(null);
      }}
      onBlur={(e) => finish(e.currentTarget.value)}
    />
  );
}
