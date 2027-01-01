import {
  ArrowLeftRight,
  Code,
  Columns2,
  FileDown,
  FolderPlus,
  FolderTree,
  History,
  Info,
  Keyboard,
  KeyRound,
  Layers,
  Lock,
  Maximize2,
  Minimize2,
  Moon,
  Palette,
  PanelLeft,
  Play,
  Plus,
  Puzzle,
  RotateCcw,
  Rows2,
  SendHorizontal,
  Server,
  Settings2,
  SquareTerminal,
  Sun,
  Vault,
  Wrench,
  X,
} from "lucide-react";
import { MotionConfig } from "motion/react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { type BackendClient, createDefaultClient } from "./api/client";
import { APP_NAME } from "./brand";
import type { AppearanceTab } from "./components/AppearanceView";
import { AuthPromptDialog } from "./components/AuthPromptDialog";
import { CommandPalette, type PaletteCommand } from "./components/CommandPalette";
import { ComposeBar } from "./components/ComposeBar";
import { type ConnectAttempt, ConnectTimeline } from "./components/ConnectTimeline";
import { ContextMenu } from "./components/ContextMenu";
import { Fallback } from "./components/Fallback";
import { GroupPanel } from "./components/GroupPanel";
import { Home } from "./components/Home";
import { HostEditorPanel } from "./components/HostEditorPanel";
import { HostKeyDialog } from "./components/HostKeyDialog";
import type { HostLinks } from "./components/HostParts";
import { HostsView } from "./components/HostsView";
import { ImportFollowUp } from "./components/ImportFollowUp";
import { InTurn, later } from "./components/later";
import { MessageDialog } from "./components/MessageDialog";
import { NetworkDialog } from "./components/NetworkDialog";
import { OnboardingView } from "./components/OnboardingView";
import { OpeningPane } from "./components/OpeningPane";
import { OtherAppDialog } from "./components/OtherAppDialog";
import { PaneBar } from "./components/PaneBar";
import type { Stop } from "./components/Route";
import { HostIcons } from "./components/ServerIcon";
import {
  Launcher,
  PanelHandle,
  ServerDetails,
  ServerHeader,
  type ServerSection,
  ServerTree,
} from "./components/Servers";
import {
  NavRail,
  PaneTools,
  ShortcutsModal,
  SidebarPeek,
  StatusBar,
  TabStrip,
  TopBar,
  type View,
} from "./components/Shell";
import { recentFirst, StartPage } from "./components/StartPage";
import type { SessionActivity, SessionTabState } from "./components/TerminalTab";
import { ToastRegion, useToasts } from "./components/Toasts";
import { UnlockView } from "./components/UnlockView";
import { UnsentCopies } from "./components/UnsentCopies";
import { ConfirmDialog, errorText, IconButton, Modal, Spinner } from "./components/ui";
import { VaultsDialog } from "./components/VaultsDialog";
import { WorkspaceDialog } from "./components/WorkspaceDialog";
import { atChosenAddress } from "./lib/addresses";
import { afterConnect } from "./lib/afterConnect";
import { announcedKeys } from "./lib/announcedKeys";
import { installArrowKeys } from "./lib/arrowKeys";
import { useAutoSync } from "./lib/autoSync";
import { type CommandDone, doneText, failed, worthTelling } from "./lib/commandDone";
import { holdBack } from "./lib/danger";
import { type Entity, reachPort } from "./lib/entities";
import { installFieldErrors } from "./lib/fieldErrors";
import { ensureFont, importLegacyFont } from "./lib/fonts";
import { findGraphicsChip } from "./lib/graphics";
import { completeHosts } from "./lib/groups";
import { formatAgo } from "./lib/hostColor";
import { FILES_WIDTH, type Layout, tabsOnTop } from "./lib/layout";
import {
  LINE_NAMES,
  legibleAccent,
  legibleLines,
  legibleTheme,
  lightnessLimit,
} from "./lib/legible";
import { modalHasFocus } from "./lib/modal";
import {
  ACORN,
  motionOn,
  movePanels,
  noteSoon,
  type Rect,
  slideSidebar,
  takeTile,
  whenSettled,
} from "./lib/motion";
import { fullName, nextNumber } from "./lib/sessions";
import { Commands } from "./lib/standing";
import { isAddressOf } from "./lib/syncServer";
import { terminalName } from "./lib/terminals";
import { installTooltips } from "./lib/tooltip";
import { type Break, LOST, stopAsking, whereItBroke } from "./lib/trip";
import { jumpsOf } from "./lib/ways";

const TerminalTab = later(() => import("./components/TerminalTab").then((m) => m.TerminalTab));
const AppearanceView = later(() =>
  import("./components/AppearanceView").then((m) => m.AppearanceView),
);
const ExtensionsView = later(() =>
  import("./components/ExtensionsView").then((m) => m.ExtensionsView),
);
const KeychainView = later(() => import("./components/KeychainView").then((m) => m.KeychainView));
const SftpView = later(() => import("./components/SftpView").then((m) => m.SftpView));
const SnippetsView = later(() => import("./components/SnippetsView").then((m) => m.SnippetsView));
const ToolsPanel = later(() => import("./components/ToolsPanel").then((m) => m.ToolsPanel));
const TunnelsView = later(() => import("./components/TunnelsView").then((m) => m.TunnelsView));
const VaultView = later(() => import("./components/VaultView").then((m) => m.VaultView));
/** Without a question, and at all. Each session costs memory, here and on the server. */
const OPEN_UNASKED = 8;
const OPEN_AT_MOST = 30;
/** In place of a tab, for questions that come up while a host switches to a key. */
const TO_KEY = "to-key";
/** Settings that people look for by name. */
const SETTINGS: ReadonlyArray<
  [id: string, label: string, where: View, keywords: string, element: string]
> = [
  [
    "font",
    "Text size and fonts",
    "appearance",
    "zoom bigger letters terminal font settings",
    "set-font",
  ],
  [
    "pictures",
    "Pictures in the terminal",
    "appearance",
    "images sixel iterm chafa yazi",
    "set-pictures",
  ],
  ["backup", "Back up or restore the vault", "vault", "export save copy file", "backup-title"],
  ["sync", "Sync with other computers", "vault", "folder server devices self-host", "sync-title"],
  [
    "autolock",
    "When the vault locks",
    "vault",
    "auto lock timeout minutes idle screen",
    "lock-title",
  ],
  ["password", "Change the master password", "vault", "recovery key", "password-title"],
  ["agent", "SSH agent", "vault", "ssh-agent keys forward socket", "agent-title"],
  ["new-key", "Create an SSH key", "keychain", "generate key ed25519 public", "create-key"],
  ["host-keys", "Trusted host keys", "keychain", "known hosts fingerprint", "kh-title"],
];
/** Fetched one after the other once the app is at rest, so that each opens at once. */
const PAGES = [
  TerminalTab,
  SftpView,
  AppearanceView,
  SnippetsView,
  KeychainView,
  VaultView,
  TunnelsView,
  ExtensionsView,
  ToolsPanel,
];

import { ToKeyDialog } from "./components/ToKeyDialog";
import { isProtected } from "./lib/environment";
import { goToSetting } from "./lib/goToSetting";
import { DEFAULT_STYLE, readableOn, UI_FONTS } from "./lib/look";
import {
  arrange,
  type Box,
  dropPane,
  MAX_PANES,
  mapPanes,
  type PaneTree,
  paneIds,
  place,
  type Seam,
  type SplitDir,
  setRatio,
  showIn,
  splitPane,
  stepPane,
  swapPanes,
} from "./lib/panes";
import { usesOverlayTitleBar } from "./lib/platform";
import { nextReconnect, type ReconnectState } from "./lib/reconnect";
import {
  DEFAULT_SETTINGS,
  loadSettings,
  loadUiPrefs,
  saveSettings,
  saveUiPrefs,
  type UiPrefs,
  type Workspace,
} from "./lib/settings";
import { matchShortcut, shortcutLabel } from "./lib/shortcuts";
import { forgetCommands, pastCommands, rememberedAs } from "./lib/suggest";
import { TERMINAL_ACTION, type TerminalAction } from "./lib/terminalAction";
import { inTurn } from "./lib/turns";
import {
  type AuthPrompt,
  type ConnectResult,
  type CredentialSummary,
  type GroupInput,
  type GroupSummary,
  type HostInput,
  type HostKeyIssue,
  type HostSummary,
  hexToRgb,
  type ImportReport,
  type NewCredentialInput,
  rgbToHex,
  type SnippetSummary,
  type TerminalEvent,
  type TerminalSettings,
  type UnsentCopy,
  type VaultStatus,
} from "./types";

interface Props {
  client?: BackendClient;
}

const stopHosts = (way: readonly Stop[]) =>
  way.map(({ host }) => ({ hostname: host?.hostname, port: host?.port }));

type PendingConnect = { kind: "host"; host: HostSummary } | { kind: "quick"; target: string };

/** A connection being made for a tab. */
type Opening = SplitAt & { tabId: string; title: string; host?: HostSummary };

interface Run {
  /** Nobody waits for it any more: cancelled, or the vault was locked. */
  stopped: boolean;
  /** The shell ended before its tab was there to show it. */
  ended?: { reason: string; lost: boolean };
  /** The way it takes, with the server at its end. */
  way: Stop[];
  /** So many stops of it have answered: they asked something. */
  answered: number;
}

/** A host key somebody has to look at, and what to try again once it is trusted. */
interface KeyQuestion {
  issue: HostKeyIssue;
  pending: PendingConnect | { kind: "tab"; tabId: string };
}

/** Where a new session goes: beside the panel of session `at`. */
type SplitAt = { dir: SplitDir; at: string | null };

const UI_THEME_VARS = [
  "--bg-canvas",
  "--bg-surface",
  "--bg-elevated",
  "--border",
  "--text-primary",
  "--text-muted",
  "--accent",
  "--danger",
  "--text-faint",
  "--field-border",
  "--ok",
  "--warn",
  "--info",
  "--violet",
  "--own-limit",
] as const;

const ACTIVITY_WINDOW_MS = 1200;
const REDRAW_MS = 600;
const ACTIVITY_REFRESH_MS = 300;
const TOUCH_THROTTLE_MS = 15_000;
const LOCK_POLL_MS = 30_000;

function isBrowserPreview(injected?: BackendClient): boolean {
  if (injected) return false;
  return (
    typeof window !== "undefined" &&
    (!("__TAURI_INTERNALS__" in window) ||
      new URLSearchParams(window.location.search).get("demo") === "1")
  );
}

function canCrossFade(level: TerminalSettings["animationLevel"]): boolean {
  return (
    typeof document !== "undefined" &&
    level !== "off" &&
    !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
  );
}

const attemptIdOf = (p: PendingConnect) => (p.kind === "host" ? p.host.id : `quick:${p.target}`);

const endReason = (ev: Extract<TerminalEvent, { type: "closed" | "exit" }>) =>
  ev.type === "closed" ? ev.reason : `exited with code ${ev.code}`;

/** Once the page shows what was asked for, typing goes on in the terminal. */
function backToTyping() {
  requestAnimationFrame(() => {
    if (!modalHasFocus()) focusTerminal();
  });
}

function focusTerminal() {
  document.querySelector<HTMLElement>(".pane.is-focused .xterm-helper-textarea")?.focus();
}

export function App({ client: injectedClient }: Props) {
  const [resolvedClient, setResolvedClient] = useState<BackendClient | null>(
    () => injectedClient ?? (isBrowserPreview(injectedClient) ? null : createDefaultClient()),
  );

  useEffect(() => {
    if (resolvedClient) return;
    let active = true;
    void import("./api/demoClient").then(({ DemoBackendClient, seedDemoUiPrefs }) => {
      if (!active) return;
      seedDemoUiPrefs();
      setResolvedClient(new DemoBackendClient());
    });
    return () => {
      active = false;
    };
  }, [resolvedClient]);

  if (!resolvedClient) {
    return (
      <div className="boot-screen">
        <Spinner />
      </div>
    );
  }
  return <AppShell client={resolvedClient} />;
}

function AppShell({ client }: { client: BackendClient }) {
  const [overlayTitleBar] = useState(() => usesOverlayTitleBar());
  const { toasts, notify, dismiss } = useToasts();

  const [vault, setVault] = useState<VaultStatus | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [prefs, setPrefsState] = useState<UiPrefs>(() => loadUiPrefs());
  /** As they are in the vault. Only the form needs these: `hosts` have what their groups add. */
  const [savedHosts, setSavedHosts] = useState<HostSummary[]>([]);
  const [groups, setGroups] = useState<GroupSummary[]>([]);
  const [credentials, setCredentials] = useState<CredentialSummary[]>([]);
  const hosts = useMemo(
    () => atChosenAddress(completeHosts(savedHosts, groups, credentials), prefs.hostAddresses),
    [savedHosts, groups, credentials, prefs.hostAddresses],
  );
  const savedOf = (host: HostSummary) =>
    savedHosts.find((h) => h.id === host.id && h.revision === host.revision) ?? host;
  const hostsRef = useRef(hosts);
  hostsRef.current = hosts;
  const [snippets, setSnippets] = useState<SnippetSummary[]>([]);
  /** Snippets that can be suggested while typing: whole commands on one line. */
  const oneLiners = useMemo(
    () => snippets.filter((s) => s.placeholders.length === 0).map((s) => s.command.trim()),
    [snippets],
  );
  const [settings, setSettingsState] = useState<TerminalSettings>(() => loadSettings());

  const [view, setView] = useState<View>("start");
  /** The next visit to Appearance opens here. `asked` counts: the page may show another tab by now, and be asked for this one again. */
  const [appearance, setAppearance] = useState({ tab: "looks" as AppearanceTab, asked: 0 });
  const setAppearanceTab = useCallback(
    (tab: AppearanceTab) => setAppearance((a) => ({ tab, asked: a.asked + 1 })),
    [],
  );
  useEffect(() => {
    if (view !== "appearance") setAppearanceTab("looks");
  }, [view, setAppearanceTab]);
  const [tabs, setTabs] = useState<SessionTabState[]>([]);
  const [panes, setPanes] = useState<PaneTree | null>(null);
  /** Splits whose connection isn't there yet. They have a place on screen, but are no session. */
  const [openings, setOpenings] = useState<Opening[]>([]);
  /** One panel fills the area; the others keep running. */
  const [zoomed, setZoomed] = useState(false);
  const [focusedId, setFocusedId] = useState<string | null>(null);
  /** The panels that share input, as they were when it was turned on. */
  const [broadcastTo, setBroadcastTo] = useState<string | null>(null);
  const [confirmBroadcast, setConfirmBroadcast] = useState(false);
  const [zen, setZen] = useState(false);
  /** The server whose page shows while none of its sessions does. */
  const [serverId, setServerId] = useState<string | null>(null);
  const [filesBeside, setFilesBeside] = useState(false);
  const [findSignal, setFindSignal] = useState(0);
  /** What the shells run, for the lists that sort by it. */
  const [running] = useState(() => new Commands());
  const [activity, setActivity] = useState<Map<string, SessionActivity>>(new Map());

  const [unsentCopies, setUnsentCopies] = useState<UnsentCopy[] | null>(null);
  /** What a new host starts with, typed on the empty Hosts page. */
  const [newAddress, setNewAddress] = useState<string>();
  /** The host that a new one starts as a copy of. */
  const [copiedHost, setCopiedHost] = useState<HostSummary>();
  const [editingGroup, setEditingGroup] = useState<GroupSummary | null | undefined>(undefined);
  const [editingHost, setEditingHost] = useState<HostSummary | null | undefined>(undefined);
  const [toolsOpen, setToolsOpen] = useState(false);
  const [toolsView, setToolsView] = useState<string | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  /** One is asked at a time; the others wait. */
  const [keyQuestions, setKeyQuestions] = useState<KeyQuestion[]>([]);
  /** A snippet that would do damage, waiting for a yes. */
  const [riskyRun, setRiskyRun] = useState<{
    title: string;
    why: string;
    answer: (yes: boolean) => void;
  } | null>(null);
  const [toKey, setToKey] = useState<{ host: HostSummary; closed: () => void } | null>(null);
  const [authPrompts, setAuthPrompts] = useState<{ tabId: string; prompt: AuthPrompt }[]>([]);
  const [importReport, setImportReport] = useState<ImportReport | null>(null);
  const [findingDevices, setFindingDevices] = useState(false);
  const [readingMessage, setReadingMessage] = useState(false);
  const [choosingVault, setChoosingVault] = useState(false);
  const [importingOther, setImportingOther] = useState(false);
  useEffect(installTooltips, []);
  useEffect(installFieldErrors, []);
  useEffect(installArrowKeys, []);
  const [filesAt, setFilesAt] = useState<{ sessionId: string; path: string } | null>(null);
  const [composing, setComposing] = useState(false);
  const [closedTabs, setClosedTabs] = useState<SessionTabState[]>([]);
  /** Goes up when the user syncs by hand, which also restarts automatic sync after it stopped. */
  const [syncRound, setSyncRound] = useState(0);
  /** The connection being made right now, shown as a timeline in the workspace. */
  const [attempt, setAttempt] = useState<ConnectAttempt | null>(null);
  const attemptRef = useRef(attempt);
  attemptRef.current = attempt;
  const firstDataRef = useRef<Map<string, number>>(new Map());
  const [hostKeyBusy, setHostKeyBusy] = useState(false);
  const [connectingIds, setConnectingIds] = useState<Set<string>>(new Set());
  const [sftpSessionId, setSftpSessionId] = useState<string | null>(null);
  const restyleTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const [namingWorkspace, setNamingWorkspace] = useState(false);
  const [snippetRun, setSnippetRun] = useState<{
    id: string;
    nonce: number;
    showOnly?: boolean;
  } | null>(null);
  /** The snippet somebody is opening a terminal for. */
  const waitingSnippet = useRef<string | null>(null);
  // It counts for this visit of the page. Kept, it would run again at the next one.
  useEffect(() => {
    if (view !== "snippets") setSnippetRun(null);
    // These lead to a terminal. Whoever goes elsewhere has something else in mind.
    if (!["terminal", "hosts", "server", "start"].includes(view)) waitingSnippet.current = null;
  }, [view]);

  const listenersRef = useRef<Map<string, Set<(ev: TerminalEvent) => void>>>(new Map());
  const historyRef = useRef<Map<string, TerminalEvent[]>>(new Map());
  const lastDataRef = useRef<Map<string, number>>(new Map());
  /** By tab. A shell draws its prompt again for a new size, which is no work. */
  const resizedRef = useRef<Map<string, number>>(new Map());
  const bellRef = useRef<Set<string>>(new Set());
  /** The folder of each shell that says it, by tab. */
  const [folders, setFolders] = useState<ReadonlyMap<string, string>>(new Map());
  const handleFolder = useCallback(
    (id: string, path: string) => setFolders((f) => new Map(f).set(id, path)),
    [],
  );
  const activityTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const recomputeActivityRef = useRef<() => void>(() => {});
  const connectingRef = useRef<Set<string>>(new Set());
  const lastTouchRef = useRef(0);
  const tabSeqRef = useRef(1);
  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  /** Last known size of each session, so a new one starts at the right size. */
  const sizesRef = useRef<Map<string, [number, number]>>(new Map());
  const reconnectTimers = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
  /** The attempt under way per tab: never two at once, and it can be abandoned. */
  const attemptsRef = useRef<Map<string, Run>>(new Map());
  const closedIdsRef = useRef<Set<string>>(new Set());
  /** Goes up with every lock, so what was started before it knows to stop. */
  const lockRound = useRef(0);
  const seenPages = useRef(new Set<string>());
  const shownPage = useRef({ page: "", first: false });
  const reconnectRef = useRef<(tabId: string) => void>(() => {});
  const scheduleReconnectRef = useRef<(tabId: string, attempt: number) => void>(() => {});

  // ---------- settings & prefs ----------
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const updateSettings = useCallback(
    (updater: (prev: TerminalSettings) => TerminalSettings) => {
      const apply = () =>
        setSettingsState((prev) => {
          const next = updater(prev);
          if (!saveSettings(next))
            notify("Couldn't save appearance settings (storage full?)", "error");
          return next;
        });
      const prev = settingsRef.current;
      const next = updater(prev);
      const themeChanged =
        next.theme !== prev.theme ||
        next.uiTheme !== prev.uiTheme ||
        next.style?.sidebar !== prev.style?.sidebar;
      // Cross-fade the whole window when the theme changes, so it reads as one
      // change instead of every surface flipping separately.
      if (themeChanged && canCrossFade(next.animationLevel)) {
        // Not `startViewTransition`: WebKitGTK aborts the whole window on it when the
        // machine has no hardware compositing.
        const root = document.documentElement;
        root.classList.add("is-restyling");
        clearTimeout(restyleTimer.current);
        restyleTimer.current = setTimeout(() => root.classList.remove("is-restyling"), 300);
        apply();
      } else {
        apply();
      }
    },
    [notify],
  );
  const updatePrefs = useCallback((updater: (p: UiPrefs) => UiPrefs) => {
    setPrefsState((prev) => {
      const next = updater(prev);
      saveUiPrefs(next);
      return next;
    });
  }, []);

  const setLayout = useCallback(
    (change: Partial<Layout>) => updatePrefs((p) => ({ ...p, layout: { ...p.layout, ...change } })),
    [updatePrefs],
  );

  const shellRef = useRef<HTMLDivElement>(null);
  /** The hidden sidebar, shown for as long as the pointer is on it. */
  const [peek, setPeek] = useState(false);
  const toggleSidebar = useCallback(() => {
    const byButton = document.activeElement?.closest(".sidebar-toggle");
    setPeek(false);
    slideSidebar(shellRef.current, () =>
      flushSync(() =>
        updatePrefs((p) => ({ ...p, layout: { ...p.layout, list: !p.layout.list } })),
      ),
    );
    // The button that was pressed is gone. Its counterpart takes the focus.
    if (byButton) shellRef.current?.querySelector<HTMLElement>(".sidebar-toggle")?.focus();
  }, [updatePrefs]);
  const [headTools, setHeadTools] = useState<HTMLElement | null>(null);

  const hostIconUrls = useMemo(() => {
    const urls = new Map(prefs.icons.map((i) => [i.id, i.url]));
    return new Map(
      Object.entries(prefs.hostIcons).flatMap(([host, icon]) => {
        const url = urls.get(icon);
        return url ? [[host, url] as const] : [];
      }),
    );
  }, [prefs.icons, prefs.hostIcons]);

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.setAttribute("data-theme", settings.theme);
    root.setAttribute("data-motion", settings.animationLevel ?? "full");
    const ui = settings.uiTheme;
    const dark = settings.theme === "dark";
    const colours = ui && legibleTheme(ui, dark);
    const lines = ui && legibleLines(ui);
    for (const name of LINE_NAMES) {
      if (lines) root.style.setProperty(`--hc-${name}`, rgbToHex(lines[name]));
      else root.style.removeProperty(`--hc-${name}`);
    }
    if (ui && colours) {
      const map: Record<(typeof UI_THEME_VARS)[number], string> = {
        "--bg-canvas": rgbToHex(ui.background),
        "--bg-surface": rgbToHex(ui.surface),
        "--bg-elevated": rgbToHex(ui.surface_elevated),
        "--border": rgbToHex(ui.border),
        "--text-primary": rgbToHex(colours.text),
        "--text-muted": rgbToHex(colours.muted),
        "--accent": rgbToHex(colours.accent),
        "--danger": rgbToHex(colours.danger),
        "--text-faint": rgbToHex(colours.faint),
        "--field-border": rgbToHex(colours.edge),
        "--ok": rgbToHex(colours.ok),
        "--warn": rgbToHex(colours.warn),
        "--info": rgbToHex(colours.info),
        "--violet": rgbToHex(colours.violet),
        "--own-limit": lightnessLimit(ui, dark).toFixed(3),
      };
      for (const k of UI_THEME_VARS) root.style.setProperty(k, map[k]);
    } else {
      for (const k of UI_THEME_VARS) root.style.removeProperty(k);
    }
    const style = settings.style ?? DEFAULT_STYLE;
    const own = style.accent && hexToRgb(style.accent);
    const picked = own ? rgbToHex(legibleAccent(own, ui ?? null, dark)) : style.accent;
    const accent = picked ?? (colours ? rgbToHex(colours.accent) : null);
    if (picked) root.style.setProperty("--accent", picked);
    if (accent) root.style.setProperty("--on-accent", readableOn(accent));
    else root.style.removeProperty("--on-accent");
    root.style.setProperty("--radius", `${style.radius}px`);
    root.style.setProperty("--radius-sm", `${Math.round(style.radius * 0.67)}px`);
    root.style.setProperty("--radius-lg", `${Math.round(style.radius * 1.5)}px`);
    root.style.setProperty("--font-ui", settings.uiFontFamily || UI_FONTS[style.uiFont]);
    root.style.setProperty("--speed", String(settings.motionSpeed ?? 1));
    root.toggleAttribute("data-dim-panels", settings.dimPanels === true);
    root.style.setProperty("--ui-scale", String(settings.uiScale ?? 1));
    root.setAttribute("data-density", style.density);
    root.setAttribute("data-backdrop", style.backdrop);
    // Settings saved by an older version have no choice here.
    root.setAttribute("data-panels", style.panels ?? "solid");
    root.setAttribute("data-tabs", style.tabs);
    root.setAttribute("data-sidebar", style.sidebar);
  }, [
    settings.theme,
    settings.animationLevel,
    settings.uiTheme,
    settings.style,
    settings.uiScale,
    settings.uiFontFamily,
    settings.motionSpeed,
    settings.dimPanels,
  ]);

  // The page redraws itself when a font arrives. Only canvases have to ask, in TerminalTab.
  useEffect(() => {
    if (settings.uiFontFamily) void ensureFont(settings.uiFontFamily);
  }, [settings.uiFontFamily]);
  // Read before the first terminal or theme needs it.
  useEffect(() => {
    const soon = setTimeout(() => void ensureFont(settings.fontFamily), 600);
    return () => clearTimeout(soon);
  }, [settings.fontFamily]);

  useEffect(() => {
    let stop = () => {};
    const fetchNext = (i: number) => {
      stop = inTurn(() => {
        // Without it the page asks again when it is opened, and says what is wrong.
        void PAGES[i]?.load().then(
          () => fetchNext(i + 1),
          () => {},
        );
      });
    };
    const soon = setTimeout(() => fetchNext(0), 1200);
    return () => {
      clearTimeout(soon);
      stop();
    };
  }, []);

  const { customFontName, customFontUrl } = settings;
  useEffect(() => {
    if (!customFontUrl) return;
    void importLegacyFont(customFontName ?? "", customFontUrl).then((moved) => {
      if (!moved) notify("Your font file couldn't be read. Add it again in Appearance.", "error");
      updateSettings((s) => ({ ...s, customFontName: undefined, customFontUrl: undefined }));
    });
  }, [customFontName, customFontUrl, notify, updateSettings]);

  useEffect(() => {
    let el = document.getElementById("acorn-custom-css") as HTMLStyleElement | null;
    if (!el) {
      el = document.createElement("style");
      el.id = "acorn-custom-css";
      document.head.appendChild(el);
    }
    el.textContent = settings.customCss ?? "";
  }, [settings.customCss]);

  // ---------- vault ----------
  /** Nothing read yet, or why not. Without it, an unread vault would look like an empty one. */
  const [unread, setUnread] = useState<{ error: string | null } | null>({ error: null });
  const refreshVaultData = useCallback(async () => {
    const [h, g, c] = await Promise.all([
      client.listHosts(),
      client.listGroups(),
      client.listCredentials(),
    ]).catch((err) => {
      setUnread((u) => u && { error: errorText(err) });
      throw err;
    });
    setUnread(null);
    setSavedHosts(h);
    setGroups(g);
    setCredentials(c);
    if (client.listSnippets) {
      client
        .listSnippets()
        .then(setSnippets)
        .catch(() => {});
    }
  }, [client]);

  const readAgain = useCallback(() => {
    setUnread({ error: null });
    refreshVaultData().catch(() => {});
  }, [refreshVaultData]);

  useEffect(() => {
    let mounted = true;
    void findGraphicsChip(client);
    client
      .vaultStatus()
      .then(async (st) => {
        if (!mounted) return;
        setVault(st);
        if (st.unlocked) await refreshVaultData();
      })
      .catch((err) => mounted && setLoadError(errorText(err)));
    return () => {
      mounted = false;
    };
  }, [client, refreshVaultData]);

  const resetWorkspace = useCallback(() => {
    setClosedTabs([]);
    forgetCommands();
    setTabs([]);
    setPanes(null);
    setZoomed(false);
    setFocusedId(null);
    setBroadcastTo(null);
    setZen(false);
    setUnread({ error: null });
    setSavedHosts([]);
    setGroups([]);
    setCredentials([]);
    setSnippets([]);
    setSnippetRun(null);
    waitingSnippet.current = null;
    setEditingHost(undefined);
    setEditingGroup(undefined);
    setNewAddress(undefined);
    setCopiedHost(undefined);
    setKeyQuestions([]);
    setAuthPrompts([]);
    setToKey(null);
    setImportReport(null);
    setFindingDevices(false);
    setAttempt(null);
    setRiskyRun(null);
    setUnsentCopies(null);
    lockRound.current += 1;
    for (const run of attemptsRef.current.values()) run.stopped = true;
    attemptsRef.current.clear();
    connectingRef.current.clear();
    setConnectingIds(new Set());
    setPaletteOpen(false);
    setView("hosts");
    historyRef.current.clear();
    listenersRef.current.clear();
    firstDataRef.current.clear();
    lastDataRef.current.clear();
    bellRef.current.clear();
    sizesRef.current.clear();
    for (const id of reconnectTimers.current.values()) clearTimeout(id);
    reconnectTimers.current.clear();
  }, []);

  const unlocked = vault?.unlocked ?? false;
  useEffect(() => {
    if (!unlocked) return;
    client
      .editsUnsent?.()
      .then((copies) => {
        if (copies.length === 0) return;
        notify(
          copies.length === 1
            ? `Your changes to ${copies[0]?.name} never reached the server.`
            : `Your changes to ${copies.length} files never reached their servers.`,
          "keep",
          { action: { label: "Show files", run: () => setUnsentCopies(copies) } },
        );
      })
      .catch((err) => notify(errorText(err), "error"));
  }, [unlocked, client, notify]);

  const vaultItems = useMemo(
    () => [hosts, groups, credentials, snippets],
    [hosts, groups, credentials, snippets],
  );
  useAutoSync({
    client,
    folder: vault?.unlocked && prefs.autoSync ? prefs.syncFolder || null : null,
    server: vault?.unlocked && prefs.autoSync ? prefs.syncServer : null,
    restart: syncRound,
    changed: vaultItems,
    onReceived: () => void refreshVaultData(),
    notify,
  });

  /** What was open when the vault was locked. Only which hosts, and only in memory. */
  const lockedAway = useRef<string[]>([]);
  const rememberOpenRef = useRef(() => {});
  rememberOpenRef.current = () => {
    lockedAway.current = tabs.flatMap((t) => (t.hostId && !t.disconnectedReason ? [t.hostId] : []));
  };
  useEffect(() => {
    if (!unlocked || hosts.length === 0 || lockedAway.current.length === 0) return;
    const ids = lockedAway.current.splice(0);
    const open = ids.flatMap((id) => hosts.find((h) => h.id === id) ?? []);
    if (open.length === 0) return;
    notify(
      open.length === 1 ? "Locking closed 1 session." : `Locking closed ${open.length} sessions.`,
      "info",
      { action: { label: "Open again", run: () => void openHostsRef.current(open) } },
    );
  }, [unlocked, hosts, notify]);

  async function filesOn(h: HostSummary) {
    const open = tabs.find((t) => t.hostId === h.id && !t.disconnectedReason);
    const sid = open?.sessionId ?? (await connectHost(h));
    if (!sid) return;
    setSftpSessionId(sid);
    setView("sftp");
  }

  const handleLock = useCallback(async () => {
    rememberOpenRef.current();
    for (const t of tabs) void client.disconnectSession(t.sessionId).catch(() => {});
    resetWorkspace();
    try {
      const locked = await client.lockVault();
      takeTile(ACORN);
      setVault(locked);
    } catch (err) {
      notify(errorText(err), "error");
    }
  }, [client, tabs, resetWorkspace, notify]);

  useEffect(() => {
    void client.setAutoLock?.(prefs.lockMinutes, prefs.lockWithScreen).catch(() => {});
  }, [client, prefs.lockMinutes, prefs.lockWithScreen]);
  useEffect(() => {
    void client.chooseAddresses?.(prefs.hostAddresses).catch(() => {});
  }, [client, prefs.hostAddresses]);
  useEffect(() => {
    void client.chooseAgent?.(prefs.agentSocket).catch(() => {});
  }, [client, prefs.agentSocket]);

  // Notice when the backend locked by itself, so the page never shows stale, unusable data.
  useEffect(() => {
    if (!vault?.unlocked) return;
    const look = (why: string) => {
      client
        .vaultStatus()
        .then((st) => {
          if (st.unlocked) return;
          takeTile(ACORN);
          rememberOpenRef.current();
          resetWorkspace();
          setVault(st);
          notify(why);
        })
        .catch(() => {});
    };
    const id = setInterval(look, LOCK_POLL_MS, "Vault locked after inactivity or sleep");
    const withScreen = () => look("Vault locked with the screen");
    window.addEventListener("acorn:locked", withScreen);
    return () => {
      clearInterval(id);
      window.removeEventListener("acorn:locked", withScreen);
    };
  }, [client, vault?.unlocked, resetWorkspace, notify]);

  const touch = useCallback(() => {
    const now = Date.now();
    if (now - lastTouchRef.current < TOUCH_THROTTLE_MS) return;
    lastTouchRef.current = now;
    void client.touchActivity().catch(() => {});
  }, [client]);

  // ---------- terminal event bus ----------
  const subscribeTab = useCallback((tabId: string, listener: (ev: TerminalEvent) => void) => {
    let set = listenersRef.current.get(tabId);
    if (!set) {
      set = new Set();
      listenersRef.current.set(tabId, set);
    }
    set.add(listener);
    for (const ev of historyRef.current.get(tabId) ?? []) listener(ev);
    // Replay once: the terminal now owns the scrollback. Not before this commit is over,
    // because in development React mounts the terminal twice and the second one needs it too.
    queueMicrotask(() => historyRef.current.delete(tabId));
    return () => {
      set?.delete(listener);
    };
  }, []);

  /** Always the same function, so that it waits for its turn once, however much arrives. */
  const recomputeActivity = useCallback(() => recomputeActivityRef.current(), []);

  const dispatchTabEvent = useCallback(
    (tabId: string, ev: TerminalEvent) => {
      if (ev.type === "auth_prompt") {
        const { prompt } = ev;
        setAuthPrompts((prev) => [...prev.filter((p) => p.tabId !== tabId), { tabId, prompt }]);
        return;
      }
      if (ev.type === "host_keys_announced") {
        const hostId = tabsRef.current.find((t) => t.id === tabId)?.hostId;
        const host = hostsRef.current.find((h) => h.id === hostId);
        const [text, label, done] = announcedKeys({ ...ev, hostname: host?.label ?? ev.hostname });
        const answer = () =>
          client.takeAnnouncedKeys(ev.id).then(
            () => notify(done, "success"),
            (err) => notify(errorText(err), "error"),
          );
        notify(text, "info", { about: ev.hostname, action: { label, run: () => void answer() } });
        return;
      }
      if (ev.type === "host_key_revoked") {
        notify(
          `${ev.hostname} still has a host key that you revoked: ${ev.fingerprint}. Whoever has that key can pretend to be this server. Remove it there.`,
          "keep",
        );
        return;
      }
      const set = listenersRef.current.get(tabId);
      if (ev.type === "data") {
        // Each recompute may re-render the app; during a flood a few per second is plenty.
        const now = Date.now();
        const last = lastDataRef.current.get(tabId) ?? 0;
        const redraw = now - (resizedRef.current.get(tabId) ?? 0) < REDRAW_MS;
        if (!redraw && now - last > ACTIVITY_REFRESH_MS) {
          lastDataRef.current.set(tabId, now);
          noteSoon(recomputeActivity);
        }
        if (!firstDataRef.current.has(tabId)) {
          const at = Date.now();
          firstDataRef.current.set(tabId, at);
          noteSoon(() =>
            setTabs((prev) => prev.map((t) => (t.id === tabId ? { ...t, shellReadyAt: at } : t))),
          );
        }
        if (!set || set.size === 0) {
          const h = historyRef.current.get(tabId) ?? [];
          h.push(ev);
          historyRef.current.set(tabId, h);
        }
      }
      if (set) for (const fn of set) fn(ev);
      if (ev.type === "closed" || ev.type === "exit") {
        const reason = endReason(ev);

        setTabs((prev) =>
          prev.map((t) =>
            // The exit code says more than the "closed" that follows it.
            t.id === tabId
              ? {
                  ...t,
                  disconnectedReason: t.disconnectedReason ?? reason,
                  broken: ev.type === "closed" && ev.lost ? LOST : t.broken,
                }
              : t,
          ),
        );
        if (ev.type === "closed" && ev.lost && settingsRef.current.autoReconnect !== false)
          scheduleReconnectRef.current(tabId, 1);
      }
    },
    [client, notify, recomputeActivity],
  );

  // ---------- connect ----------
  /** Events of a connection being made. An end that comes too early is kept for its tab. */
  const eventsOf = useCallback(
    (tabId: string, run: Run) => (ev: TerminalEvent) => {
      if (run.stopped) {
        if (ev.type === "auth_prompt")
          void client.respondAuthPrompt(ev.prompt.promptId, null, false).catch(() => {});
        return;
      }
      if (ev.type === "auth_prompt") {
        const at = stopAsking(stopHosts(run.way), ev.prompt);
        if (at !== null && at >= run.answered) {
          const answered = at + 1;
          run.answered = answered;
          setAttempt((a) => (a?.tabId === tabId ? { ...a, answered } : a));
          setTabs((prev) =>
            prev.some((t) => t.id === tabId)
              ? prev.map((t) => (t.id === tabId ? { ...t, answered } : t))
              : prev,
          );
        }
      }
      const ends = ev.type === "closed" || ev.type === "exit";
      if (ends && attemptsRef.current.get(tabId) === run)
        run.ended = {
          reason: run.ended?.reason ?? endReason(ev),
          lost: ev.type === "closed" && ev.lost === true,
        };
      else dispatchTabEvent(tabId, ev);
    },
    [client, dispatchTabEvent],
  );
  const rememberRecent = useCallback(
    (hostId: string) =>
      updatePrefs((p) => ({
        ...p,
        recentHostIds: [hostId, ...p.recentHostIds.filter((x) => x !== hostId)].slice(0, 12),
        lastConnected: { ...p.lastConnected, [hostId]: Date.now() },
      })),
    [updatePrefs],
  );

  // Connections finish later than they start; use the panels as they are *now*.
  const focusedRef = useRef(focusedId);
  focusedRef.current = focusedId;
  const viewRef = useRef(view);
  viewRef.current = view;
  /** Only a terminal has zen mode. Any other page would be left without its navigation. */
  const inZen = zen && view === "terminal" && tabs.length > 0;
  const inZenRef = useRef(inZen);
  inZenRef.current = inZen;
  const toggleZen = useCallback(() => {
    const on = !inZenRef.current;
    setZen(on);
    if (on) setView("terminal");
    backToTyping();
  }, []);
  useEffect(() => {
    if (tabs.length === 0) setZen(false);
  }, [tabs.length]);
  const openTab = useCallback(
    (tab: SessionTabState, split?: SplitAt) => {
      setTabs((prev) => [...prev, { ...tab, number: nextNumber(prev, tab) }]);
      const focused = focusedRef.current;
      setPanes((p) =>
        split ? splitPane(p, split.at, split.dir, tab.id) : showIn(p, focused, tab.id),
      );
      setFocusedId(tab.id);
      // Connecting showed the terminal. Anywhere else now means the user went there meanwhile.
      if (viewRef.current !== "terminal") notify(`Connected to ${tab.title}`, "success");
    },
    [notify],
  );

  /** Show a failure on the timeline if it is on screen, otherwise as a toast. */
  const failAttempt = useCallback(
    (pending: PendingConnect, message: string, broken: Break) => {
      const id = attemptIdOf(pending);
      const name = pending.kind === "host" ? pending.host.label : pending.target;
      if (attemptRef.current?.id === id) {
        setAttempt((a) => (a?.id === id ? { ...a, state: "failed", error: message, broken } : a));
      }
      if (attemptRef.current?.id !== id || viewRef.current !== "terminal") {
        notify(`Couldn't connect to ${name}: ${message}`, "error");
      }
    },
    [notify],
  );

  /** The stops on the way to a server, and the server. */
  const wayTo = useCallback((pending: PendingConnect): Stop[] => {
    if (pending.kind === "quick") return [{ label: pending.target }];
    const { host } = pending;
    const byId = new Map(hostsRef.current.map((h) => [h.id, h]));
    const via = jumpsOf(host, byId).map((id) => {
      const hop = byId.get(id);
      return { label: hop?.label ?? "Deleted host", host: hop };
    });
    return [...via, { label: host.label, host }];
  }, []);

  const beginAttempt = useCallback(
    (pending: PendingConnect, tabId: string, way: Stop[]): number => {
      const startedAt = Date.now();
      if (pending.kind === "host") {
        const h = pending.host;
        takeTile(h.id);
        setAttempt({
          tabId,
          id: h.id,
          title: h.label,
          address: `${h.username ? `${h.username}@` : ""}${h.hostname}:${h.port}`,
          host: h,
          via: way.slice(0, -1),
          startedAt,
          state: "connecting",
        });
      } else {
        setAttempt({
          tabId,
          id: `quick:${pending.target}`,
          title: pending.target,
          address: pending.target,
          via: [],
          quickTarget: pending.target,
          startedAt,
          state: "connecting",
        });
      }
      setView("terminal");
      return startedAt;
    },
    [],
  );

  /** Tunnels and the server's system, once a host is connected. */
  const settleIn = useCallback(
    (host: Pick<HostSummary, "id" | "os">, sessionId: string) => {
      void afterConnect(client, host, sessionId, {
        failed: (tunnel, why) => notify(`Tunnel ${tunnel}: ${errorText(why)}`, "error"),
        // Remembered on the host, which therefore has a new revision.
        os: () => void refreshVaultData().catch(() => {}),
      });
    },
    [client, notify, refreshVaultData],
  );

  const handleConnectResult = useCallback(
    (
      tabId: string,
      pending: PendingConnect,
      res: ConnectResult,
      asSplit?: SplitAt,
      startedAt: number = Date.now(),
      customTitle?: string,
      { ended, way, answered }: Pick<Run, "ended" | "way" | "answered"> = {
        way: wayTo(pending),
        answered: 0,
      },
    ) => {
      const attemptId = attemptIdOf(pending);
      if (res.status === "connected") {
        takeTile(attemptId, ".connect");
        setAttempt((a) => (a?.id === attemptId ? null : a));
        const h = pending.kind === "host" ? pending.host : null;
        openTab(
          {
            id: tabId,
            sessionId: res.sessionId,
            title: h ? h.label : pending.kind === "quick" ? pending.target : "session",
            subtitle: h
              ? `${h.username ? `${h.username}@` : ""}${h.hostname}:${h.port}`
              : undefined,
            hostId: h?.id,
            quickTarget: pending.kind === "quick" ? pending.target : undefined,
            customTitle,
            mosh: res.mosh,
            host: h ?? undefined,
            environment: h?.environment,
            isProd: isProtected(h?.environment),
            confirmMultilinePaste: h
              ? (h.shouldConfirmMultilinePaste ??
                h.confirmMultilinePaste ??
                isProtected(h.environment))
              : false,
            osc52Clipboard: h?.osc52Clipboard ?? false,
            disconnectedReason: ended?.reason ?? null,
            way,
            broken: ended?.lost ? LOST : undefined,
            hostFingerprint: res.hostFingerprint,
            safety: res.safety,
            connectStartedAt: startedAt,
            connectedAt: Date.now(),
            shellReadyAt: firstDataRef.current.get(tabId) ?? null,
          },
          asSplit,
        );
        if (waitingSnippet.current && !ended) {
          const id = waitingSnippet.current;
          waitingSnippet.current = null;
          setSnippetRun({ id, nonce: Date.now(), showOnly: true });
          setView("snippets");
        }
        if (ended?.lost && settingsRef.current.autoReconnect !== false)
          scheduleReconnectRef.current(tabId, 1);
        if (h && !ended) {
          // Both draw the whole page again, which a moving panel would show.
          whenSettled(() => {
            rememberRecent(h.id);
            settleIn(h, res.sessionId);
          });
        }
        if (res.notice) notify(res.notice, "info");
        if (res.credentialSaved) {
          refreshVaultData().catch(() => {});
          notify("Password saved in your vault", "success");
        } else if (res.credentialSaved === false) {
          notify("Connected, but the password couldn't be saved", "error");
        }
        return res.sessionId;
      }
      historyRef.current.delete(tabId);
      if (res.status === "cancelled") {
        setAttempt((a) => (a?.id === attemptId ? null : a));
      } else if (res.status === "host_key_issue") {
        const at = stopAsking(stopHosts(way), res.issue);
        setAttempt((a) =>
          a?.id === attemptId
            ? { ...a, state: "hostkey", answered: at === null ? answered : at + 1 }
            : a,
        );
        setKeyQuestions((q) => [...q, { issue: res.issue, pending }]);
      } else {
        failAttempt(pending, res.message, whereItBroke(way.length, answered, res.failedStop));
      }
      return null;
    },
    [openTab, rememberRecent, settleIn, failAttempt, refreshVaultData, notify, wayTo],
  );

  // The connection finished or gave up, so its prompt has nobody left to answer to.
  const clearAuthPrompt = useCallback(
    (tabId: string) => setAuthPrompts((prev) => prev.filter((p) => p.tabId !== tabId)),
    [],
  );

  const connect = useCallback(
    async (
      pending: PendingConnect,
      asSplit?: SplitAt,
      title?: string,
      tabId = `tab-${tabSeqRef.current++}`,
    ): Promise<string | null> => {
      const hostId = pending.kind === "host" ? pending.host.id : null;
      if (hostId && connectingRef.current.has(hostId)) return null;
      const way = wayTo(pending);
      const run: Run = { stopped: false, way, answered: 0 };
      attemptsRef.current.set(tabId, run);
      // Ready when the server is, so no spinner flashes in between.
      void TerminalTab.load().catch(() => {}); // It tells when it is shown.
      if (hostId) {
        connectingRef.current.add(hostId);
        setConnectingIds(new Set(connectingRef.current));
      }
      // Split panes open beside a live session; only a fresh connect takes the stage.
      const startedAt = asSplit ? Date.now() : beginAttempt(pending, tabId, way);
      if (asSplit) {
        const to = pending.kind === "host" ? pending.host.label : pending.target;
        const host = pending.kind === "host" ? pending.host : undefined;
        setOpenings((all) => [...all, { ...asSplit, tabId, title: to, host }]);
      }
      let res: ConnectResult;
      try {
        res = await (pending.kind === "host"
          ? client.connectHost(pending.host.id, 80, 24, eventsOf(tabId, run))
          : client.quickConnect(pending.target, 80, 24, eventsOf(tabId, run)));
      } catch (err) {
        res = { status: "error", message: errorText(err) };
      }
      // A server nearby answers while its panel is still being drawn.
      if (asSplit && motionOn()) await new Promise<void>((free) => inTurn(free));
      if (run.stopped) {
        if (res.status === "connected")
          void client.disconnectSession(res.sessionId).catch(() => {});
        historyRef.current.delete(tabId);
        return null;
      }
      attemptsRef.current.delete(tabId);
      if (asSplit) setOpenings((all) => all.filter((o) => o.tabId !== tabId));
      clearAuthPrompt(tabId);
      if (hostId) {
        connectingRef.current.delete(hostId);
        setConnectingIds(new Set(connectingRef.current));
      }
      return handleConnectResult(tabId, pending, res, asSplit, startedAt, title, run);
    },
    [client, eventsOf, handleConnectResult, beginAttempt, clearAuthPrompt, wayTo],
  );
  const connectHost = useCallback(
    (host: HostSummary, asSplit?: SplitAt, title?: string, tabId?: string) =>
      connect({ kind: "host", host }, asSplit, title, tabId),
    [connect],
  );
  const quickConnect = useCallback(
    (target: string, asSplit?: SplitAt, title?: string, tabId?: string) =>
      connect({ kind: "quick", target }, asSplit, title, tabId),
    [connect],
  );

  /** Give up on a connection. If it still comes about, it is closed at once. */
  const cancelAttempt = useCallback(
    ({ tabId, host }: Pick<ConnectAttempt, "tabId" | "host">) => {
      setOpenings((all) => all.filter((o) => o.tabId !== tabId));
      const run = attemptsRef.current.get(tabId);
      if (run) run.stopped = true;
      attemptsRef.current.delete(tabId);
      if (run && host) {
        connectingRef.current.delete(host.id);
        setConnectingIds(new Set(connectingRef.current));
      }
      clearAuthPrompt(tabId);
      setAttempt((a) => (a?.tabId === tabId ? null : a));
    },
    [clearAuthPrompt],
  );

  const handleAuthRespond = useCallback(
    (promptId: string, answers: string[] | null, save: boolean) => {
      setAuthPrompts((prev) => prev.filter((p) => p.prompt.promptId !== promptId));
      client
        .respondAuthPrompt(promptId, answers, save)
        .catch((err) => notify(errorText(err), "error"));
    },
    [client, notify],
  );

  const handleTrustAndRetry = useCallback(
    async (hostname: string, port: number, algorithm: string, publicKey: string) => {
      setHostKeyBusy(true);
      try {
        await client.trustHostKey(hostname, port, algorithm, publicKey);
        const pending = keyQuestions[0]?.pending;
        setKeyQuestions((q) => q.slice(1));
        if (pending?.kind === "tab") reconnectRef.current(pending.tabId);
        else if (pending) void connect(pending);
      } catch (err) {
        notify(errorText(err), "error");
      } finally {
        setHostKeyBusy(false);
      }
    },
    [client, keyQuestions, connect, notify],
  );

  /** Put the question away, and the connection that asked with it. */
  const dropKeyQuestion = useCallback(() => {
    const pending = keyQuestions[0]?.pending;
    setKeyQuestions((q) => q.slice(1));
    if (pending && pending.kind !== "tab")
      setAttempt((a) => (a?.id === attemptIdOf(pending) ? null : a));
  }, [keyQuestions]);

  const handleRemoveOldKey = useCallback(
    async (hostname: string, port: number) => {
      setHostKeyBusy(true);
      try {
        await client.removeKnownHost(hostname, port);
        dropKeyQuestion();
        notify(`Removed the old key for ${hostname}:${port}. Connect again to verify the new one.`);
      } catch (err) {
        notify(errorText(err), "error");
      } finally {
        setHostKeyBusy(false);
      }
    },
    [client, dropKeyQuestion, notify],
  );

  // ---------- tabs, panes, split ----------
  const closeTab = useCallback(
    (tab: SessionTabState) => {
      if (tab.hostId || tab.quickTarget) setClosedTabs((c) => [tab, ...c].slice(0, 10));
      void client.disconnectSession(tab.sessionId).catch(() => {});
      closedIdsRef.current.add(tab.id);
      clearTimeout(reconnectTimers.current.get(tab.id));
      reconnectTimers.current.delete(tab.id);
      sizesRef.current.delete(tab.sessionId);
      historyRef.current.delete(tab.id);
      listenersRef.current.delete(tab.id);
      firstDataRef.current.delete(tab.id);
      lastDataRef.current.delete(tab.id);
      resizedRef.current.delete(tab.id);
      bellRef.current.delete(tab.id);
      setFolders((f) => {
        if (!f.has(tab.id)) return f;
        const left = new Map(f);
        left.delete(tab.id);
        return left;
      });
      const next = tabs.filter((t) => t.id !== tab.id);
      const beside = stepPane(panes, tab.id, -1);
      const nextPanes = dropPane(panes, tab.id) ?? next.at(-1)?.id ?? null;
      const left = paneIds(nextPanes);
      setTabs(next);
      setPanes(nextPanes);
      if (left.length < 2) setZoomed(false);
      if (!focusedId || !left.includes(focusedId))
        setFocusedId(beside && left.includes(beside) ? beside : (left[0] ?? null));
      if (next.length === 0) setView((v) => (v === "terminal" ? "start" : v));
    },
    [client, tabs, panes, focusedId],
  );

  const reopenTab = useCallback(
    (tab: SessionTabState) => {
      setClosedTabs((c) => c.filter((t) => t !== tab));
      setView("terminal");
      const host = hostsRef.current.find((h) => h.id === tab.hostId);
      if (host) void connectHost(host, undefined, tab.customTitle);
      else if (tab.quickTarget) void quickConnect(tab.quickTarget, undefined, tab.customTitle);
      else notify(`${tab.title} is no longer saved`, "error");
    },
    [connectHost, quickConnect, notify],
  );

  const selectTab = useCallback(
    (id: string) => {
      setView("terminal");
      setPanes((p) => showIn(p, focusedId, id));
      setFocusedId(id);
      // Nothing changes for the terminal then, so it wouldn't take the focus by itself.
      if (viewRef.current === "terminal" && id === focusedId) backToTyping();
    },
    [focusedId],
  );

  /** Divide the panel in use: with the latest session that isn't on screen, or a second one. */
  const splitFocused = useCallback(
    (dir: SplitDir) => {
      const shown = paneIds(panes);
      const from = tabs.find((t) => t.id === focusedId);
      if (!from || shown.length >= MAX_PANES) return;
      setZoomed(false);
      const other = [...tabs].reverse().find((t) => !shown.includes(t.id));
      if (other) {
        setPanes((p) => splitPane(p, from.id, dir, other.id));
        setFocusedId(other.id);
        setView("terminal");
        return;
      }
      const at = { dir, at: from.id };
      const host = from.hostId ? hosts.find((h) => h.id === from.hostId) : undefined;
      if (host) void connectHost(host, at);
      else if (from.quickTarget) void quickConnect(from.quickTarget, at);
    },
    [panes, tabs, focusedId, hosts, connectHost, quickConnect],
  );

  const hidePane = useCallback(() => {
    if (!focusedId || paneIds(panes).length < 2) return;
    setZoomed(false);
    setFocusedId(stepPane(panes, focusedId, -1));
    setPanes(dropPane(panes, focusedId));
  }, [panes, focusedId]);

  const setReconnect = useCallback((tabId: string, reconnect: ReconnectState | undefined) => {
    clearTimeout(reconnectTimers.current.get(tabId));
    reconnectTimers.current.delete(tabId);
    setTabs((prev) => prev.map((t) => (t.id === tabId ? { ...t, reconnect } : t)));
  }, []);

  /** Get a dropped session back in the same tab, keeping its scrollback. */
  const reconnect = useCallback(
    async (tabId: string, attempt: number) => {
      const tab = tabsRef.current.find((t) => t.id === tabId);
      if (!tab?.disconnectedReason || attemptsRef.current.has(tabId)) return;
      const way = tab.way ?? [{ label: tab.title }];
      const run: Run = { stopped: false, way, answered: 0 };
      attemptsRef.current.set(tabId, run);
      setTabs((prev) => prev.map((t) => (t.id === tabId ? { ...t, answered: 0 } : t)));
      setReconnect(tabId, { attempt, at: null });
      const [cols, rows] = sizesRef.current.get(tab.sessionId) ?? [80, 24];
      let fresh = true;
      const pass = eventsOf(tabId, run);
      const onEvent = (ev: TerminalEvent) => {
        // A tab closed meanwhile must not come back to life through late events.
        if (run.stopped || !tabsRef.current.some((t) => t.id === tabId)) return;
        if (fresh && ev.type === "data") {
          fresh = false;
          dispatchTabEvent(tabId, { type: "reconnected" });
        }
        pass(ev);
      };
      let res: ConnectResult;
      try {
        if (tab.hostId) res = await client.connectHost(tab.hostId, cols, rows, onEvent);
        else if (tab.quickTarget)
          res = await client.quickConnect(tab.quickTarget, cols, rows, onEvent);
        else return;
      } catch (err) {
        res = { status: "error", message: errorText(err) };
      } finally {
        if (attemptsRef.current.get(tabId) === run) attemptsRef.current.delete(tabId);
        // A newer attempt may be asking something by now.
        if (!attemptsRef.current.has(tabId)) clearAuthPrompt(tabId);
      }
      if (run.stopped || !tabsRef.current.some((t) => t.id === tabId)) {
        if (res.status === "connected")
          void client.disconnectSession(res.sessionId).catch(() => {});
        return;
      }
      if (res.status === "connected") {
        const { sessionId, hostFingerprint, safety, mosh } = res;
        sizesRef.current.set(sessionId, [cols, rows]);
        const back = (t: SessionTabState): SessionTabState =>
          t.id === tabId
            ? {
                ...t,
                sessionId,
                hostFingerprint,
                safety,
                mosh,
                disconnectedReason: run.ended?.reason ?? null,
                broken: run.ended?.lost ? LOST : undefined,
                reconnect: undefined,
              }
            : t;
        // Also at once: a click or timer before the next render must see that it's connected.
        tabsRef.current = tabsRef.current.map(back);
        setTabs((prev) => prev.map(back));
        // The last words of the old shell may have been read after its end.
        running.ended(tabId);
        if (run.ended) {
          if (run.ended.lost) scheduleReconnectRef.current(tabId, attempt + 1);
          return;
        }
        // Its tunnels ended with the old connection.
        if (tab.hostId) settleIn({ id: tab.hostId, os: tab.host?.os ?? "known" }, sessionId);
        return;
      }
      if (res.status === "error") {
        const { message } = res;
        const broken = whereItBroke(way.length, run.answered, res.failedStop);
        setTabs((prev) =>
          prev.map((t) => (t.id === tabId ? { ...t, disconnectedReason: message, broken } : t)),
        );
        // A refused sign-in stays refused, and repeating it can get the address blocked.
        if (res.needsUser) setReconnect(tabId, undefined);
        else scheduleReconnectRef.current(tabId, attempt + 1);
        return;
      }
      // The user cancelled, or the server's key needs a decision: never retry past that.
      setReconnect(tabId, undefined);
      if (res.status === "host_key_issue") {
        const { issue } = res;
        setKeyQuestions((q) => [...q, { issue, pending: { kind: "tab", tabId } }]);
      }
    },
    [
      client,
      eventsOf,
      dispatchTabEvent,
      clearAuthPrompt,
      setReconnect,
      settleIn, // The last words of the old shell may have been read after its end.
      running,
    ],
  );

  reconnectRef.current = (tabId) => void reconnect(tabId, 1);

  const stopReconnect = useCallback(
    (tabId: string) => {
      const run = attemptsRef.current.get(tabId);
      if (run) run.stopped = true;
      attemptsRef.current.delete(tabId);
      setReconnect(tabId, undefined);
    },
    [setReconnect],
  );

  const scheduleReconnect = useCallback(
    (tabId: string, attempt: number) => {
      const next = nextReconnect(attempt);
      setReconnect(tabId, next ?? undefined);
      if (!next?.at) return;
      const timer = setTimeout(() => void reconnect(tabId, attempt), next.at - Date.now());
      reconnectTimers.current.set(tabId, timer);
    },
    [reconnect, setReconnect],
  );
  scheduleReconnectRef.current = scheduleReconnect;

  // Back online: don't sit out the rest of the wait.
  useEffect(() => {
    const onOnline = () => {
      for (const t of tabsRef.current)
        if (t.reconnect?.at) void reconnect(t.id, t.reconnect.attempt);
    };
    window.addEventListener("online", onOnline);
    return () => window.removeEventListener("online", onOnline);
  }, [reconnect]);

  const saveWorkspace = useCallback(
    (name: string) => {
      const workspace: Workspace = {
        id: `ws-${Date.now()}`,
        name,
        tabs: tabsRef.current.map((t) => ({
          hostId: t.hostId,
          quickTarget: t.quickTarget,
          title: t.customTitle,
        })),
        panes: mapPanes<string, number>(panes, (id) => {
          const i = tabsRef.current.findIndex((t) => t.id === id);
          return i < 0 ? null : i;
        }),
      };
      updatePrefs((p) => ({
        ...p,
        workspaces: [...p.workspaces.filter((w) => w.name !== name), workspace],
      }));
      notify(`Saved workspace “${name}”`, "success");
    },
    [panes, updatePrefs, notify],
  );

  /** Connect to several, three at a time. Questions wait for each other, and one line sums up. */
  const openHosts = useCallback(
    async (list: readonly HostSummary[]) => {
      const round = lockRound.current;
      const waiting = [...list];
      const failed: string[] = [];
      const work = async () => {
        for (let h = waiting.shift(); h; h = waiting.shift()) {
          const session = await connectHost(h);
          if (round !== lockRound.current) return;
          if (!session) failed.push(h.label);
        }
      };
      await Promise.all([work(), work(), work()]);
      if (round !== lockRound.current || list.length < 2) return;
      const open = list.length - failed.length;
      if (failed.length)
        notify(`${open} of ${list.length} open. Not open: ${failed.join(", ")}`, "error");
      else notify(`All ${open} are open`, "success");
    },
    [connectHost, notify],
  );
  const openHostsRef = useRef(openHosts);
  openHostsRef.current = openHosts;
  const [openingAll, setOpeningAll] = useState<HostSummary[] | null>(null);
  const openGroup = (group: GroupSummary) => {
    const busy = new Set(
      tabs.flatMap((t) => (t.hostId && !t.disconnectedReason ? [t.hostId] : [])),
    );
    const list = hosts.filter((h) => h.groupId === group.id && !busy.has(h.id));
    if (list.length === 0) notify(`All of ${group.label} is open already`);
    else if (list.length > OPEN_AT_MOST)
      notify(`${list.length} servers are too many at once. Open up to ${OPEN_AT_MOST}.`, "error");
    else if (list.length > OPEN_UNASKED || list.some((h) => isProtected(h.environment)))
      setOpeningAll(list);
    else void openHosts(list);
  };
  /** Another address of this server, from now on and on this computer only. */
  const connectAt = async (host: HostSummary, address: string) => {
    const hostAddresses = { ...prefs.hostAddresses, [host.id]: address };
    updatePrefs((p) => ({ ...p, hostAddresses: { ...p.hostAddresses, [host.id]: address } }));
    // The backend has to know before it connects.
    await client.chooseAddresses?.(hostAddresses).catch(() => {});
    await connectHost({
      ...host,
      hostname: address,
      otherAddresses: [host.hostname, ...(host.otherAddresses ?? []).filter((a) => a !== address)],
    });
  };

  const openWorkspace = useCallback(
    async (w: Workspace) => {
      let missing = 0;
      const opened: (string | null)[] = [];
      const round = lockRound.current;
      for (const t of w.tabs) {
        const tabId = `tab-${tabSeqRef.current++}`;
        let sid: string | null = null;
        const host = t.hostId ? hostsRef.current.find((h) => h.id === t.hostId) : undefined;
        if (host) sid = await connectHost(host, undefined, t.title, tabId);
        else if (t.quickTarget) sid = await quickConnect(t.quickTarget, undefined, t.title, tabId);
        else missing += 1;
        if (round !== lockRound.current) return;
        opened.push(sid && tabId);
      }
      // Whatever didn't connect leaves its room to its neighbour.
      const saved = mapPanes<number, string>(w.panes, (i) => {
        const id = opened[i];
        return id && !closedIdsRef.current.has(id) ? id : null;
      });
      if (saved !== null) {
        setZoomed(false);
        setPanes(saved);
        setFocusedId(paneIds(saved)[0] ?? null);
      }
      if (missing)
        notify(`${missing} of ${w.tabs.length} hosts in “${w.name}” no longer exist`, "error");
    },
    [connectHost, quickConnect, notify],
  );

  const zoom = zoomed && focusedId !== null && paneIds(panes).length > 1;
  /** The panels with those that are still opening, exactly where their terminals will be. */
  const shownPanes = useMemo(
    () =>
      openings.reduce(
        (p, o) => (o.at && paneIds(p).includes(o.at) ? splitPane(p, o.at, o.dir, o.tabId) : p),
        panes,
      ),
    [panes, openings],
  );
  const placed = useMemo(() => place(zoom ? focusedId : shownPanes), [zoom, focusedId, shownPanes]);
  const stageRef = useRef<HTMLDivElement>(null);
  const panelRects = useRef<ReadonlyMap<string, Rect>>(new Map());
  // biome-ignore lint/correctness/useExhaustiveDependencies: `placed` is what moves them
  useLayoutEffect(() => {
    panelRects.current =
      view === "terminal" ? movePanels(stageRef.current, panelRects.current) : new Map();
  }, [placed, view]);
  const visibleKey = [...placed.panes.keys()]
    .filter((id) => !openings.some((o) => o.tabId === id))
    .join(" ");
  const visibleIds = useMemo(() => new Set(visibleKey.split(" ")), [visibleKey]);
  // Only for exactly the panels it was turned on for. A session that appears later, maybe a
  // production one, must not receive what is typed for the others.
  const broadcast = broadcastTo !== null && broadcastTo === visibleKey;
  useEffect(() => {
    if (broadcastTo === null || broadcastTo === visibleKey) return;
    setBroadcastTo(null);
    notify("Stopped broadcasting, because the panels changed", "info");
  }, [broadcastTo, visibleKey, notify]);

  const liveTabs = tabs
    .filter((t) => !t.disconnectedReason)
    .map((t) => ({ ...t, title: t.customTitle ?? t.title }));
  const visibleProd = tabs.some((t) => visibleIds.has(t.id) && t.isProd);

  const handleWrite = useCallback(
    (sessionId: string, data: Uint8Array): Promise<unknown> => {
      const to = broadcast
        ? tabs.filter((t) => visibleIds.has(t.id) && !t.disconnectedReason).map((t) => t.sessionId)
        : [sessionId];
      touch();
      // A write can only fail once the session is gone, and the pane already says so.
      return Promise.all(to.map((id) => client.terminalWrite(id, data).catch(() => {})));
    },
    [broadcast, tabs, visibleIds, client, touch],
  );

  const handleResize = useCallback(
    (sessionId: string, cols: number, rows: number) => {
      // The first size is no change, and what comes then is news.
      const known = sizesRef.current.has(sessionId);
      sizesRef.current.set(sessionId, [cols, rows]);
      const tab = known && tabsRef.current.find((t) => t.sessionId === sessionId);
      if (tab) resizedRef.current.set(tab.id, Date.now());
      void client.terminalResize(sessionId, cols, rows).catch(() => {});
    },
    [client],
  );

  const handleRecord = useMemo(() => client.startRecording?.bind(client), [client]);
  const readClipboard = useMemo(() => client.clipboardText?.bind(client), [client]);
  const readPicture = useMemo(() => client.clipboardPicture?.bind(client), [client]);

  const handleAck = useCallback(
    (sessionId: string, bytes: number) => {
      void client.terminalAck?.(sessionId, bytes).catch(() => {});
    },
    [client],
  );

  const handleZoom = useCallback(
    (delta: number | null) =>
      updateSettings((s) => ({
        ...s,
        fontSize:
          delta === null
            ? DEFAULT_SETTINGS.fontSize
            : Math.min(32, Math.max(8, s.fontSize + delta)),
      })),
    [updateSettings],
  );

  const handleFocusPane = useCallback((id: string) => {
    setFocusedId(id);
    bellRef.current.delete(id);
  }, []);

  // Through a ref, as below.
  const bellFromRef = useRef<(id: string) => void>(() => {});
  bellFromRef.current = (id) => {
    // Nobody has to be called to what is in front of them.
    if (view === "terminal" && visibleIds.has(id) && document.hasFocus()) return;
    bellRef.current.add(id);
    recomputeActivityRef.current();
  };
  const handleBell = useCallback((id: string) => bellFromRef.current(id), []);

  // Through a ref, so that no terminal is drawn again when the panels change.
  const commandDoneRef = useRef<(id: string, done: CommandDone) => void>(() => {});
  commandDoneRef.current = (id, done) => {
    const away = !document.hasFocus();
    const onScreen = view === "terminal" && (zoomed ? [focusedId] : paneIds(panes)).includes(id);
    running.done(id, done, !away && onScreen);
    if (settings.tellWhenDone === false || !worthTelling(done.ms, !away && onScreen)) return;
    const tab = tabs.find((t) => t.id === id);
    if (!tab) return;
    handleBell(id);
    const extra = onScreen ? undefined : { action: { label: "Show", run: () => selectTab(id) } };
    notify(doneText(tab.title, done), failed(done) ? "error" : "success", extra);
    if (away) void client.askForAttention?.().catch(() => {});
  };
  const handleCommandDone = useCallback(
    (id: string, done: CommandDone) => commandDoneRef.current(id, done),
    [],
  );

  const handleCommandStart = useCallback((id: string) => running.started(id), [running]);
  const handleCommandLeft = useCallback((id: string) => running.ended(id), [running]);
  useEffect(() => running.keep(new Set(tabs.map((t) => t.id))), [running, tabs]);
  useEffect(() => () => running.stop(), [running]);
  useEffect(() => {
    const look = () => {
      if (view !== "terminal" || !document.hasFocus()) return;
      let rang = false;
      for (const id of visibleIds) {
        running.seen(id);
        rang = bellRef.current.delete(id) || rang;
      }
      if (rang) recomputeActivityRef.current();
    };
    look();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, [running, view, visibleIds]);

  const putFile = useCallback(
    async (tab: SessionTabState, folder: string, name: string, bytes: Uint8Array) => {
      if (!client.putFile) throw new Error("This can't be sent.");
      return client.putFile(tab.sessionId, folder, name, bytes);
    },
    [client],
  );

  /** Titles the shells sent and the page doesn't show yet. */
  const titlesRef = useRef(new Map<string, string>());
  const showTitles = useCallback(() => {
    const sent = titlesRef.current;
    titlesRef.current = new Map();
    const isNew = (t: SessionTabState) => sent.has(t.id) && sent.get(t.id) !== t.remoteTitle;
    // A shell repeats its title with every prompt. That must not draw the app again.
    setTabs((prev) =>
      prev.some(isNew)
        ? prev.map((t) => (isNew(t) ? { ...t, remoteTitle: sent.get(t.id) } : t))
        : prev,
    );
  }, []);
  const handleTitle = useCallback(
    (id: string, title: string) => {
      titlesRef.current.set(id, title.slice(0, 120));
      noteSoon(showTitles);
    },
    [showTitles],
  );

  // Herder-style activity: event-driven with a single one-shot idle timer (0% idle CPU, A6).
  useEffect(() => {
    const compute = () => {
      if (activityTimerRef.current !== null) {
        clearTimeout(activityTimerRef.current);
        activityTimerRef.current = null;
      }
      if (tabs.length === 0) {
        setActivity((prev) => (prev.size === 0 ? prev : new Map()));
        return;
      }
      const now = Date.now();
      let nextExpireMs = Number.POSITIVE_INFINITY;
      // Worked out here, not in the state updater: React may run that later, and then the
      // timer below would never be set.
      const next = new Map<string, SessionActivity>();
      for (const t of tabs) {
        let a: SessionActivity = "connected";
        if (t.disconnectedReason) a = "closed";
        else if (bellRef.current.has(t.id) && !(view === "terminal" && t.id === focusedId))
          a = "attention";
        else {
          const age = now - (lastDataRef.current.get(t.id) ?? 0);
          if (age < ACTIVITY_WINDOW_MS) {
            a = "working";
            nextExpireMs = Math.min(nextExpireMs, ACTIVITY_WINDOW_MS - age);
          }
        }
        if (view === "terminal" && t.id === focusedId) bellRef.current.delete(t.id);
        next.set(t.id, a);
      }
      setActivity((prev) =>
        prev.size === next.size && [...next].every(([id, a]) => prev.get(id) === a) ? prev : next,
      );
      if (Number.isFinite(nextExpireMs)) {
        activityTimerRef.current = setTimeout(compute, Math.max(50, nextExpireMs + 25));
      }
    };
    recomputeActivityRef.current = compute;
    compute();
    return () => {
      if (activityTimerRef.current !== null) {
        clearTimeout(activityTimerRef.current);
        activityTimerRef.current = null;
      }
    };
  }, [tabs, focusedId, view]);

  const focusedTab = tabs.find((t) => t.id === focusedId) ?? null;

  useEffect(() => {
    document.title =
      focusedTab && view === "terminal" ? `${focusedTab.title} — ${APP_NAME}` : APP_NAME;
  }, [focusedTab, view]);

  const toggleBroadcast = useCallback(() => {
    if (broadcast) {
      setBroadcastTo(null);
      return;
    }
    if (visibleProd) setConfirmBroadcast(true);
    else setBroadcastTo(visibleKey);
  }, [broadcast, visibleProd, visibleKey]);

  // ---------- global shortcuts ----------
  const shortcutState = useRef({ tabs, focusedId, view });
  shortcutState.current = { tabs, focusedId, view };
  useEffect(() => {
    if (!vault?.unlocked) return;
    const onKeyDown = (e: KeyboardEvent) => {
      touch();
      if (
        e.key === "?" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !(e.target instanceof HTMLElement && e.target.closest("input, textarea, select, .xterm"))
      ) {
        e.preventDefault();
        setShortcutsOpen((v) => !v);
        return;
      }
      const m = matchShortcut(e);
      if (!m) return;
      const { tabs: ts, focusedId: fid, view: v } = shortcutState.current;
      const idx = ts.findIndex((t) => t.id === fid);
      switch (m.action) {
        case "palette":
        case "newConnection":
          e.preventDefault();
          setPaletteOpen((o) => !o);
          break;
        case "closeTab": {
          const t = ts[idx];
          if (t && v === "terminal") {
            e.preventDefault();
            closeTab(t);
          }
          break;
        }
        case "nextTab":
        case "prevTab": {
          if (ts.length === 0) return;
          e.preventDefault();
          const step = m.action === "nextTab" ? 1 : -1;
          const t = ts[(Math.max(0, idx) + step + ts.length) % ts.length];
          if (t) selectTab(t.id);
          break;
        }
        case "gotoTab": {
          const t = ts[m.index ?? 0];
          if (t) {
            e.preventDefault();
            selectTab(t.id);
          }
          break;
        }
        case "split":
          if (ts.length > 0) {
            e.preventDefault();
            splitFocused("row");
          }
          break;
        case "splitDown":
          if (ts.length > 0) {
            e.preventDefault();
            splitFocused("column");
          }
          break;
        case "nextPane":
        case "prevPane":
          if (v === "terminal") {
            e.preventDefault();
            const step = m.action === "nextPane" ? 1 : -1;
            setFocusedId((id) => stepPane(panes, id, step));
          }
          break;
        case "zoomPane":
          if (v === "terminal") {
            e.preventDefault();
            setZoomed((z) => !z);
          }
          break;
        case "compose":
          if (v === "terminal" && ts.length > 0) {
            e.preventDefault();
            setComposing((c) => !c);
          }
          break;
        case "zen":
          e.preventDefault();
          toggleZen();
          break;
        case "list":
          e.preventDefault();
          toggleSidebar();
          break;
        case "lock":
          e.preventDefault();
          void handleLock();
          break;
        case "find":
          if (v === "terminal" && fid) {
            e.preventDefault();
            setFindSignal((n) => n + 1);
          }
          break;
        default:
          break;
      }
    };
    const onPointer = () => touch();
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("pointerdown", onPointer);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("pointerdown", onPointer);
    };
  }, [
    vault?.unlocked,
    touch,
    closeTab,
    selectTab,
    splitFocused,
    panes,
    handleLock,
    toggleSidebar,
    toggleZen,
  ]);

  // ---------- host CRUD ----------
  const duplicateHost = useCallback((host: HostSummary) => {
    setCopiedHost(host);
    setEditingHost(null);
  }, []);

  const handleSaveHost = useCallback(
    async (input: HostInput) => {
      const saved = await client.saveHost(input).catch(async (err) => {
        // Refused, because the vault has something newer.
        await refreshVaultData().catch(() => {});
        throw err;
      });
      await refreshVaultData();
      notify(input.id ? `Saved ${input.label}` : `Added ${input.label}`, "success");
      return saved;
    },
    [client, refreshVaultData, notify],
  );

  const handlePlaceHost = useCallback(
    async (h: HostSummary, uplink: string | null, port: string | null) => {
      try {
        await client.placeHost?.(h.id, h.revision, uplink, port);
      } finally {
        await refreshVaultData().catch(() => {});
      }
    },
    [client, refreshVaultData],
  );

  const handleSaveGroup = useCallback(
    async (input: GroupInput) => {
      const saved = await client.saveGroup?.(input).catch(async (err) => {
        await refreshVaultData().catch(() => {});
        throw err;
      });
      await refreshVaultData();
      notify(input.id ? `Saved ${input.label}` : `Added ${input.label}`, "success");
      return saved;
    },
    [client, refreshVaultData, notify],
  );

  const handleDeleteGroup = useCallback(
    async (id: string) => {
      const label = groups.find((g) => g.id === id)?.label ?? "group";
      await client.deleteGroup?.(id);
      await refreshVaultData();
      notify(`Deleted ${label}`);
    },
    [client, refreshVaultData, notify, groups],
  );

  const handleDeleteHost = useCallback(
    async (id: string) => {
      const label = hosts.find((h) => h.id === id)?.label ?? "host";
      await client.deleteHost(id);
      await refreshVaultData();
      notify(`Deleted ${label}`);
    },
    [client, refreshVaultData, notify, hosts],
  );

  const handleCreateCredential = useCallback(
    async (input: NewCredentialInput) => {
      const created = await client.createCredential(input);
      await refreshVaultData();
      return created;
    },
    [client, refreshVaultData],
  );

  const handleImportOpenSsh = useCallback(async () => {
    try {
      const r = await client.importOpenSshDefaults();
      await refreshVaultData();
      notify(
        `Imported ${r.hostsImported} hosts and ${r.knownHostsImported} known hosts.`,
        "success",
      );
      if (r.warnings.length || r.keyFiles?.length) setImportReport(r);
    } catch (err) {
      notify(errorText(err), "error");
    }
  }, [client, refreshVaultData, notify]);

  const handleOpenLink = useCallback(
    (url: string) => {
      client.openLink?.(url).catch((err) => notify(errorText(err), "error"));
    },
    [client, notify],
  );

  const detectTerminals = useCallback(
    () => client.detectTerminals?.() ?? Promise.resolve([]),
    [client],
  );

  const handleLaunchExternal = useCallback(
    async (h: HostSummary) => {
      if (!client.launchExternalTerminal || !h.preferredTerminal) return;
      try {
        await client.launchExternalTerminal(h.id, h.preferredTerminal);
        notify(`Opened ${h.label} in ${terminalName(h.preferredTerminal)}`, "success");
      } catch (err) {
        notify(errorText(err), "error");
      }
    },
    [client, notify],
  );

  const openSessionsByHost = useMemo(() => {
    const m = new Map<string, number>();
    for (const t of tabs)
      if (t.hostId && !t.disconnectedReason) m.set(t.hostId, (m.get(t.hostId) ?? 0) + 1);
    return m;
  }, [tabs]);

  // ---------- palette commands ----------
  const commands = useMemo<PaletteCommand[]>(() => {
    const nav = (
      view: View,
      label: string,
      icon: React.ReactNode,
      keywords?: string,
    ): PaletteCommand => ({
      id: `nav-${view}`,
      group: "Navigate",
      label: `Go to ${label}`,
      icon,
      keywords,
      run: () => setView(view),
    });
    const list: PaletteCommand[] = [
      ...tabs.map<PaletteCommand>((t) => ({
        id: `tab-${t.id}`,
        group: "Sessions",
        label: `Switch to ${fullName(t, tabs)}`,
        hint: t.subtitle,
        icon: <SquareTerminal size={16} />,
        run: () => selectTab(t.id),
      })),
      ...closedTabs.slice(0, 1).map((t) => ({
        id: "reopen-tab",
        group: "Commands" as const,
        label: `Reopen ${t.customTitle ?? t.title}`,
        hint: "closed tab",
        icon: <RotateCcw size={16} />,
        keywords: "undo restore last closed session",
        run: () => reopenTab(t),
      })),
      {
        id: "new-host",
        group: "Commands",
        label: "New host",
        icon: <Plus size={16} />,
        keywords: "add server create",
        run: () => setEditingHost(null),
      },
      {
        id: "import",
        group: "Commands",
        label: "Import ~/.ssh/config",
        icon: <FileDown size={16} />,
        keywords: "openssh known_hosts",
        run: () => void handleImportOpenSsh(),
      },
      ...(client.otherAppRead
        ? [
            {
              id: "import-other",
              group: "Commands" as const,
              label: "Import from another app",
              icon: <FileDown size={16} />,
              keywords: "putty kitty mobaxterm windterm termius csv sessions",
              run: () => setImportingOther(true),
            },
          ]
        : []),
      ...(client.vaultsList
        ? [
            {
              id: "other-vaults",
              group: "Commands" as const,
              label: "Open another vault",
              icon: <Lock size={16} />,
              keywords: "separate work home profile account window new",
              run: () => setChoosingVault(true),
            },
          ]
        : []),
      ...(client.messageRead
        ? [
            {
              id: "from-message",
              group: "Commands" as const,
              label: "Add hosts from a copied message",
              icon: <FileDown size={16} />,
              keywords: "import paste clipboard chat email password",
              run: () => setReadingMessage(true),
            },
          ]
        : []),
      ...(client.networkDevices
        ? [
            {
              id: "find-devices",
              group: "Commands" as const,
              label: "Add devices from Tailscale or NetBird",
              icon: <FileDown size={16} />,
              keywords: "import network vpn",
              run: () => setFindingDevices(true),
            },
          ]
        : []),
      {
        id: "theme",
        group: "Commands",
        label: settings.theme === "dark" ? "Switch to light theme" : "Switch to dark theme",
        icon: settings.theme === "dark" ? <Sun size={16} /> : <Moon size={16} />,
        keywords: "appearance mode toggle",
        run: () =>
          updateSettings((s) => ({
            ...s,
            theme: s.theme === "dark" ? "light" : "dark",
            themeId: null,
            terminalTheme: null,
            uiTheme: null,
          })),
      },
      {
        id: "split",
        group: "Commands",
        label: "Split right",
        icon: <Columns2 size={16} />,
        shortcut: shortcutLabel("split"),
        disabled: tabs.length === 0,
        run: () => splitFocused("row"),
      },
      {
        id: "split-down",
        group: "Commands",
        label: "Split down",
        icon: <Rows2 size={16} />,
        shortcut: shortcutLabel("splitDown"),
        disabled: tabs.length === 0,
        run: () => splitFocused("column"),
      },
      {
        id: "zoom-pane",
        group: "Commands",
        label: zoom ? "Show all panels" : "Zoom this panel",
        icon: <Maximize2 size={16} />,
        shortcut: shortcutLabel("zoomPane"),
        disabled: paneIds(panes).length < 2,
        run: () => setZoomed((z) => !z),
      },
      ...(tabs.length > 0
        ? [
            {
              id: "compose",
              group: "Commands" as const,
              label: "Compose a command",
              icon: <SendHorizontal size={16} />,
              shortcut: shortcutLabel("compose"),
              keywords: "write multiline send all sessions broadcast",
              run: () => {
                setView("terminal");
                setComposing(true);
              },
            },
          ]
        : []),
      {
        id: "sidebar",
        group: "Commands",
        label: prefs.layout.list ? "Hide the sidebar" : "Show the sidebar",
        icon: <PanelLeft size={16} />,
        shortcut: shortcutLabel("list"),
        keywords: "side bar panel server list collapse",
        run: toggleSidebar,
      },
      {
        id: "zen",
        group: "Commands",
        label: inZen ? "Leave zen mode" : "Zen mode",
        icon: inZen ? <Minimize2 size={16} /> : <Maximize2 size={16} />,
        shortcut: shortcutLabel("zen"),
        keywords: "focus fullscreen distraction",
        run: toggleZen,
      },
      {
        id: "close-tab",
        group: "Commands",
        label: "Close current session",
        icon: <X size={16} />,
        shortcut: shortcutLabel("closeTab"),
        disabled: !focusedTab,
        run: () => focusedTab && closeTab(focusedTab),
      },
      {
        id: "lock",
        group: "Commands",
        label: "Lock vault",
        icon: <Lock size={16} />,
        shortcut: shortcutLabel("lock"),
        run: () => void handleLock(),
      },
      {
        id: "shortcuts",
        group: "Commands",
        label: "Keyboard shortcuts",
        icon: <Keyboard size={16} />,
        shortcut: "?",
        run: () => setShortcutsOpen(true),
      },
      {
        id: "new-group",
        group: "Commands",
        label: "New group",
        icon: <FolderPlus size={16} />,
        keywords: "folder username jump host defaults",
        disabled: !client.saveGroup,
        run: () => setEditingGroup(null),
      },
      {
        id: "save-workspace",
        group: "Commands",
        label: "Save open sessions as a workspace",
        icon: <Layers size={16} />,
        keywords: "layout restore tabs",
        disabled: tabs.length === 0,
        run: () => setNamingWorkspace(true),
      },
      ...prefs.workspaces.map<PaletteCommand>((w) => ({
        id: w.id,
        group: "Commands",
        label: `Open workspace: ${w.name}`,
        icon: <Layers size={16} />,
        run: () => void openWorkspace(w),
      })),
      nav("hosts", "Hosts", <Server size={16} />),
      nav("terminal", "Terminals", <SquareTerminal size={16} />),
      nav("sftp", "Files (SFTP)", <FolderTree size={16} />),
      nav("tunnels", "Port forwarding", <ArrowLeftRight size={16} />, "tunnel forward socks proxy"),
      nav("snippets", "Snippets", <Code size={16} />),
      ...SETTINGS.map(([id, label, where, keywords, element]) => ({
        id: `go-${id}`,
        group: "Navigate" as const,
        label,
        icon: <Settings2 size={16} />,
        keywords,
        run: () => {
          if (where === "appearance") setAppearanceTab("terminal");
          setView(where);
          goToSetting(element);
        },
      })),
      nav("keychain", "Keychain", <KeyRound size={16} />),
      nav("vault", "Vault & sync", <Vault size={16} />),
      nav(
        "appearance",
        "Appearance",
        <Palette size={16} />,
        "theme looks preferences settings options colours",
      ),
      nav("extensions", "Extensions", <Puzzle size={16} />),
      {
        id: "about",
        group: "Navigate",
        label: `About ${APP_NAME}`,
        icon: <Info size={16} />,
        keywords: "version licences licenses bug report",
        run: () => {
          setAppearanceTab("about");
          setView("appearance");
        },
      },
      ...prefs.extensions.flatMap((e) =>
        (e.views ?? []).map<PaletteCommand>((v, i) => ({
          id: `ext-${e.id}-${i}`,
          group: "Commands",
          label: `${e.name}: ${v.title}`,
          keywords: "extension server tools",
          icon: <Wrench size={16} />,
          disabled: !focusedTab,
          run: () => {
            setToolsView(`${e.id}/${i}`);
            setToolsOpen(true);
            setView("terminal");
          },
        })),
      ),
      ...snippets.map<PaletteCommand>((s) => ({
        id: `snip-${s.id}`,
        group: "Snippets",
        label: `Run snippet: ${s.label}`,
        hint: s.command.length > 40 ? `${s.command.slice(0, 40)}…` : s.command,
        icon: <Play size={16} />,
        disabled: !focusedTab,
        run: () => {
          setView("snippets");
          setSnippetRun({ id: s.id, nonce: Date.now() });
        },
      })),
    ];
    return list;
  }, [
    client.saveGroup,
    tabs,
    selectTab,
    handleImportOpenSsh,
    settings.theme,
    updateSettings,
    splitFocused,
    zoom,
    panes,
    inZen,
    toggleZen,
    focusedTab,
    closeTab,
    handleLock,
    snippets,
    prefs.workspaces,
    prefs.extensions,
    openWorkspace,
    client.messageRead,
    client.vaultsList,
    client.networkDevices,
    client.otherAppRead,
    closedTabs,
    reopenTab,
    prefs.layout.list,
    toggleSidebar,
    setAppearanceTab,
  ]);
  /** Read when the palette opens. Another command ran in the terminal draws nothing here. */
  const withPast = useMemo(() => {
    if (!paletteOpen || !focusedTab || focusedTab.disconnectedReason) return commands;
    const { sessionId } = focusedTab;
    const past = pastCommands(rememberedAs(focusedTab)).map<PaletteCommand>((text) => ({
      id: `past-${text}`,
      group: "Typed on this server",
      label: text,
      icon: <History size={16} />,
      // Enter stays with the user, so nothing runs that was only looked for.
      run: () => {
        setView("terminal");
        client
          .terminalWrite(sessionId, new TextEncoder().encode(text))
          .catch((err) => notify(errorText(err), "error"));
        focusTerminal();
      },
    }));
    return [...commands, ...past];
  }, [paletteOpen, focusedTab, commands, client, notify]);

  // ---------- render ----------
  if (!vault) {
    return (
      <main className="boot">
        {loadError ? (
          <div className="alert alert-error" role="alert">
            Couldn't open the vault: {loadError}
          </div>
        ) : (
          <>
            <Spinner size={20} /> <span className="muted">Opening vault…</span>
          </>
        )}
      </main>
    );
  }

  if (!vault.exists) {
    return (
      <OnboardingView
        client={client}
        oldVault={vault.oldVault}
        onSyncFolder={(syncFolder) => updatePrefs((p) => ({ ...p, syncFolder }))}
        onSyncServer={async (at) => {
          // The vault that just arrived may know this server. If not, the user picks it later.
          const known = await client.listHosts().catch(() => []);
          const host = known.find((h) => isAddressOf(h, at.address));
          if (host)
            updatePrefs((p) => ({
              ...p,
              syncServer: { hostId: host.id, folder: at.folder },
              autoSync: true,
            }));
          else
            notify(
              "Your vault is open. To keep it in step, save this server and choose it in Vault & sync.",
              "keep",
            );
        }}
        onOpened={async (st) => {
          setVault(st);
          if (st.notWritten)
            notify(
              `Your vault is open, but the sync folder could not be written: ${st.notWritten}. Other computers won't see changes from here until that works.`,
              "keep",
            );
          if (st.unlocked) await refreshVaultData();
        }}
        onComplete={async (st) => {
          takeTile(ACORN);
          setVault(st);
          await refreshVaultData();
        }}
      />
    );
  }

  if (!vault.unlocked) {
    return (
      <>
        <UnlockView
          client={client}
          vaultName={vault.vaultName}
          mascotUrl={settings.mascotUrl}
          onUnlocked={async (st) => {
            takeTile(ACORN);
            setVault(st);
            await refreshVaultData();
          }}
        />
        {/* What a message offers to open is in the vault. */}
        <ToastRegion toasts={toasts.filter((t) => !t.extra?.action)} onDismiss={dismiss} />
      </>
    );
  }

  const sftpSessions = tabs
    .filter((t) => !t.disconnectedReason)
    .map((t) => ({ sessionId: t.sessionId, title: t.title }));
  const sftpSid =
    sftpSessions.find((s) => s.sessionId === sftpSessionId)?.sessionId ??
    (focusedTab && !focusedTab.disconnectedReason ? focusedTab.sessionId : null) ??
    sftpSessions[0]?.sessionId ??
    null;
  const paneCount = paneIds(shownPanes).length;
  const splitTabs = tabs.filter((t) => paneIds(panes).includes(t.id));
  const { layout } = prefs;
  const recentHost = hosts.find((h) => h.id === (serverId ?? prefs.recentHostIds[0]));
  /** The map as a start: the page of the servers, always with the map on it. */
  const startMap = view === "start" && layout.start === "map";
  const page: View | "prompt" | "home" =
    view !== "start" && (view !== "server" || recentHost)
      ? view
      : hosts.length === 0
        ? "hosts"
        : view === "start" && (layout.start === "prompt" || layout.start === "home")
          ? layout.start
          : recentHost && !startMap
            ? "server"
            : "hosts";
  // The rows of a page come in the first time it is opened. After that it is simply there.
  if (shownPage.current.page !== page) {
    shownPage.current = { page, first: !seenPages.current.has(page) };
    seenPages.current.add(page);
  }
  const firstVisit = shownPage.current.first;
  const onTerminal = page === "terminal";
  const server = onTerminal
    ? (hosts.find((h) => h.id === focusedTab?.hostId) ?? null)
    : (recentHost ?? null);
  const serverTab = onTerminal
    ? focusedTab
    : (tabs.find((t) => t.hostId === server?.id && !t.disconnectedReason) ?? null);
  const serverConnected = !!serverTab && !serverTab.disconnectedReason;
  const headerOnTerminal = onTerminal && !!focusedTab && (!tabsOnTop(layout) || layout.way);
  const showServerHeader = page === "server" || headerOnTerminal;
  const filesShown = filesBeside && layout.files === "beside" && onTerminal && serverConnected;
  const lastSeen = (h: HostSummary) => {
    const at = prefs.lastConnected[h.id];
    return at ? formatAgo(at) : "Never connected";
  };
  const openServer = (h: HostSummary) => {
    setServerId(h.id);
    const open = tabs.find((t) => t.hostId === h.id);
    if (open) selectTab(open.id);
    else setView("server");
  };
  const tunnelOptions = {
    client,
    hosts,
    sessionForHost: (id: string) =>
      tabs.find((t) => t.hostId === id && !t.disconnectedReason)?.sessionId ?? null,
    connectForTunnel: async (h: HostSummary) => {
      const sid = await connectHost(h);
      setView(view);
      return sid;
    },
    notify,
  };
  /** The page sends to the focused session, so that is this server's if it has one. */
  const showSnippets = (h: HostSummary) => {
    const here = (t: SessionTabState) => t.hostId === h.id && !t.disconnectedReason;
    const tab = focusedTab && here(focusedTab) ? focusedTab : tabs.find(here);
    if (tab) handleFocusPane(tab.id);
    setView("snippets");
  };
  const hostLinks: HostLinks = {
    tabs,
    activity,
    onSession: selectTab,
    tunnels: tunnelOptions,
    snippets,
    onSnippets: (h) => showSnippets(h),
    onSnippet: (h, x) => {
      showSnippets(h);
      setSnippetRun({ id: x.id, nonce: Date.now() });
    },
  };
  const openFiles = (tab: SessionTabState) => {
    setFilesAt(null);
    setSftpSessionId(tab.sessionId);
    if (layout.files === "page") return setView("sftp");
    if (!onTerminal || tab.id !== focusedId) {
      selectTab(tab.id);
      setFilesBeside(true);
    } else setFilesBeside((o) => !o);
  };
  const openEntity = (tab: SessionTabState, entity: Entity) => {
    if (entity.kind === "path") {
      // SFTP starts in the home folder and knows no `~`.
      if (!filesShown || tab.id !== focusedId) openFiles(tab);
      setFilesAt({ sessionId: tab.sessionId, path: entity.path.replace(/^~\//, "./") });
      return;
    }
    reachPort(client, tab, entity.port, entity.url)
      .then((url) => {
        notify(`Port ${entity.port} of ${tab.title} is now at ${new URL(url).host}`, "success");
        handleOpenLink(url);
      })
      .catch((err) => notify(errorText(err), "error"));
  };
  /** What a right click on a server or a session offers. */
  const menuOf = (target: Element, e: MouseEvent) => {
    const terminal = target.closest<HTMLElement>("[data-terminal-id]");
    if (terminal) {
      // A program that uses the mouse, such as htop, gets this click. Shift keeps it here.
      if (target.closest(".enable-mouse-events") && !e.shiftKey) return null;
      const ask = (what: TerminalAction) => () =>
        terminal.dispatchEvent(new CustomEvent(TERMINAL_ACTION, { detail: what }));
      return {
        label: "Terminal",
        items: [
          { id: "copy", label: "Copy", run: ask("copy") },
          { id: "paste", label: "Paste", run: ask("paste") },
          { id: "find", label: "Find", run: ask("find") },
          { id: "all", label: "Select all", run: ask("all") },
          { id: "right", label: "Split right", run: () => splitFocused("row") },
          { id: "down", label: "Split down", run: () => splitFocused("column") },
        ],
      };
    }
    const session = target.closest<HTMLElement>("[data-tab-id]")?.dataset.tabId;
    const tab = tabs.find((t) => t.id === session);
    if (tab)
      return {
        label: tab.customTitle ?? tab.title,
        items: [
          { id: "show", label: "Show", run: () => selectTab(tab.id) },
          ...(!tab.disconnectedReason && client.sftpListDir
            ? [
                {
                  id: "files",
                  label: "Files",
                  run: () => {
                    if (tab.id !== focusedId || !filesShown) openFiles(tab);
                  },
                },
              ]
            : []),
          {
            id: "rename",
            label: "Rename",
            run: () =>
              target
                .closest("[data-tab-id]")
                ?.querySelector('[role="tab"]')
                ?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true })),
          },
          { id: "close", label: "Close session", run: () => closeTab(tab) },
        ],
      };
    const id = target.closest<HTMLElement>("[data-host]")?.dataset.host;
    const host = hosts.find((h) => h.id === id);
    if (!host) return null;
    const isOpen = tabs.some((t) => t.hostId === host.id && !t.disconnectedReason);
    const copy = (text: string) =>
      void navigator.clipboard?.writeText(text).then(() => notify(`Copied ${text}`, "success"));
    return {
      label: host.label,
      items: [
        {
          id: "connect",
          label: isOpen ? "New session" : "Connect",
          run: () => void connectHost(host),
        },
        {
          id: "details",
          label: "Details",
          run: () => {
            setServerId(host.id);
            setView("server");
          },
        },
        ...(client.launchExternalTerminal && host.preferredTerminal
          ? [
              {
                id: "external",
                label: "Open in your terminal",
                run: () => void handleLaunchExternal(host),
              },
            ]
          : []),
        { id: "edit", label: "Edit", run: () => setEditingHost(host) },
        { id: "duplicate", label: "Duplicate", run: () => duplicateHost(host) },
        { id: "address", label: "Copy address", run: () => copy(host.hostname) },
        {
          id: "command",
          label: "Copy SSH command",
          run: () =>
            copy(
              `ssh${host.port === 22 ? "" : ` -p ${host.port}`} ${host.username ? `${host.username}@` : ""}${host.hostname}`,
            ),
        },
      ],
    };
  };
  const showSection = (s: ServerSection) => {
    if (s === "details") {
      if (server) setServerId(server.id);
      setView("server");
    } else if (serverTab && s === "files") {
      if (!filesShown) openFiles(serverTab);
    } else if (serverTab) {
      setFilesBeside(false);
      selectTab(serverTab.id);
    }
  };
  /** A production session is on its guard, also one marked so after it was opened. */
  const isGuarded = (t: SessionTabState) =>
    (settings.guardCommands ?? true) &&
    (t.isProd || isProtected(hosts.find((h) => h.id === t.hostId)?.environment));
  /** To the one terminal the page names, never to the panels of a broadcast. */
  const sendSnippet = async (text: string, title: string): Promise<boolean> => {
    if (!focusedTab) return false;
    const risk = isGuarded(focusedTab) ? holdBack(text, "", "") : null;
    if (risk) {
      const yes = await new Promise<boolean>((answer) =>
        setRiskyRun({ title, why: risk.why, answer }),
      );
      setRiskyRun(null);
      if (!yes) return false;
    }
    await client.terminalWrite(focusedTab.sessionId, new TextEncoder().encode(text));
    touch();
    return true;
  };
  const renameTab = (id: string, title: string | null) =>
    setTabs((prev) =>
      prev.map((t) => (t.id === id ? { ...t, customTitle: title ?? undefined } : t)),
    );
  /** A connection being opened hides the terminals, so nothing typed may reach them. */
  const covered = !!attempt && view === "terminal";
  const paneTools = (
    <PaneTools
      count={paneCount}
      zoomed={zoom}
      broadcast={broadcast}
      onSplit={splitFocused}
      onZoom={() => {
        setZoomed((z) => !z);
        backToTyping();
      }}
      onArrange={(kind) => {
        setZoomed(false);
        setPanes((p) => arrange(paneIds(p), kind));
        backToTyping();
      }}
      onMove={() => {
        const next = stepPane(panes, focusedId, 1);
        if (focusedId && next) setPanes(swapPanes(panes, focusedId, next));
        backToTyping();
      }}
      onHide={hidePane}
      onBroadcast={() => {
        toggleBroadcast();
        backToTyping();
      }}
      onZen={toggleZen}
    />
  );
  const tabStrip = tabs.length > 0 && tabsOnTop(layout) && (
    <TabStrip
      tabs={tabs}
      hostColors={prefs.hostColors}
      focusedId={focusedId}
      inTerminalView={onTerminal}
      activity={activity}
      tools={layout.way || headerOnTerminal ? undefined : paneTools}
      onSelect={selectTab}
      onClose={closeTab}
      onReorder={(ids) =>
        setTabs((prev) => {
          const byId = new Map(prev.map((t) => [t.id, t]));
          const next = ids.flatMap((id) => byId.get(id) ?? []);
          // Tabs opened mid-drag keep their place at the end.
          return [...next, ...prev.filter((t) => !ids.includes(t.id))];
        })
      }
      onRename={renameTab}
      onNew={() => setPaletteOpen(true)}
    />
  );
  const navView: View =
    page === "prompt" || page === "home" || (startMap && hosts.length > 0) ? "start" : page;
  const showView = (next: View) => {
    // Already there: nothing appears that would take the keyboard back from the button.
    if (next === "terminal" && view === "terminal") backToTyping();
    setView(next);
  };
  const rail = (
    <NavRail
      view={navView}
      mascotUrl={settings.mascotUrl}
      sessionCount={tabs.length}
      start={layout.start !== "server" && hosts.length > 0}
      onShowList={layout.list || peek ? undefined : toggleSidebar}
      onView={showView}
      onLock={() => void handleLock()}
    />
  );
  const serverTree = (
    <ServerTree
      hosts={hosts}
      unread={unread !== null}
      groups={groups}
      tabs={tabs}
      activity={activity}
      selectedId={showServerHeader || onTerminal ? (server?.id ?? null) : null}
      focusedId={onTerminal ? focusedId : null}
      showSessions={!tabsOnTop(layout)}
      order={layout.order}
      commands={running}
      width={layout.listWidth}
      folded={prefs.foldedGroups}
      onFold={(key) =>
        updatePrefs((p) => ({
          ...p,
          foldedGroups: p.foldedGroups.includes(key)
            ? p.foldedGroups.filter((k) => k !== key)
            : [...p.foldedGroups, key],
        }))
      }
      open={layout.list}
      onToggle={toggleSidebar}
      onWidth={(listWidth) => setLayout({ listWidth })}
      onSelect={(h) => {
        setPeek(false);
        openServer(h);
      }}
      onSession={selectTab}
      onCloseSession={closeTab}
      onRenameSession={renameTab}
      onAdd={() => setEditingHost(null)}
      onPalette={() => setPaletteOpen(true)}
    />
  );

  return (
    <MotionConfig reducedMotion={settings.animationLevel === "full" ? "user" : "always"}>
      <HostIcons.Provider value={hostIconUrls}>
        <div
          ref={shellRef}
          className={`shell${inZen ? " is-zen" : ""}${overlayTitleBar ? " has-overlay-titlebar" : ""}${showServerHeader && paneCount < 2 ? " has-server-head" : ""}`}
        >
          {!inZen && (layout.list || layout.icons) && (
            <div className="sidebar">
              {rail}
              {layout.list && serverTree}
            </div>
          )}
          {!inZen && !layout.list && (
            <SidebarPeek open={peek} onOpen={setPeek}>
              {!layout.icons && rail}
              {serverTree}
            </SidebarPeek>
          )}

          <div className="main">
            {!inZen &&
              (layout.list || layout.icons ? (
                tabStrip
              ) : (
                <TopBar
                  view={navView}
                  mascotUrl={settings.mascotUrl}
                  tabs={tabStrip}
                  onShowList={toggleSidebar}
                  onView={showView}
                  onPalette={() => setPaletteOpen(true)}
                  onLock={() => void handleLock()}
                />
              ))}
            {!inZen && showServerHeader && (
              <ServerHeader
                host={server}
                session={serverTab}
                section={!onTerminal ? "details" : filesShown ? "files" : "terminal"}
                connected={serverConnected}
                connecting={!!server && connectingIds.has(server.id)}
                onSection={showSection}
                onConnect={() => server && void connectHost(server)}
                onEdit={() => server && setEditingHost(server)}
                way={layout.way}
                tools={headerOnTerminal ? paneTools : undefined}
                toolsRef={setHeadTools}
              />
            )}

            {broadcast && view === "terminal" && (
              <div className="broadcast-banner" role="status">
                Broadcasting keystrokes to {visibleIds.size} panels
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => {
                    setBroadcastTo(null);
                    backToTyping();
                  }}
                >
                  Stop
                </button>
              </div>
            )}

            <div className="stage" ref={stageRef}>
              <div
                className={`workspace${paneCount > 1 ? " is-split" : ""}`}
                hidden={view !== "terminal"}
              >
                {attempt && view === "terminal" && (
                  <ConnectTimeline
                    attempt={attempt}
                    awaitingSignIn={attempt.state === "connecting" && authPrompts.length > 0}
                    onRetry={(a) => {
                      if (a.host) void connectHost(a.host);
                      else if (a.quickTarget) void quickConnect(a.quickTarget);
                    }}
                    onEdit={(h) => {
                      setAttempt(null);
                      setView("hosts");
                      setEditingHost(h);
                    }}
                    onOther={(h, address) => void connectAt(h, address)}
                    onDismiss={cancelAttempt}
                  />
                )}
                {tabs.length === 0 && !attempt && view === "terminal" && (
                  <StartPage
                    hosts={recentFirst(hosts, prefs.recentHostIds)}
                    onConnect={(h) => void connectHost(h)}
                    onBrowse={() => setView("hosts")}
                    onAdd={() => setEditingHost(null)}
                    onQuickConnect={() => setPaletteOpen(true)}
                  />
                )}
                {tabs.map((t) => {
                  const box = placed.panes.get(t.id);
                  const inHeader =
                    showServerHeader && !inZen && paneCount < 2 && t.id === focusedId;
                  // The panel at the top right has the way out of zen mode in its bar.
                  const corner = inZen && box && box.y < 0.001 && box.x + box.w > 0.999 && (
                    <IconButton
                      label="Leave zen mode"
                      shortcut={shortcutLabel("zen")}
                      className="zen-exit"
                      onClick={toggleZen}
                    >
                      <Minimize2 size={15} />
                    </IconButton>
                  );
                  const color = t.hostId ? prefs.hostColors[t.hostId] : undefined;
                  return (
                    <div
                      key={t.id}
                      data-slot={t.id}
                      className={`slot${box?.x ? " edge-left" : ""}${box?.y ? " edge-top" : ""}`}
                      hidden={!box}
                      inert={covered}
                      style={box && boxStyle(box)}
                    >
                      <PaneBar
                        tab={t}
                        tabs={tabs}
                        panes={box ? splitTabs : []}
                        split={!!box && paneCount > 1}
                        activity={activity.get(t.id) ?? "connected"}
                        focused={t.id === focusedId}
                        color={color}
                        corner={corner}
                        onFocus={handleFocusPane}
                      >
                        {(bar) => (
                          <Fallback what="This terminal">
                            <TerminalTab
                              tab={t}
                              visible={view === "terminal" && !!box}
                              focused={t.id === focusedId && !covered}
                              color={color}
                              activity={activity.get(t.id) ?? "connected"}
                              settings={settings}
                              guarded={
                                isGuarded(t) ||
                                ((settings.guardCommands ?? true) && broadcast && visibleProd)
                              }
                              snippets={oneLiners}
                              findSignal={t.id === focusedId ? findSignal : 0}
                              subscribe={subscribeTab}
                              onWrite={handleWrite}
                              onResize={handleResize}
                              onAck={handleAck}
                              onZoom={handleZoom}
                              onOpenLink={handleOpenLink}
                              onOpenEntity={openEntity}
                              onReconnect={(tab) =>
                                void reconnect(tab.id, tab.reconnect?.attempt ?? 1)
                              }
                              onStopReconnect={stopReconnect}
                              onRecord={handleRecord}
                              readClipboard={readClipboard}
                              readPicture={readPicture}
                              onClose={closeTab}
                              onFocus={handleFocusPane}
                              onBell={handleBell}
                              onTitle={handleTitle}
                              onCommandDone={handleCommandDone}
                              onCommandStart={handleCommandStart}
                              onCommandLeft={handleCommandLeft}
                              onFolder={handleFolder}
                              onPutFile={client.putFile ? putFile : undefined}
                              onNotify={notify}
                              onToggleTools={
                                client.runExtension
                                  ? (tab) => {
                                      setToolsOpen((o) => !(o && tab.id === focusedId));
                                      handleFocusPane(tab.id);
                                    }
                                  : undefined
                              }
                              toolsOpen={toolsOpen && t.id === focusedId}
                              corner={paneCount > 1 ? undefined : corner}
                              toolsIn={bar ?? (inHeader ? (headTools ?? "soon") : null)}
                              onOpenSftp={
                                // The header has a page for that.
                                client.sftpListDir && !inHeader
                                  ? (tab) => {
                                      openFiles(tab);
                                    }
                                  : undefined
                              }
                            />
                          </Fallback>
                        )}
                      </PaneBar>
                    </div>
                  );
                })}
                {openings.map((o) => {
                  const box = placed.panes.get(o.tabId);
                  return (
                    box && (
                      <div
                        key={o.tabId}
                        data-slot={o.tabId}
                        className={`slot${box.x ? " edge-left" : ""}${box.y ? " edge-top" : ""}`}
                        style={boxStyle(box)}
                      >
                        <OpeningPane title={o.title} onCancel={() => cancelAttempt(o)} />
                      </div>
                    )
                  );
                })}
                {placed.seams.map((seam) => (
                  <SplitHandle
                    key={seam.path}
                    seam={seam}
                    onRatio={(r) => setPanes((p) => setRatio(p, seam.path, r))}
                  />
                ))}
              </div>
              {toolsOpen && view === "terminal" && focusedTab && !focusedTab.disconnectedReason && (
                <Fallback what="This panel">
                  <ToolsPanel
                    waiting={null}
                    client={client}
                    extensions={prefs.extensions}
                    session={{
                      sessionId: focusedTab.sessionId,
                      title: focusedTab.customTitle || focusedTab.title,
                      protected: focusedTab.isProd,
                    }}
                    selected={toolsView}
                    onSelect={setToolsView}
                    onType={(command) => {
                      // Straight to this session: a command built from this server's list must not be
                      // broadcast to the other panels.
                      void client
                        .terminalWrite(focusedTab.sessionId, new TextEncoder().encode(command))
                        .catch((err) => notify(errorText(err), "error"));
                      focusTerminal();
                    }}
                    onAddExtensions={() => setView("extensions")}
                    onClose={() => {
                      setToolsOpen(false);
                      focusTerminal();
                    }}
                    notify={notify}
                  />
                </Fallback>
              )}

              {filesShown && focusedTab && (
                <aside
                  className="files-beside"
                  aria-label={`Files on ${focusedTab.title}`}
                  style={{ width: `${layout.filesWidth}rem` }}
                >
                  <PanelHandle
                    label="Resize files"
                    side="right"
                    width={layout.filesWidth}
                    range={FILES_WIDTH}
                    onWidth={(filesWidth) => setLayout({ filesWidth })}
                  />
                  <Fallback what="This panel">
                    <SftpView
                      waiting={<Spinner />}
                      client={client}
                      sessions={sftpSessions}
                      sessionId={focusedTab.sessionId}
                      onSessionChange={(id) => {
                        const t = tabs.find((x) => x.sessionId === id);
                        if (t) selectTab(t.id);
                      }}
                      hosts={[]}
                      onConnect={() => {}}
                      onGoHosts={() => setView("hosts")}
                      onAddHost={() => setEditingHost(null)}
                      notify={notify}
                      goTo={filesAt}
                      shellFolder={folders.get(focusedTab.id)}
                      follow={prefs.followShell}
                      onFollow={(followShell) => updatePrefs((p) => ({ ...p, followShell }))}
                      onCloseBeside={() => {
                        setFilesBeside(false);
                        focusTerminal();
                      }}
                    />
                  </Fallback>
                </aside>
              )}

              {view !== "terminal" && (
                <div key={page} className={`page${firstVisit ? " page-enter" : ""}`}>
                  <Fallback what="This page">
                    <InTurn now={!firstVisit}>
                      {page === "server" && server && (
                        <ServerDetails
                          host={server}
                          hosts={hosts}
                          credentials={credentials}
                          last={lastSeen(server)}
                          connected={serverConnected}
                          connecting={connectingIds.has(server.id)}
                          links={hostLinks}
                          onSelect={openServer}
                        />
                      )}
                      {page === "prompt" && (
                        <Launcher
                          hosts={hosts}
                          groups={groups}
                          tabs={tabs}
                          activity={activity}
                          lastConnected={lastSeen}
                          onOpen={(h) => {
                            const open = tabs.find((t) => t.hostId === h.id);
                            if (open) selectTab(open.id);
                            else void connectHost(h);
                          }}
                          onQuickConnect={(t) => void quickConnect(t)}
                          onAdd={() => setEditingHost(null)}
                        />
                      )}
                      {page === "home" && (
                        <Home
                          hosts={hosts}
                          tabs={tabs}
                          activity={activity}
                          commands={running}
                          recentIds={prefs.recentHostIds}
                          lastConnected={lastSeen}
                          onSession={selectTab}
                          onOpen={(h) => void connectHost(h)}
                          onBrowse={() => setView("hosts")}
                          onAdd={() => setEditingHost(null)}
                        />
                      )}
                      {page === "hosts" && (
                        <HostsView
                          hosts={hosts}
                          unread={unread}
                          onReadAgain={readAgain}
                          groups={groups}
                          credentials={credentials}
                          details={prefs.hostDetails}
                          onDetailsChange={(open) =>
                            updatePrefs((p) => ({ ...p, hostDetails: open }))
                          }
                          layout={startMap ? "map" : prefs.hostsLayout}
                          recentHostIds={prefs.recentHostIds}
                          hostColors={prefs.hostColors}
                          lastConnected={prefs.lastConnected}
                          connectingIds={connectingIds}
                          openSessionsByHost={openSessionsByHost}
                          onLayoutChange={(l) => {
                            updatePrefs((p) => ({ ...p, hostsLayout: l }));
                            if (startMap) setView("hosts");
                          }}
                          onConnect={(h) => void connectHost(h)}
                          onEdit={(h) => setEditingHost(h)}
                          onEditGroup={client.saveGroup ? setEditingGroup : undefined}
                          onDuplicate={duplicateHost}
                          onOpenAll={openGroup}
                          onAdd={(address) => {
                            setNewAddress(address);
                            setEditingHost(null);
                          }}
                          links={hostLinks}
                          onImport={() => void handleImportOpenSsh()}
                          onImportOther={
                            client.otherAppRead ? () => setImportingOther(true) : undefined
                          }
                          onFromMessage={
                            client.messageRead ? () => setReadingMessage(true) : undefined
                          }
                          onFindDevices={
                            client.networkDevices ? () => setFindingDevices(true) : undefined
                          }
                          onQuickConnect={(t) => void quickConnect(t)}
                          client={client}
                          onPlace={client.placeHost ? handlePlaceHost : undefined}
                          onAddress={(h, address) =>
                            updatePrefs((p) => ({
                              ...p,
                              hostAddresses: { ...p.hostAddresses, [h.id]: address },
                            }))
                          }
                          onLaunchExternal={
                            client.launchExternalTerminal
                              ? (h) => void handleLaunchExternal(h)
                              : undefined
                          }
                          workspaces={prefs.workspaces}
                          onOpenWorkspace={(w) => void openWorkspace(w)}
                          onDeleteWorkspace={(id) =>
                            updatePrefs((p) => ({
                              ...p,
                              workspaces: p.workspaces.filter((w) => w.id !== id),
                            }))
                          }
                        />
                      )}
                      {view === "sftp" && (
                        <SftpView
                          client={client}
                          sessions={sftpSessions}
                          sessionId={sftpSid}
                          onSessionChange={setSftpSessionId}
                          hosts={recentFirst(hosts, prefs.recentHostIds)}
                          onConnect={filesOn}
                          onGoHosts={() => setView("hosts")}
                          onAddHost={() => setEditingHost(null)}
                          notify={notify}
                          goTo={filesAt}
                        />
                      )}
                      {view === "tunnels" && (
                        <TunnelsView {...tunnelOptions} onAddHost={() => setEditingHost(null)} />
                      )}
                      {view === "snippets" && (
                        <SnippetsView
                          client={client}
                          targetTitle={
                            focusedTab && !focusedTab.disconnectedReason
                              ? fullName(focusedTab, tabs)
                              : null
                          }
                          sessions={tabs
                            .filter((t) => !t.disconnectedReason)
                            .map((t) => ({
                              sessionId: t.sessionId,
                              title: t.customTitle ?? t.title,
                              environment: t.environment,
                            }))}
                          onSend={sendSnippet}
                          onOpenTerminal={(id) => {
                            waitingSnippet.current = id;
                            setView("terminal");
                          }}
                          onSnippetsChanged={setSnippets}
                          notify={notify}
                          runRequest={snippetRun}
                        />
                      )}
                      {view === "keychain" && (
                        <KeychainView
                          client={client}
                          credentials={credentials}
                          unread={unread}
                          onReadAgain={readAgain}
                          onCreateCredential={handleCreateCredential}
                          hosts={hosts}
                          onEditHost={setEditingHost}
                          notify={notify}
                          sessions={sftpSessions}
                          onCredentialsChanged={() => void refreshVaultData()}
                        />
                      )}
                      {view === "vault" && (
                        <VaultView
                          client={client}
                          notify={notify}
                          hosts={hosts}
                          onToKey={
                            client.hostToKey
                              ? (id) =>
                                  new Promise((closed) => {
                                    const host = hosts.find((h) => h.id === id);
                                    if (host) setToKey({ host, closed });
                                    else closed();
                                  })
                              : undefined
                          }
                          onOpenItem={(id) => {
                            const host = savedHosts.find((h) => h.id === id);
                            if (host) setEditingHost(host);
                            else setView("keychain");
                          }}
                          syncServer={prefs.syncServer}
                          onSyncServer={(syncServer) => {
                            updatePrefs((p) => ({ ...p, syncServer }));
                            setSyncRound((n) => n + 1);
                          }}
                          syncFolder={prefs.syncFolder}
                          onSyncFolder={(syncFolder) => {
                            updatePrefs((p) => ({ ...p, syncFolder, syncServer: null }));
                            setSyncRound((n) => n + 1);
                          }}
                          lockMinutes={prefs.lockMinutes}
                          lockWithScreen={prefs.lockWithScreen}
                          agentSocket={prefs.agentSocket}
                          onAgentSocket={(agentSocket) =>
                            updatePrefs((p) => ({ ...p, agentSocket }))
                          }
                          onAutoLock={(lock) => updatePrefs((p) => ({ ...p, ...lock }))}
                          autoSync={prefs.autoSync}
                          onAutoSync={(autoSync) => updatePrefs((p) => ({ ...p, autoSync }))}
                          onLock={() => void handleLock()}
                          onVaultChanged={() => void refreshVaultData()}
                        />
                      )}
                      {view === "appearance" && (
                        <AppearanceView
                          key={appearance.asked}
                          initialTab={appearance.tab}
                          client={client}
                          settings={settings}
                          onUpdate={updateSettings}
                          notify={notify}
                          layout={layout}
                          onLayout={setLayout}
                          looks={prefs.looks}
                          onLooksChange={(looks) => updatePrefs((p) => ({ ...p, looks }))}
                        />
                      )}
                      {view === "extensions" && (
                        <ExtensionsView
                          client={client}
                          added={prefs.extensions}
                          onChange={(extensions) => updatePrefs((p) => ({ ...p, extensions }))}
                          notify={notify}
                        />
                      )}
                    </InTurn>
                  </Fallback>
                </div>
              )}
            </div>

            {composing && view === "terminal" && focusedTab && (
              <ComposeBar
                targets={{
                  one: liveTabs.filter((t) => t.id === focusedTab.id),
                  panels: liveTabs.filter((t) => visibleIds.has(t.id)),
                  all: liveTabs,
                }}
                onSend={(sessionId, data) => {
                  void client.terminalWrite(sessionId, data).catch(() => {});
                  touch();
                }}
                onClose={() => setComposing(false)}
              />
            )}

            {!inZen && tabs.length > 0 && (
              <StatusBar
                focused={view === "terminal" ? focusedTab : null}
                sessionCount={tabs.length}
                onShortcuts={() => setShortcutsOpen(true)}
              />
            )}
            {shortcutsOpen && <ShortcutsModal onClose={() => setShortcutsOpen(false)} />}
          </div>

          {editingGroup !== undefined && (
            <GroupPanel
              key={`${editingGroup?.id}:${editingGroup?.revision}`}
              group={editingGroup}
              groups={groups}
              hosts={savedHosts}
              credentials={credentials}
              onSave={handleSaveGroup}
              onDelete={handleDeleteGroup}
              onLoadNewer={setEditingGroup}
              onClose={() => setEditingGroup(undefined)}
            />
          )}

          {editingHost !== undefined && (
            <HostEditorPanel
              key={`${editingHost?.id}:${editingHost?.revision}:${copiedHost?.id}`}
              onLoadNewer={setEditingHost}
              host={editingHost && savedOf(editingHost)}
              copyOf={copiedHost && savedOf(copiedHost)}
              onDuplicate={duplicateHost}
              address={newAddress}
              allHosts={savedHosts}
              groups={groups}
              onCreateGroup={
                client.saveGroup
                  ? (label) =>
                      handleSaveGroup({ label, username: null, credentialId: null, jumpHosts: [] })
                  : undefined
              }
              credentials={credentials}
              detectTerminals={detectTerminals}
              onSave={handleSaveHost}
              onDelete={editingHost ? handleDeleteHost : undefined}
              onCreateCredential={handleCreateCredential}
              color={prefs.hostColors[(editingHost ?? copiedHost)?.id ?? ""] ?? null}
              onColorChange={(id, color) =>
                updatePrefs((p) => {
                  const hostColors = { ...p.hostColors };
                  if (color) hostColors[id] = color;
                  else delete hostColors[id];
                  return { ...p, hostColors };
                })
              }
              icons={prefs.icons}
              icon={prefs.hostIcons[(editingHost ?? copiedHost)?.id ?? ""] ?? null}
              onIconChange={(id, icon) =>
                updatePrefs((p) => {
                  const hostIcons = { ...p.hostIcons };
                  if (icon) hostIcons[id] = icon;
                  else delete hostIcons[id];
                  return { ...p, hostIcons };
                })
              }
              onAddIcon={(icon) => {
                const next = { ...prefs, icons: [...prefs.icons, icon] };
                if (!saveUiPrefs(next)) return false;
                updatePrefs((p) => ({ ...p, icons: [...p.icons, icon] }));
                return true;
              }}
              onDeleteIcon={(id) =>
                updatePrefs((p) => ({
                  ...p,
                  icons: p.icons.filter((i) => i.id !== id),
                  hostIcons: Object.fromEntries(
                    Object.entries(p.hostIcons).filter(([, icon]) => icon !== id),
                  ),
                }))
              }
              onClose={() => {
                setEditingHost(undefined);
                setNewAddress(undefined);
                setCopiedHost(undefined);
              }}
            />
          )}

          {keyQuestions[0] && (
            <HostKeyDialog
              key={
                keyQuestions[0].pending.kind === "tab"
                  ? keyQuestions[0].pending.tabId
                  : attemptIdOf(keyQuestions[0].pending)
              }
              issue={keyQuestions[0].issue}
              busy={hostKeyBusy}
              onTrustAndRetry={(h, p, a, k) => void handleTrustAndRetry(h, p, a, k)}
              onRemoveOldKey={(h, p) => void handleRemoveOldKey(h, p)}
              onCancel={dropKeyQuestion}
            />
          )}

          {riskyRun && focusedTab && (
            <ConfirmDialog
              title={`Run “${riskyRun.title}” on ${focusedTab.title}?`}
              body={`${riskyRun.why}.`}
              confirmLabel="Run it"
              onCancel={() => riskyRun.answer(false)}
              onConfirm={() => riskyRun.answer(true)}
            />
          )}

          {toKey && (
            <ToKeyDialog
              client={client}
              host={toKey.host}
              sharing={
                hosts.filter(
                  (h) => h.id !== toKey.host.id && h.credentialId === toKey.host.credentialId,
                ).length
              }
              onEvent={(e) => dispatchTabEvent(TO_KEY, e)}
              onSwitched={() => {
                clearAuthPrompt(TO_KEY);
                void refreshVaultData();
              }}
              onClose={() => {
                clearAuthPrompt(TO_KEY);
                toKey.closed();
                setToKey(null);
              }}
            />
          )}
          {authPrompts[0] && (
            <AuthPromptDialog
              key={authPrompts[0].prompt.promptId}
              prompt={authPrompts[0].prompt}
              onRespond={(answers, save) =>
                handleAuthRespond(authPrompts[0].prompt.promptId, answers, save)
              }
            />
          )}

          {importingOther && (
            <OtherAppDialog
              client={client}
              onClose={() => setImportingOther(false)}
              onImported={(n) => {
                setImportingOther(false);
                void refreshVaultData();
                notify(`Imported ${n} ${n === 1 ? "host" : "hosts"}.`, "success");
              }}
            />
          )}

          {choosingVault && (
            <VaultsDialog client={client} onClose={() => setChoosingVault(false)} />
          )}

          {readingMessage && (
            <MessageDialog
              client={client}
              onClose={() => setReadingMessage(false)}
              onAdded={(n, copied) => {
                setReadingMessage(false);
                void refreshVaultData();
                if (copied)
                  notify("The message is still in your clipboard. Copy something else.", "error");
                notify(`Added ${n} ${n === 1 ? "host" : "hosts"}.`, "success");
              }}
            />
          )}

          {findingDevices && (
            <NetworkDialog
              client={client}
              onClose={() => setFindingDevices(false)}
              onImported={(n) => {
                setFindingDevices(false);
                void refreshVaultData();
                notify(`Added ${n} ${n === 1 ? "host" : "hosts"}.`, "success");
              }}
            />
          )}

          {importReport && (
            <Modal
              title="Import finished"
              onClose={() => setImportReport(null)}
              footer={
                <button type="button" className="btn" onClick={() => setImportReport(null)}>
                  Done
                </button>
              }
            >
              <ImportFollowUp
                client={client}
                report={importReport}
                onKeysImported={() => void refreshVaultData()}
              />
            </Modal>
          )}

          {unsentCopies && (
            <UnsentCopies
              copies={unsentCopies}
              onDiscard={client.editsDiscard?.bind(client)}
              onClose={() => setUnsentCopies(null)}
              notify={notify}
            />
          )}

          {namingWorkspace && (
            <WorkspaceDialog
              count={tabs.length}
              onSave={(name) => {
                setNamingWorkspace(false);
                saveWorkspace(name);
              }}
              onClose={() => setNamingWorkspace(false)}
            />
          )}
          {openingAll && (
            <ConfirmDialog
              title={`Open ${openingAll.length} ${openingAll.some((h) => isProtected(h.environment)) ? "servers, also in production" : "servers"}?`}
              body={`Each gets a session of its own: ${openingAll.map((h) => h.label).join(", ")}.`}
              confirmLabel={`Open ${openingAll.length}`}
              onCancel={() => setOpeningAll(null)}
              onConfirm={() => {
                setOpeningAll(null);
                void openHosts(openingAll);
              }}
            />
          )}
          <ContextMenu find={menuOf} />
          {confirmBroadcast && (
            <ConfirmDialog
              title="Broadcast to a production host?"
              body="Everything you type will be sent to every panel on screen, including a production session."
              confirmLabel="Broadcast"
              onCancel={() => setConfirmBroadcast(false)}
              onConfirm={() => {
                setConfirmBroadcast(false);
                setBroadcastTo(visibleKey);
              }}
            />
          )}

          <CommandPalette
            open={paletteOpen}
            hosts={hosts}
            recentHostIds={prefs.recentHostIds}
            commands={withPast}
            onClose={() => setPaletteOpen(false)}
            onConnectHost={(h) => void connectHost(h)}
            hostVerbs={[
              { word: "edit", label: "Edit", run: setEditingHost },
              { word: "files", label: "Files on", run: (h) => void filesOn(h) },
            ]}
            onQuickConnect={(t) => void quickConnect(t)}
          />

          <ToastRegion toasts={toasts} onDismiss={dismiss} />
        </div>
      </HostIcons.Provider>
    </MotionConfig>
  );
}

const percent = (n: number) => `${n * 100}%`;
const boxStyle = ({ x, y, w, h }: Box): React.CSSProperties => ({
  left: percent(x),
  top: percent(y),
  width: percent(w),
  height: percent(h),
});

/** The draggable line between two parts. Double-click makes them equal. */
function SplitHandle({ seam, onRatio }: { seam: Seam; onRatio: (r: number) => void }) {
  const { dir, ratio, box } = seam;
  const row = dir === "row";
  return (
    // biome-ignore lint/a11y/useSemanticElements: a draggable separator has no native element
    <div
      className={`split-handle split-handle-${dir}`}
      style={
        row
          ? { left: percent(box.x + box.w * ratio), top: percent(box.y), height: percent(box.h) }
          : { top: percent(box.y + box.h * ratio), left: percent(box.x), width: percent(box.w) }
      }
      role="separator"
      aria-orientation={row ? "vertical" : "horizontal"}
      aria-label="Resize panels"
      aria-valuenow={Math.round(ratio * 100)}
      tabIndex={0}
      onDoubleClick={() => onRatio(0.5)}
      onKeyDown={(e) => {
        if (e.key === (row ? "ArrowLeft" : "ArrowUp")) onRatio(ratio - 0.05);
        else if (e.key === (row ? "ArrowRight" : "ArrowDown")) onRatio(ratio + 0.05);
      }}
      onPointerDown={(e) => {
        const parent = e.currentTarget.parentElement;
        if (!parent) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        const area = parent.getBoundingClientRect();
        const move = (ev: PointerEvent) =>
          onRatio(
            row
              ? ((ev.clientX - area.left) / area.width - box.x) / box.w
              : ((ev.clientY - area.top) / area.height - box.y) / box.h,
          );
        const up = () => {
          window.removeEventListener("pointermove", move);
          window.removeEventListener("pointerup", up);
          window.removeEventListener("pointercancel", up);
          document.body.classList.remove("is-resizing");
        };
        document.body.classList.add("is-resizing");
        window.addEventListener("pointermove", move);
        window.addEventListener("pointerup", up);
        window.addEventListener("pointercancel", up);
      }}
    />
  );
}
