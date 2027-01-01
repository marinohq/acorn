import type { AnimationLevel, Extension, TerminalSettings } from "../types";
import { isExtension } from "./extensions";
import { type HostColor, isHostColor } from "./hostColor";
import { type CustomIcon, iconsFrom } from "./images";
import { DEFAULT_LAYOUT, type Layout, sanitizeLayout } from "./layout";
import {
  DEFAULT_STYLE,
  type Look,
  parseLook,
  safeFontFamily,
  sanitizeStyle,
  terminalTheme,
  uiTheme,
} from "./look";
import { type Panes, panesFrom } from "./panes";

/** localStorage key. Only non-secret appearance preferences are ever stored here. */
export const SETTINGS_STORAGE_KEY = "acorn.settings.v1";
export const UI_PREFS_STORAGE_KEY = "acorn.ui.v1";

export const DEFAULT_FONT_STACK =
  '"JetBrainsMono Nerd Font", "JetBrains Mono", "FiraCode Nerd Font", "Cascadia Code", ui-monospace, "SF Mono", Menlo, Consolas, monospace';

export const DEFAULT_SETTINGS: TerminalSettings = {
  theme: "dark",
  fontFamily: DEFAULT_FONT_STACK,
  fontSize: 14,
  lineHeight: 1.2,
  letterSpacing: 0,
  cursorStyle: "block",
  cursorBlink: true,
  scrollback: 5000,
  screenReaderMode: false,
  animationLevel: "full",
  cursorTrail: true,
  suggestions: true,
  pictures: false,
  quickEcho: true,
  tellWhenDone: true,
  guardCommands: true,
  uiScale: 1,
  customCss: "",
  terminalTheme: null,
  uiTheme: null,
  style: DEFAULT_STYLE,
  autoReconnect: true,
  uiFontFamily: "",
  fontWeight: 400,
  padding: 8,
  minimumContrast: 1,
  dimPanels: false,
  motionSpeed: 1,
};

const ALLOWED_KEYS: ReadonlyArray<keyof TerminalSettings> = [
  "theme",
  "themeId",
  "fontFamily",
  "fontSize",
  "lineHeight",
  "letterSpacing",
  "cursorStyle",
  "cursorBlink",
  "scrollback",
  "screenReaderMode",
  "customCss",
  "customFontUrl",
  "customFontName",
  "animationLevel",
  "cursorTrail",
  "suggestions",
  "pictures",
  "quickEcho",
  "tellWhenDone",
  "guardCommands",
  "uiScale",
  "mascotUrl",
  "terminalTheme",
  "uiTheme",
  "style",
  "autoReconnect",
  "uiFontFamily",
  "fontWeight",
  "padding",
  "minimumContrast",
  "dimPanels",
  "gpuDrawing",
  "motionSpeed",
];

const ANIMATION_LEVELS: ReadonlyArray<AnimationLevel> = ["full", "reduced", "off"];

function clamp(n: unknown, min: number, max: number, fallback: number): number {
  return typeof n === "number" && Number.isFinite(n) ? Math.min(max, Math.max(min, n)) : fallback;
}

/** Validate an untrusted object (from storage) into settings, dropping unknown keys. */
export function sanitizeSettings(raw: unknown): TerminalSettings {
  const out: TerminalSettings = { ...DEFAULT_SETTINGS };
  if (!raw || typeof raw !== "object") return out;
  const r = raw as Record<string, unknown>;
  const picked: Record<string, unknown> = {};
  for (const k of ALLOWED_KEYS) {
    if (k in r) picked[k] = r[k];
  }
  const merged = { ...out, ...picked } as TerminalSettings;
  merged.theme = merged.theme === "light" ? "light" : "dark";
  merged.fontSize = clamp(merged.fontSize, 8, 32, DEFAULT_SETTINGS.fontSize);
  merged.lineHeight = clamp(merged.lineHeight, 1, 2, 1.2);
  merged.letterSpacing = clamp(merged.letterSpacing, -2, 6, 0);
  merged.uiScale = clamp(merged.uiScale, 0.8, 1.5, 1);
  merged.scrollback = clamp(merged.scrollback, 500, 100000, 5000);
  if (!["block", "bar", "underline"].includes(String(merged.cursorStyle)))
    merged.cursorStyle = "block";
  merged.cursorBlink = merged.cursorBlink !== false;
  merged.screenReaderMode = merged.screenReaderMode === true;
  if (!ANIMATION_LEVELS.includes(merged.animationLevel as AnimationLevel)) {
    merged.animationLevel = "full";
  }
  if (typeof merged.fontFamily !== "string" || !merged.fontFamily.trim()) {
    merged.fontFamily = DEFAULT_FONT_STACK;
  }
  // One wrong colour would otherwise stop the page from opening, now and after every start.
  merged.terminalTheme = terminalTheme(merged.terminalTheme);
  merged.uiTheme = uiTheme(merged.uiTheme);
  merged.style = sanitizeStyle(merged.style);
  merged.autoReconnect = merged.autoReconnect !== false;
  merged.uiFontFamily = safeFontFamily(merged.uiFontFamily, "");
  merged.fontWeight = Math.round(clamp(merged.fontWeight, 100, 700, 400) / 100) * 100;
  merged.padding = Math.round(clamp(merged.padding, 0, 40, 8));
  merged.minimumContrast = clamp(merged.minimumContrast, 1, 21, 1);
  merged.dimPanels = merged.dimPanels === true;
  if (typeof merged.gpuDrawing !== "boolean") delete merged.gpuDrawing;
  merged.motionSpeed = clamp(merged.motionSpeed, 0.5, 2, 1);
  return merged;
}

export function loadSettings(storage: Storage | undefined = safeStorage()): TerminalSettings {
  if (!storage) return { ...DEFAULT_SETTINGS };
  try {
    const raw = storage.getItem(SETTINGS_STORAGE_KEY);
    return sanitizeSettings(raw ? JSON.parse(raw) : null);
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

/** Returns false when the browser refused the write (quota), so the UI can tell the user. */
export function saveSettings(
  settings: TerminalSettings,
  storage: Storage | undefined = safeStorage(),
): boolean {
  if (!storage) return false;
  try {
    const picked: Record<string, unknown> = {};
    for (const k of ALLOWED_KEYS) {
      if (settings[k] !== undefined) picked[k] = settings[k];
    }
    storage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(picked));
    return true;
  } catch {
    return false;
  }
}

/** A folder on one of the user's servers. An empty one means the usual folder there. */
export interface SyncServer {
  hostId: string;
  folder: string;
}

export const HOSTS_LAYOUTS = ["map", "network", "list", "grid"] as const;
export type HostsLayout = (typeof HOSTS_LAYOUTS)[number];

export interface UiPrefs {
  hostsLayout: HostsLayout;
  recentHostIds: string[];
  /** Extensions the user reviewed and added, as they were at that moment. */
  extensions: Extension[];
  layout: Layout;
  /** Groups of the server list that are folded up. */
  foldedGroups: string[];
  /** Host id -> colour key. Local only, like the rest of these prefs. */
  hostColors: Record<string, HostColor>;
  /** Images the user added, and which host uses which. */
  icons: CustomIcon[];
  hostIcons: Record<string, string>;
  /** Show the details pane beside the host list. */
  hostDetails: boolean;
  /** The files of a server go where its shell goes. */
  followShell: boolean;
  /** Host id -> epoch ms of the last successful connect. */
  lastConnected: Record<string, number>;
  workspaces: Workspace[];
  /** Looks the user saved or added from someone else. */
  looks: Look[];
  /** The folder this computer syncs with, so it needn't be typed again. */
  syncFolder: string;
  /** The user's own server to sync through instead. It counts before `syncFolder`. */
  syncServer: SyncServer | null;
  /** Sync with that folder or server by itself, at unlock and after changes. */
  autoSync: boolean;
  /** Minutes without use until the vault locks. */
  lockMinutes: number;
  /** Also lock with the screen, and when the computer sleeps. */
  lockWithScreen: boolean;
  /** Socket of the SSH agent to sign in with. Empty means the system's. */
  agentSocket: string;
  /** Host id -> the address this computer uses, if not the main one. */
  hostAddresses: Record<string, string>;
}

/** A set of sessions to open together. */
export interface Workspace {
  id: string;
  name: string;
  tabs: { hostId?: string; quickTarget?: string; title?: string }[];
  /** Which of `tabs` are on screen, by position, and how the space is divided. */
  panes: Panes<number> | null;
}

const MAX_WORKSPACES = 50;

function textsFrom(v: unknown): Record<string, string> {
  if (!v || typeof v !== "object") return {};
  return Object.fromEntries(Object.entries(v).filter(([, t]) => typeof t === "string"));
}

function looksFrom(v: unknown): Look[] {
  if (!Array.isArray(v)) return [];
  return v.slice(0, 200).flatMap((l) => {
    try {
      return [parseLook(l, DEFAULT_FONT_STACK)];
    } catch {
      return [];
    }
  });
}

function workspacesFrom(v: unknown): Workspace[] {
  if (!Array.isArray(v)) return [];
  const str = (x: unknown) => (typeof x === "string" && x ? x.slice(0, 200) : undefined);
  return v.slice(0, MAX_WORKSPACES).flatMap((w): Workspace[] => {
    const id = str(w?.id);
    const name = str(w?.name);
    if (!id || !name || !Array.isArray(w.tabs)) return [];
    const tabs = (w.tabs as Record<string, unknown>[])
      .slice(0, 30)
      .map((t) => ({
        hostId: str(t?.hostId),
        quickTarget: str(t?.quickTarget),
        title: str(t?.title),
      }))
      .filter((t) => t.hostId || t.quickTarget);
    // Saved before there could be more than two panels: the last two, side by side.
    const old =
      w.split === "row" || w.split === "column"
        ? { dir: w.split, ratio: 0.5, a: tabs.length - 2, b: tabs.length - 1 }
        : null;
    return tabs.length ? [{ id, name, tabs, panes: panesFrom(w.panes ?? old, tabs.length) }] : [];
  });
}

/** What can be chosen, up to the most the backend accepts. */
export const LOCK_MINUTES = [1, 5, 15, 30, 60, 240, 480] as const;

const DEFAULT_UI_PREFS: UiPrefs = {
  hostsLayout: "map",
  recentHostIds: [],
  extensions: [],
  layout: DEFAULT_LAYOUT,
  foldedGroups: [],
  hostColors: {},
  icons: [],
  hostIcons: {},
  hostDetails: true,
  followShell: true,
  lastConnected: {},
  workspaces: [],
  looks: [],
  syncFolder: "",
  syncServer: null,
  autoSync: false,
  lockMinutes: 15,
  lockWithScreen: true,
  agentSocket: "",
  hostAddresses: {},
};

/** Copy only entries whose value passes `ok`, capped so storage can't balloon. */
function recordOf<T>(v: unknown, ok: (x: unknown) => x is T, max = 2000): Record<string, T> {
  const out: Record<string, T> = {};
  if (!v || typeof v !== "object" || Array.isArray(v)) return out;
  for (const [k, x] of Object.entries(v).slice(0, max)) if (ok(x)) out[k] = x;
  return out;
}
const isTimestamp = (x: unknown): x is number =>
  typeof x === "number" && Number.isFinite(x) && x > 0;

function readSyncServer(raw: unknown): SyncServer | null {
  const { hostId, folder } = (raw ?? {}) as Partial<SyncServer>;
  if (typeof hostId !== "string" || !hostId || typeof folder !== "string") return null;
  return { hostId: hostId.slice(0, 100), folder: folder.slice(0, 4096) };
}

export function loadUiPrefs(storage: Storage | undefined = safeStorage()): UiPrefs {
  if (!storage) return { ...DEFAULT_UI_PREFS };
  try {
    const raw = JSON.parse(
      storage.getItem(UI_PREFS_STORAGE_KEY) ?? "null",
    ) as Partial<UiPrefs> | null;
    const strings = (v: unknown) =>
      Array.isArray(v) ? v.filter((x): x is string => typeof x === "string").slice(0, 50) : [];
    return {
      // Whoever was here before keeps what they had. The map is for a first start.
      hostsLayout:
        raw === null ? "map" : (HOSTS_LAYOUTS.find((l) => l === raw.hostsLayout) ?? "list"),
      syncFolder: typeof raw?.syncFolder === "string" ? raw.syncFolder.slice(0, 4096) : "",
      syncServer: readSyncServer(raw?.syncServer),
      autoSync: raw?.autoSync === true,
      lockMinutes: LOCK_MINUTES.find((m) => m === raw?.lockMinutes) ?? 15,
      lockWithScreen: raw?.lockWithScreen !== false,
      hostAddresses: textsFrom(raw?.hostAddresses),
      agentSocket: typeof raw?.agentSocket === "string" ? raw.agentSocket.slice(0, 1024) : "",
      recentHostIds: strings(raw?.recentHostIds),
      extensions: Array.isArray(raw?.extensions)
        ? raw.extensions.filter(isExtension).slice(0, 100)
        : [],
      layout: sanitizeLayout(raw?.layout),
      foldedGroups: strings(raw?.foldedGroups),
      hostColors: recordOf(raw?.hostColors, isHostColor),
      icons: iconsFrom(raw?.icons),
      hostIcons: recordOf(raw?.hostIcons, (x): x is string => typeof x === "string"),
      hostDetails: raw?.hostDetails !== false,
      followShell: raw?.followShell !== false,
      lastConnected: recordOf(raw?.lastConnected, isTimestamp),
      workspaces: workspacesFrom(raw?.workspaces),
      looks: looksFrom(raw?.looks),
    };
  } catch {
    return { ...DEFAULT_UI_PREFS };
  }
}

/** Returns false when nothing was stored (quota or privacy mode). Never fatal. */
export function saveUiPrefs(prefs: UiPrefs, storage: Storage | undefined = safeStorage()): boolean {
  try {
    storage?.setItem(UI_PREFS_STORAGE_KEY, JSON.stringify(prefs));
    return storage !== undefined;
  } catch {
    return false;
  }
}

function safeStorage(): Storage | undefined {
  try {
    return typeof window !== "undefined" ? window.localStorage : undefined;
  } catch {
    return undefined;
  }
}
