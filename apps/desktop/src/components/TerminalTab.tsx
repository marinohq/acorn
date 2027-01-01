import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { type FontWeight, type ITheme, Terminal } from "@xterm/xterm";
import type { CommandDone } from "../lib/commandDone";
import "@xterm/xterm/css/xterm.css";
import {
  ArrowDownToLine,
  CaseSensitive,
  Check,
  ChevronDown,
  ChevronUp,
  CircleDot,
  ClipboardPaste,
  Copy,
  FolderTree,
  Highlighter,
  Regex,
  Search,
  SquareTerminal,
  TriangleAlert,
  Wrench,
  X,
} from "lucide-react";
import {
  type CSSProperties,
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { createPortal } from "react-dom";
import { keepAtlas } from "../lib/atlas";
import { rememberCells, sizeFor } from "../lib/cells";
import { CursorRest } from "../lib/cursorRest";
import { CursorTrail } from "../lib/cursorTrail";
import { holdBack } from "../lib/danger";
import { type Entity, loopbackPort, pathLinks } from "../lib/entities";
import { envAttributes, envName } from "../lib/environment";
import { ensureFont } from "../lib/fonts";
import { measureOnCanvas } from "../lib/glyphWidth";
import { drawsWithChip } from "../lib/graphics";
import {
  addHighlight,
  HIGHLIGHT_COLORS,
  highlightWords,
  onHighlightWords,
  recolorHighlight,
  removeHighlight,
  WordHighlighter,
} from "../lib/highlight";
import type { HostColor } from "../lib/hostColor";
import { modalHasFocus } from "../lib/modal";
import { motionOn, msUntilRest, whenSettled } from "../lib/motion";
import { cleanPaste } from "../lib/paste";
import { showPictures } from "../lib/pictures";
import { QuickEcho } from "../lib/quickEcho";
import { quietStyles } from "../lib/quietStyles";
import { type ReconnectState, reconnectReset } from "../lib/reconnect";
import { Recorder, type RecordingFile } from "../lib/recorder";
import { type PutFile, pictureName, sendFiles, sendPicture } from "../lib/sendFiles";
import { ShellFolder } from "../lib/shellFolder";
import { ShellMarks } from "../lib/shellMarks";
import { isMac, matchShortcut, shortcutLabel } from "../lib/shortcuts";
import { rememberedAs, Suggestions } from "../lib/suggest";
import { keepSurface } from "../lib/surface";
import { TERMINAL_ACTION, type TerminalAction } from "../lib/terminalAction";
import type { Break } from "../lib/trip";
import { inTurn } from "../lib/turns";
import {
  type Environment,
  type HostSummary,
  rgbToHex,
  type Safety,
  type TerminalEvent,
  type TerminalSettings,
  type TerminalTheme,
} from "../types";
import { ConnectReceipt } from "./ConnectTimeline";
import { EnvPill } from "./EnvironmentPicker";
import { InTurn } from "./later";
import { ReconnectBar } from "./ReconnectBar";
import type { Stop } from "./Route";
import { ServerIcon } from "./ServerIcon";
import { TripLine } from "./TripLine";
import { errorText, IconButton } from "./ui";

export type SessionActivity = "connected" | "working" | "attention" | "closed";

export interface SessionTabState {
  id: string;
  sessionId: string;
  title: string;
  /** Which of this server's sessions it is. Given when it opens, and kept. */
  number?: number;
  /** user@host:port, shown under the title. */
  subtitle?: string;
  hostId?: string;
  quickTarget?: string;
  host?: Pick<HostSummary, "tags" | "label" | "hostname" | "username" | "os">;
  environment?: Environment;
  isProd: boolean;
  confirmMultilinePaste?: boolean;
  osc52Clipboard?: boolean;
  mosh?: boolean;
  disconnectedReason: string | null;
  /** Set while the app is trying to get the session back. */
  reconnect?: ReconnectState;
  hostFingerprint: string;
  safety?: Safety;
  /** The stops between this computer and the server, and the server. */
  way?: Stop[];
  /** The connection broke, and where, as far as that is known. Not for a shell that ended. */
  broken?: Break;
  /** So many stops have answered while the app tries to get it back. */
  answered?: number;
  /** Title the remote shell set via OSC 0/2, if any. */
  remoteTitle?: string;
  /** Name the user gave the tab; wins over the host label. */
  customTitle?: string;
  /** Connect timings (epoch ms) for the receipt shown after connecting. */
  connectStartedAt?: number;
  connectedAt?: number;
  shellReadyAt?: number | null;
}

interface Props {
  tab: SessionTabState;
  /** Colour the user gave this host, if any. */
  color?: HostColor;
  visible: boolean;
  focused: boolean;
  activity: SessionActivity;
  settings: TerminalSettings;
  /** Ask before Enter runs something destructive. */
  guarded?: boolean;
  /** Saved commands to suggest while typing. Must be stable. */
  snippets?: readonly string[];
  /** Increments whenever the app asks this pane to open its find bar. */
  findSignal: number;
  subscribe: (tabId: string, listener: (ev: TerminalEvent) => void) => () => void;
  /** Done once it is on its way to the server. */
  onWrite: (sessionId: string, bytes: Uint8Array) => Promise<unknown>;
  /** This much output has been drawn. */
  onAck?: (sessionId: string, bytes: number) => void;
  /** Change the terminal font size by a step; `null` resets it. */
  onZoom?: (delta: number | null) => void;
  /** The user asked to open a link the server printed. */
  onOpenLink?: (url: string) => void;
  /** The same for a path, or a page only the server can reach. */
  onOpenEntity?: (tab: SessionTabState, entity: Entity) => void;
  onResize: (sessionId: string, cols: number, rows: number) => void;
  onReconnect: (tab: SessionTabState) => void;
  onStopReconnect?: (tabId: string) => void;
  /** Creates the file for a recording. Without it there is no record button. */
  /** What was copied, also by other programs. Null: ask the browser. */
  readClipboard?: () => Promise<string | null>;
  /** The copied picture as PNG, where a paste doesn't bring it along. */
  readPicture?: () => Promise<Uint8Array<ArrayBuffer> | null>;
  onRecord?: (title: string) => Promise<RecordingFile>;
  onClose: (tab: SessionTabState) => void;
  onFocus: (tabId: string) => void;
  onBell: (tabId: string) => void;
  onTitle: (tabId: string, title: string) => void;
  onCommandDone?: (tabId: string, done: CommandDone) => void;
  onCommandStart?: (tabId: string) => void;
  onCommandLeft?: (tabId: string) => void;
  /** The shell went to another folder. */
  onFolder?: (tabId: string, path: string) => void;
  /** Puts a file on the server of this session. Without it, only text can be pasted. */
  onPutFile?: (tab: SessionTabState, ...file: Parameters<PutFile>) => Promise<string>;
  onOpenSftp?: (tab: SessionTabState) => void;
  onToggleTools?: (tab: SessionTabState) => void;
  toolsOpen?: boolean;
  /**
   * Where the buttons go when the page has a header for them. "soon" while that is being drawn.
   * Otherwise they get a bar of their own.
   */
  toolsIn?: HTMLElement | "soon" | null;
  /** A last button for that bar of its own. */
  corner?: ReactNode;
  onNotify?: (text: string, kind?: "info" | "success" | "error") => void;
}

const DARK_DEFAULT: ITheme = {
  background: "#17100d",
  foreground: "#f0e4db",
  cursor: "#dda58a",
  cursorAccent: "#17100d",
  selectionBackground: "#553a2d",
  black: "#2e231e",
  red: "#f28a7d",
  green: "#a3c98a",
  yellow: "#ecc27a",
  blue: "#8fb8dc",
  magenta: "#d3a3cf",
  cyan: "#86cbc0",
  white: "#d3c3b8",
  brightBlack: "#8a7566",
  brightRed: "#f7aaa0",
  brightGreen: "#bfdaab",
  brightYellow: "#f3d6a1",
  brightBlue: "#b0cee8",
  brightMagenta: "#e2c0df",
  brightCyan: "#aadcd4",
  brightWhite: "#fbf4ee",
};

const LIGHT_DEFAULT: ITheme = {
  background: "#fdf9f6",
  foreground: "#2c1a12",
  cursor: "#9c5d3f",
  cursorAccent: "#fdf9f6",
  selectionBackground: "#f0d3c4",
  black: "#2c1a12",
  red: "#b3301f",
  green: "#3f6b22",
  yellow: "#855700",
  blue: "#2b62a3",
  magenta: "#8b3f88",
  cyan: "#126b68",
  white: "#6d574b",
  brightBlack: "#8b7363",
  brightRed: "#8f2417",
  brightGreen: "#32561b",
  brightYellow: "#6a4600",
  brightBlue: "#224f83",
  brightMagenta: "#6f326d",
  brightCyan: "#0e5553",
  brightWhite: "#1d100a",
};

const ANSI_KEYS = [
  "black",
  "red",
  "green",
  "yellow",
  "blue",
  "magenta",
  "cyan",
  "white",
  "brightBlack",
  "brightRed",
  "brightGreen",
  "brightYellow",
  "brightBlue",
  "brightMagenta",
  "brightCyan",
  "brightWhite",
] as const;

export function toXtermTheme(t: TerminalTheme | null | undefined, mode: "dark" | "light"): ITheme {
  const base = mode === "light" ? LIGHT_DEFAULT : DARK_DEFAULT;
  if (!t) return base;
  const out: ITheme = {
    ...base,
    background: rgbToHex(t.background),
    foreground: rgbToHex(t.foreground),
    cursor: rgbToHex(t.cursor),
    cursorAccent: rgbToHex(t.background),
    selectionBackground: rgbToHex(t.selection_background),
  };
  ANSI_KEYS.forEach((key, i) => {
    const c = t.ansi[i] ?? (i >= 8 ? t.ansi[i - 8] : undefined);
    if (c) out[key] = rgbToHex(c);
  });
  return out;
}

/** Acknowledge drawn output in steps this big; well below the backend's limit. */
const ACK_BYTES = 64 * 1024;

/** How long to wait for the echo of a line only the screen knows. */
const ECHO_MS = 120;
/** Keys typed just before the connection ended must not start a new one. */
const RECONNECT_KEY_AFTER_MS = 800;

/** Text size keys: Ctrl (⌘) with +, - or 0. `undefined` when the key is something else. */
function zoomStep(e: KeyboardEvent): number | null | undefined {
  if (e.altKey || !(isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey)) return undefined;
  if (e.key === "+" || e.key === "=") return 1;
  if (e.key === "-") return -1;
  if (e.key === "0") return null;
  return undefined;
}

/** How matches of a search look. The current one stands out. */
const FOUND = {
  matchBackground: "#5a4a1f",
  matchOverviewRuler: "#f2c97d",
  activeMatchBackground: "#8a5a12",
  activeMatchColorOverviewRuler: "#ffffff",
};
const FOUND_LIGHT = {
  ...FOUND,
  matchBackground: "#ffe3a3",
  activeMatchBackground: "#f5b041",
};
/** By the terminal's own background: a dark terminal can sit in a light window. */
const isLight = (hex = "#000000") =>
  [1, 3, 5].reduce((sum, i) => sum + Number.parseInt(hex.slice(i, i + 2), 16), 0) > 384;

const weightOf = (s: TerminalSettings) => (s.fontWeight ?? 400) as FontWeight;
/** Bold stays visibly bolder than the text around it. */
const boldOf = (s: TerminalSettings) => Math.min(900, (s.fontWeight ?? 400) + 300) as FontWeight;
const scrollMs = (level: TerminalSettings["animationLevel"] = "full") =>
  level === "full" ? 90 : 0;

/**
 * Some versions of WebKitGTK end a composition that never began when an input method (IBus,
 * fcitx5) hands over finished text. xterm.js then sends everything typed so far again, so the
 * third à arrives as three (xterm.js issue 6325). Such text is sent here, once. A composition
 * that did begin is left to xterm.js. Returns how to stop.
 */
export function sendInputMethodTextOnce(term: Terminal, el: HTMLElement): () => void {
  let composing = false;
  const begin = () => {
    composing = true;
  };
  const end = (e: Event) => {
    if (!composing) e.stopPropagation();
    composing = false;
  };
  const insert = (e: InputEvent) => {
    if (composing || e.inputType !== "insertFromComposition" || !e.data || !e.cancelable) return;
    e.preventDefault();
    e.stopPropagation();
    term.input(e.data);
  };
  el.addEventListener("compositionstart", begin, true);
  el.addEventListener("compositionend", end, true);
  el.addEventListener("beforeinput", insert, true);
  return () => {
    el.removeEventListener("compositionstart", begin, true);
    el.removeEventListener("compositionend", end, true);
    el.removeEventListener("beforeinput", insert, true);
  };
}

/**
 * So many hidden terminals keep the graphics chip. Giving it back takes about 30 ms, because
 * xterm.js then builds its other way of drawing, and zooming a panel hides all others at once.
 * It costs memory, so not all of them keep it.
 */
const HIDDEN_WITH_CHIP = 3;
/** How each of them gives it back, the one hidden longest first. */
const hiddenWithChip = new Set<() => void>();

function giveBackOldest() {
  for (const giveBack of hiddenWithChip) {
    if (hiddenWithChip.size <= HIDDEN_WITH_CHIP) return;
    giveBack();
  }
}

let webgl2: boolean | undefined;
/** Asked once: an addon loaded before the terminal opens fails where nothing can catch it. */
function hasWebgl2(): boolean {
  if (webgl2 === undefined) {
    const gl = document.createElement("canvas").getContext("webgl2");
    webgl2 = Boolean(gl);
    gl?.getExtension("WEBGL_lose_context")?.loseContext();
  }
  return webgl2;
}

type ChipRef = { current: WebglAddon | null };

/** Draw with the graphics chip. Without one, or when it fails, xterm.js draws by itself. */
function drawWithChip(term: Terminal, ref: ChipRef) {
  if (!hasWebgl2()) return;
  try {
    const webgl = new WebglAddon();
    webgl.onContextLoss(() => {
      try {
        quietStyles(() => webgl.dispose());
      } catch {
        // ignore
      }
      if (ref.current === webgl) ref.current = null;
      measureOnCanvas(term);
    });
    term.loadAddon(webgl);
    keepAtlas(webgl);
    keepSurface(webgl);
    ref.current = webgl;
  } catch {
    // DOM renderer fallback (headless, software GL, or WebGL unavailable)
  }
}

/** How a terminal looks and behaves, whichever session it shows. */
const lookOf = (settings: TerminalSettings) => ({
  fontFamily: settings.fontFamily,
  fontSize: settings.fontSize,
  lineHeight: settings.lineHeight ?? 1.2,
  letterSpacing: settings.letterSpacing ?? 0,
  cursorStyle: settings.cursorStyle ?? ("block" as const),
  cursorBlink: settings.cursorBlink ?? true,
  fontWeight: weightOf(settings),
  fontWeightBold: boldOf(settings),
  minimumContrastRatio: settings.minimumContrast ?? 1,
  scrollback: settings.scrollback ?? 5000,
  screenReaderMode: settings.screenReaderMode ?? false,
  smoothScrollDuration: scrollMs(settings.animationLevel),
  allowProposedApi: true, // colouring matches and words needs it
  macOptionIsMeta: true,
  rightClickSelectsWord: isMac,
  theme: toXtermTheme(settings.terminalTheme, settings.theme),
});

export function TerminalTab({
  tab,
  color,
  visible,
  focused,
  activity,
  settings,
  guarded = false,
  snippets,
  findSignal,
  subscribe,
  onWrite,
  onAck,
  onZoom,
  onOpenLink,
  onOpenEntity,
  onResize,
  onReconnect,
  onStopReconnect,
  onRecord,
  readClipboard,
  readPicture,
  onClose,
  onFocus,
  onBell,
  onCommandDone,
  onCommandStart,
  onCommandLeft,
  onTitle,
  onFolder,
  onPutFile,
  onOpenSftp,
  onToggleTools,
  toolsOpen,
  toolsIn,
  corner,
  onNotify,
}: Props) {
  const containerRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const openedRef = useRef(false);
  const searchRef = useRef<SearchAddon | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const webglRef = useRef<WebglAddon | null>(null);
  const restRef = useRef<CursorRest | null>(null);
  const findInputRef = useRef<HTMLInputElement>(null);
  const cancelPasteRef = useRef<HTMLButtonElement>(null);
  const [findOpen, setFindOpen] = useState(false);
  const [findQuery, setFindQuery] = useState("");
  const [findBy, setFindBy] = useState({ caseSensitive: false, regex: false });
  const [findMissed, setFindMissed] = useState(false);
  /** Matches of the search. `at` is below 0 when there are too many to say which one it is. */
  const [found, setFound] = useState<{ at: number; of: number } | null>(null);
  const colored = useSyncExternalStore(onHighlightWords, highlightWords);
  const [scrolledUp, setScrolledUp] = useState(false);
  const [pendingPaste, setPendingPaste] = useState<string | null>(null);
  const [pendingRun, setPendingRun] = useState<{ why: string; rest: string } | null>(null);
  /** The user has just read and confirmed this paste. */
  const pasteConfirmed = useRef(false);
  const cancelRunRef = useRef<HTMLButtonElement>(null);
  const [copied, setCopied] = useState(false);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [recording, setRecording] = useState(false);
  const recorderRef = useRef<Recorder | null>(null);

  // Latest props for long-lived xterm callbacks, so the terminal is created once per session.
  const props = {
    tab,
    guarded,
    onWrite,
    onAck,
    onZoom,
    onOpenLink,
    onOpenEntity,
    onReconnect,
    onResize,
    onBell,
    onCommandDone,
    onCommandStart,
    onCommandLeft,
    onTitle,
    onFolder,
    onPutFile,
    readPicture,
    onNotify,
    onFocus,
  };
  const live = useRef(props);
  live.current = props;
  /** Input that waits while a line is being looked at. */
  const looking = useRef<Array<() => boolean> | null>(null);
  const lookTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const marksRef = useRef<ShellMarks | null>(null);
  const trailRef = useRef<CursorTrail | null>(null);
  const suggestRef = useRef<Suggestions | null>(null);
  const quickRef = useRef<QuickEcho | null>(null);
  const [hasMarks, setHasMarks] = useState(false);
  const pasteCopiedRef = useRef<(() => Promise<void>) | null>(null);
  /** Where the link under the pointer really goes. */
  const [link, setLink] = useState<{ text: string; does: string } | null>(null);
  const endedAt = useRef(0);
  useEffect(() => {
    if (tab.disconnectedReason) endedAt.current = Date.now();
  }, [tab.disconnectedReason]);

  const needsPasteConfirm = useCallback((text: string) => {
    const t = live.current.tab;
    const shouldConfirm = t.confirmMultilinePaste ?? t.isProd;
    return shouldConfirm && /\r|\n/.test(text.replace(/[\r\n]+$/, ""));
  }, []);

  const sendPaste = useCallback((raw: string) => {
    const text = cleanPaste(raw);
    const term = termRef.current;
    if (term && openedRef.current) {
      // xterm.paste honours bracketed-paste mode and normalises newlines.
      term.paste(text);
    } else {
      void live.current.onWrite(
        live.current.tab.sessionId,
        new TextEncoder().encode(text.replace(/\r?\n/g, "\r")),
      );
    }
  }, []);

  // In a frame of its own: making a terminal takes most of one, and its panel has just been drawn.
  const [begun, setBegun] = useState(() => !motionOn());
  useEffect(() => (begun ? undefined : inTurn(() => setBegun(true))), [begun]);

  // Create the terminal once per session. Appearance updates are applied in place below.
  // biome-ignore lint/correctness/useExhaustiveDependencies: settings are applied by the next effect; recreating would wipe scrollback
  useEffect(() => {
    const el = containerRef.current;
    if (!el || !begun) return;

    const openLink = (e: MouseEvent, url: string) => {
      if (!(isMac ? e.metaKey : e.ctrlKey)) return;
      const { tab, onOpenLink, onOpenEntity } = live.current;
      const port = loopbackPort(url);
      // Printed by the server, so it means the server, never a program on this computer.
      if (port !== null && onOpenEntity) onOpenEntity(tab, { kind: "port", port, url });
      else onOpenLink?.(url);
    };
    const linkEvents = {
      hover: (_: MouseEvent, url: string) =>
        setLink({
          text: url,
          does:
            loopbackPort(url) !== null && live.current.onOpenEntity
              ? "open through a tunnel"
              : "open",
        }),
      leave: () => setLink(null),
    };
    const font = [
      settings.fontFamily,
      settings.fontSize,
      settings.lineHeight,
      settings.letterSpacing,
      weightOf(settings),
      window.devicePixelRatio,
    ].join("|");
    const look = lookOf(settings);
    const chip = visible && drawsWithChip(settings);
    const size = sizeFor(el, font);
    const term = new Terminal({ ...size, ...look });
    term.options.linkHandler = { activate: openLink, ...linkEvents };
    const fit = new FitAddon();
    const search = new SearchAddon();
    term.loadAddon(fit);
    term.loadAddon(search);
    term.loadAddon(new WebLinksAddon(openLink, linkEvents));
    if (live.current.onOpenEntity)
      term.registerLinkProvider(
        pathLinks(term, {
          open: (e, path) => {
            if (isMac ? e.metaKey : e.ctrlKey)
              live.current.onOpenEntity?.(live.current.tab, { kind: "path", path });
          },
          hover: (path) => setLink({ text: path, does: "show in Files" }),
          leave: () => setLink(null),
        }),
      );
    const trail = new CursorTrail(term);
    trail.enabled = settings.cursorTrail ?? true;
    trailRef.current = trail;
    const suggest = new Suggestions(term, rememberedAs(tab));
    suggest.enabled = settings.suggestions ?? true;
    suggestRef.current = suggest;
    const quick = new QuickEcho(term, tab.id);
    quick.enabled = settings.quickEcho ?? true;
    quickRef.current = quick;
    const words = new WordHighlighter(term);
    const foundSub = search.onDidChangeResults(({ resultIndex, resultCount }) =>
      setFound({ at: resultIndex, of: resultCount }),
    );
    const scrollSub = term.onRender(() => {
      const { viewportY, baseY } = term.buffer.active;
      setScrolledUp(viewportY < baseY);
    });
    const marks = new ShellMarks(
      term,
      () => setHasMarks(true),
      (done) => live.current.onCommandDone?.(live.current.tab.id, done),
      () => live.current.onCommandStart?.(live.current.tab.id),
      () => live.current.onCommandLeft?.(live.current.tab.id),
    );
    marksRef.current = marks;

    // App shortcuts pass through to the window handler instead of reaching the shell.
    term.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown") return true;
      const lower = e.key.toLowerCase();
      const plain = !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey;
      const rest = suggest.shown;
      if (plain && rest !== null && (e.key === "ArrowRight" || e.key === "End")) {
        e.preventDefault();
        term.input(rest);
        return false;
      }
      const step = zoomStep(e);
      if (step !== undefined) {
        e.preventDefault();
        live.current.onZoom?.(step);
        return false;
      }
      if (!isMac && e.ctrlKey && e.shiftKey && !e.altKey && lower === "v") {
        return false; // let the browser raise a paste event, which the guard below inspects
      }
      // Only a shell that marks its prompts gives these keys up, and never a full-screen program.
      const jumpKeys = isMac ? e.metaKey && !e.shiftKey : e.ctrlKey && e.shiftKey;
      if (
        jumpKeys &&
        !e.altKey &&
        (e.key === "ArrowUp" || e.key === "ArrowDown") &&
        marks.any &&
        term.buffer.active.type === "normal"
      ) {
        marks.jump(e.key === "ArrowUp" ? "previous" : "next");
        e.preventDefault();
        return false;
      }
      const m = matchShortcut(e);
      if (!m) return true;
      if (m.action === "copy") {
        const sel = term.getSelection();
        if (sel) void navigator.clipboard?.writeText(sel);
        e.preventDefault();
        return false;
      }
      if (m.action === "clear") {
        // Everything above the prompt. A full-screen program has nothing to clear.
        if (term.buffer.active.type === "normal") term.clear();
        e.preventDefault();
      }
      return false;
    });

    // OSC 52 clipboard writes: off by default, opt-in per host.
    const osc52Sub = term.parser.registerOscHandler(52, (data) => {
      if (!live.current.tab.osc52Clipboard) return true;
      const sep = data.indexOf(";");
      const b64 = sep >= 0 ? data.slice(sep + 1) : "";
      if (b64 && b64 !== "?" && navigator.clipboard) {
        try {
          const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
          void navigator.clipboard.writeText(new TextDecoder().decode(bytes));
        } catch {
          // malformed base64: ignore
        }
      }
      return true;
    });

    const encoder = new TextEncoder();
    const keySub = term.onKey(() => {
      const { tab: t, onReconnect: reconnect } = live.current;
      if (!t.disconnectedReason || t.reconnect) return;
      if (Date.now() - endedAt.current > RECONNECT_KEY_AFTER_MS) reconnect(t);
    });
    const dataSub = term.onData((text) => {
      if (live.current.tab.disconnectedReason) return;
      const { tab: t, guarded } = live.current;
      const send = (part: string) => {
        if (!part) return;
        suggest.typed(part);
        quick.typed(part);
        quick.sending(live.current.onWrite(t.sessionId, encoder.encode(part)));
      };
      if (!guarded || pasteConfirmed.current || term.buffer.active.type !== "normal")
        return send(text);
      /** True when the user has to answer first. */
      const decide = () => {
        const hold = holdBack(text, suggest.typing, suggest.onScreen());
        if (!hold) {
          send(text);
          return false;
        }
        send(text.slice(0, hold.at));
        setPendingRun({ why: hold.why, rest: text.slice(hold.at) });
        return true;
      };
      // Keys that follow must not overtake an Enter that is still being looked at.
      if (looking.current) {
        looking.current.push(decide);
        return;
      }
      if (suggest.typing !== null || !/[\r\n]/.test(text)) {
        decide();
        return;
      }
      // Only the screen knows this line (history, Tab). Give the server's echo a moment.
      looking.current = [decide];
      lookTimer.current = setTimeout(() => {
        const waiting = looking.current ?? [];
        looking.current = null;
        // Keys behind a held line are dropped: they would change what the question is about.
        waiting.some((held) => held());
      }, ECHO_MS);
    });
    const binarySub = term.onBinary((bin) => {
      void live.current.onWrite(
        live.current.tab.sessionId,
        Uint8Array.from(bin, (c) => c.charCodeAt(0) & 0xff),
      );
    });
    let lastSize = "";
    const pushResize = (cols: number, rows: number) => {
      if (cols <= 0 || rows <= 0) return;
      const key = `${cols}x${rows}`;
      if (key === lastSize) return;
      lastSize = key;
      live.current.onResize(live.current.tab.sessionId, cols, rows);
    };
    const resizeSub = term.onResize(({ cols, rows }) => {
      pushResize(cols, rows);
      recorderRef.current?.resize(cols, rows);
    });
    const bellSub = term.onBell(() => live.current.onBell(live.current.tab.id));
    let shellAt = ".";
    const folder = new ShellFolder(term, (path) => {
      shellAt = path;
      live.current.onFolder?.(live.current.tab.id, path);
    });
    const titleSub = term.onTitleChange((t) => live.current.onTitle(live.current.tab.id, t));

    // Before the terminal opens, or it is drawn without the chip first. That way measures one
    // character after the other, and the page is laid out again for each. One frame later was tried
    // as well: xterm.js then sets up both ways of drawing, 60 to 80 ms instead of 40.
    if (chip) drawWithChip(term, webglRef);
    try {
      quietStyles(() => term.open(el));
      openedRef.current = true;
      // The addon was loaded above, but only starts when the terminal opens.
      if (webglRef.current) {
        keepAtlas(webglRef.current);
        keepSurface(webglRef.current);
      }
      measureOnCanvas(term);
      if (!size) {
        fit.fit();
        rememberCells(term, font);
      }
      // It has its size. Once more in the next frame would lay the whole page out again.
      fittedRef.current = visible;
    } catch {
      // jsdom has no canvas/layout; unit tests exercise everything but rendering
    }
    pushResize(term.cols, term.rows);

    const cursorRest = new CursorRest(term, settings.cursorBlink ?? true);
    restRef.current = cursorRest;
    const stirSub = term.onKey(() => cursorRest.stir());
    termRef.current = term;
    searchRef.current = search;
    fitRef.current = fit;

    let drawn = 0;
    const unsub = subscribe(tab.id, (ev) => {
      if (ev.type === "reconnected") {
        drawn = 0;
        term.write(reconnectReset(term.buffer.active.type === "alternate"));
      }
      if (ev.type !== "data") return;
      const { bytes } = ev;
      cursorRest.stir();
      term.write(bytes, () => {
        drawn += bytes.length;
        if (drawn < ACK_BYTES) return;
        live.current.onAck?.(live.current.tab.sessionId, drawn);
        drawn = 0;
      });
      recorderRef.current?.output(bytes);
    });

    /** Send files, and type where they are now. Enter is left to the user. */
    const typePaths = async (send: (put: PutFile) => Promise<string>) => {
      const { tab, onPutFile, onNotify } = live.current;
      if (!onPutFile || tab.disconnectedReason) return;
      onNotify?.("Sending to the server");
      try {
        const paths = await send((...file) => onPutFile(tab, ...file));
        // Closed or connected anew meanwhile.
        if (termRef.current === term && live.current.tab.sessionId === tab.sessionId)
          term.paste(`${paths} `);
      } catch (err) {
        onNotify?.(errorText(err), "error");
      }
    };
    /** Where a paste says nothing about a picture, the backend looks. */
    const pasteCopied = async () => {
      if (!live.current.onPutFile) return;
      const png = await live.current.readPicture?.().catch(() => null);
      if (!png) return;
      const picture = new File([png], "", { type: "image/png" });
      await typePaths((put) => sendPicture(picture, put));
    };
    pasteCopiedRef.current = pasteCopied;
    let middleAt = Number.NEGATIVE_INFINITY;
    const hasFiles = (e: DragEvent) =>
      !!live.current.onPutFile && !!e.dataTransfer?.types.includes("Files");
    const onDragOver = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      el.classList.add("is-drop-target");
    };
    const onDragLeave = () => el.classList.remove("is-drop-target");
    const onDrop = (e: DragEvent) => {
      onDragLeave();
      if (!hasFiles(e)) return;
      // Otherwise the web view opens the file in place of the app.
      e.preventDefault();
      const files = [...(e.dataTransfer?.files ?? [])];
      if (files.length) void typePaths((put) => sendFiles(files, shellAt, put));
      term.focus();
    };
    el.addEventListener("dragover", onDragOver);
    el.addEventListener("dragleave", onDragLeave);
    el.addEventListener("drop", onDrop);

    // Paste guard on the DOM paste event, so Ctrl+Shift+V / ⌘V / middle-click are covered too.
    const onPaste = (e: Event) => {
      const ce = e as ClipboardEvent;
      const text = ce.clipboardData?.getData("text/plain") ?? "";
      if (!text) {
        // Office programs copy a picture of the text as well. Then the text is meant.
        const picture = [...(ce.clipboardData?.files ?? [])].find((f) => pictureName(f.type));
        // The middle button pastes what is selected, not what was copied.
        if (performance.now() - middleAt < 1000) return;
        e.preventDefault();
        e.stopPropagation();
        if (picture) void typePaths((put) => sendPicture(picture, put));
        else void pasteCopied();
        return;
      }
      // Never left to xterm.js, which sends everything as it is.
      e.preventDefault();
      e.stopPropagation();
      if (needsPasteConfirm(text)) setPendingPaste(cleanPaste(text));
      else sendPaste(text);
    };
    el.addEventListener("paste", onPaste, true);
    const stopInputMethod = sendInputMethodTextOnce(term, el);
    // Ctrl+scroll sizes the text, like other terminals. One step per notch.
    let wheel = 0;
    const onWheel = (e: WheelEvent) => {
      if (!(isMac ? e.metaKey : e.ctrlKey)) return;
      e.preventDefault();
      e.stopPropagation();
      wheel += e.deltaMode === 0 ? e.deltaY / 60 : e.deltaY / 3;
      if (Math.abs(wheel) < 1) return;
      live.current.onZoom?.(wheel < 0 ? 1 : -1);
      wheel = 0;
    };
    el.addEventListener("wheel", onWheel, { capture: true, passive: false });
    const onPointerDown = (e: PointerEvent) => {
      if (e.button === 1) middleAt = performance.now();
      live.current.onFocus(live.current.tab.id);
      // While matches are marked, new output selects the current one again, and would take away
      // what is being selected by hand. The next Enter in the find bar marks them again.
      search.clearDecorations();
      setFound(null);
    };
    el.addEventListener("pointerdown", onPointerDown);

    let callOff = () => {};
    let rest: ReturnType<typeof setTimeout> | undefined;
    const refit = () => {
      clearTimeout(rest);
      if (!el.offsetParent) return; // hidden pane
      // Redrawing a terminal takes longer than a frame, and the moving panel covers this one.
      const wait = msUntilRest();
      if (wait > 0) {
        rest = setTimeout(refit, wait + 20);
        return;
      }
      callOff = inTurn(fitNow);
    };
    // Opening is the longest frame there is, and measuring lays the page out in the middle of it.
    let unchecked = !!size;
    const fitNow = () => {
      if (!el.offsetParent) return; // hidden pane
      try {
        fit.fit();
        if (unchecked) rememberCells(term, font);
        unchecked = false;
      } catch {
        // ignore in headless
      }
    };
    const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(refit) : null;
    if (ro) ro.observe(el);
    else window.addEventListener("resize", refit);
    if (unchecked) refit();

    return () => {
      clearTimeout(rest);
      callOff();
      ro?.disconnect();
      window.removeEventListener("resize", refit);
      el.removeEventListener("paste", onPaste, true);
      el.removeEventListener("dragover", onDragOver);
      el.removeEventListener("dragleave", onDragLeave);
      el.removeEventListener("drop", onDrop);
      stopInputMethod();
      el.removeEventListener("pointerdown", onPointerDown);
      el.removeEventListener("wheel", onWheel, { capture: true });
      unsub();
      void recorderRef.current?.stop();
      recorderRef.current = null;
      osc52Sub.dispose();
      dataSub.dispose();
      keySub.dispose();
      marks.dispose();
      words.dispose();
      foundSub.dispose();
      scrollSub.dispose();
      trail.dispose();
      suggest.dispose();
      quick.dispose();
      quickRef.current = null;
      clearTimeout(lookTimer.current);
      looking.current = null;
      suggestRef.current = null;
      trailRef.current = null;
      marksRef.current = null;
      binarySub.dispose();
      resizeSub.dispose();
      stirSub.dispose();
      cursorRest.dispose();
      bellSub.dispose();
      titleSub.dispose();
      folder.dispose();
      if (webglRef.current) {
        try {
          webglRef.current.dispose();
        } catch {
          // ignore disposal errors on already-lost context
        }
        webglRef.current = null;
      }
      term.dispose();
      openedRef.current = false;
      termRef.current = null;
      searchRef.current = null;
      fitRef.current = null;
    };
  }, [tab.id, subscribe, needsPasteConfirm, sendPaste, begun]);

  // The tab reconnected: same terminal and scrollback, new session behind it.
  const sessionRef = useRef(tab.sessionId);
  useEffect(() => {
    if (sessionRef.current === tab.sessionId) return;
    sessionRef.current = tab.sessionId;
    const term = termRef.current;
    if (!term) return;
    live.current.onResize(tab.sessionId, term.cols, term.rows);
    // The Reconnect button that had the focus is gone; typing belongs to the shell again.
    if (visible && focused && !modalHasFocus()) term.focus();
  }, [tab.sessionId, visible, focused]);

  // Apply appearance changes in place: no remount, no lost scrollback.
  const dressedRef = useRef<Terminal | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: these are the settings it applies; the padding is CSS and only needs the refit
  useEffect(() => {
    const term = termRef.current;
    if (!term) return;
    if (dressedRef.current !== term) {
      dressedRef.current = term; // Just created with these settings.
      return;
    }
    // The font itself is set below, once it can be drawn.
    term.options.fontWeight = weightOf(settings);
    term.options.fontWeightBold = boldOf(settings);
    term.options.minimumContrastRatio = settings.minimumContrast ?? 1;
    term.options.fontSize = settings.fontSize;
    term.options.lineHeight = settings.lineHeight ?? 1.2;
    term.options.letterSpacing = settings.letterSpacing ?? 0;
    term.options.cursorStyle = settings.cursorStyle ?? "block";
    restRef.current?.set(settings.cursorBlink ?? true);
    term.options.scrollback = settings.scrollback ?? 5000;
    term.options.screenReaderMode = settings.screenReaderMode ?? false;
    term.options.smoothScrollDuration = scrollMs(settings.animationLevel);
    if (trailRef.current) trailRef.current.enabled = settings.cursorTrail ?? true;
    if (suggestRef.current) suggestRef.current.enabled = settings.suggestions ?? true;
    if (quickRef.current) quickRef.current.enabled = settings.quickEcho ?? true;
    const theme = toXtermTheme(settings.terminalTheme, settings.theme);
    // The current match is also selected, and that colour covers the one for matches. The find bar
    // has the keyboard then, so only the colour of a selection without it changes.
    const current = (isLight(theme.background) ? FOUND_LIGHT : FOUND).activeMatchBackground;
    term.options.theme = findOpen ? { ...theme, selectionInactiveBackground: current } : theme;
    try {
      fitRef.current?.fit();
    } catch {
      // ignore in headless
    }
  }, [
    settings.fontWeight,
    settings.minimumContrast,
    settings.padding,
    settings.fontSize,
    settings.lineHeight,
    settings.letterSpacing,
    settings.cursorStyle,
    settings.cursorBlink,
    settings.scrollback,
    settings.screenReaderMode,
    settings.cursorTrail,
    settings.suggestions,
    settings.quickEcho,
    settings.animationLevel,
    settings.terminalTheme,
    settings.theme,
    findOpen,
    begun,
  ]);

  const pictures = settings.pictures === true;
  // biome-ignore lint/correctness/useExhaustiveDependencies: another tab is another terminal
  useEffect(() => {
    const term = termRef.current;
    if (pictures && term && openedRef.current) return showPictures(term);
  }, [pictures, tab.id, begun]);

  // A canvas isn't redrawn when a font arrives. Setting the font again makes xterm measure its
  // cells and draw its characters again.
  useEffect(() => {
    if (!begun) return;
    const stack = settings.fontFamily;
    let stale = false;
    void ensureFont(stack).then((fresh) => {
      const term = termRef.current;
      if (stale || !term) return;
      const now = term.options.fontFamily;
      if (now?.trim() === stack.trim() && !fresh) return;
      // The same list with a space at the end is a change to xterm and the same to the browser.
      term.options.fontFamily = now === stack ? `${stack} ` : stack;
      try {
        fitRef.current?.fit();
      } catch {
        // ignore in headless
      }
    });
    return () => {
      stale = true;
    };
  }, [settings.fontFamily, begun]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: there is no terminal before `begun`
  useEffect(() => {
    if (suggestRef.current) suggestRef.current.snippets = snippets ?? [];
  }, [snippets, begun]);

  // A terminal on screen draws with the chip, and the hidden ones seen last keep it.
  const gpuDrawing = drawsWithChip(settings);
  const shownRef = useRef<Terminal | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: there is no terminal before `begun`
  useEffect(() => {
    const term = termRef.current;
    if (!term || !openedRef.current) return;
    if (visible && gpuDrawing) {
      const attach = () => {
        if (!webglRef.current && termRef.current === term) drawWithChip(term, webglRef);
      };
      if (shownRef.current === term) {
        attach();
        return;
      }
      shownRef.current = term;
      return whenSettled(attach);
    }
    if (!webglRef.current) return;
    const giveBack = () => {
      hiddenWithChip.delete(giveBack);
      try {
        quietStyles(() => webglRef.current?.dispose());
      } catch {
        // ignore
      }
      webglRef.current = null;
      measureOnCanvas(term);
    };
    if (!gpuDrawing) {
      giveBack();
      return;
    }
    hiddenWithChip.add(giveBack);
    if (hiddenWithChip.size > HIDDEN_WITH_CHIP) whenSettled(giveBackOldest);
    return () => {
      hiddenWithChip.delete(giveBack);
    };
  }, [visible, gpuDrawing, begun]);

  const fittedRef = useRef(false);
  useEffect(() => {
    if (!visible || !begun) {
      fittedRef.current = false;
      return;
    }
    const id = requestAnimationFrame(() => {
      // Only when it appears. One that merely gives the focus away is told when its size changes.
      if (!fittedRef.current) {
        fittedRef.current = true;
        try {
          fitRef.current?.fit();
        } catch {
          // ignore in jsdom
        }
      }
      // A session that finishes connecting must not pull focus out of an open
      // dialog or the palette; the user is typing there.
      if (focused && !modalHasFocus()) termRef.current?.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [visible, focused, begun]);

  useEffect(() => {
    if (findSignal > 0 && focused) {
      setFindOpen(true);
      requestAnimationFrame(() => findInputRef.current?.select());
    }
  }, [findSignal, focused]);

  useEffect(() => {
    if (pendingPaste !== null) cancelPasteRef.current?.focus();
  }, [pendingPaste]);

  useEffect(() => {
    if (pendingRun !== null) cancelRunRef.current?.focus();
  }, [pendingRun]);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) clearTimeout(copyTimerRef.current);
    };
  }, []);

  function find(query: string, where: "next" | "previous" | "here", by = findBy) {
    const search = searchRef.current;
    if (!search) return;
    try {
      const decorations = isLight(termBg) ? FOUND_LIGHT : FOUND;
      const options = { ...by, incremental: where === "here", decorations };
      const hit =
        where === "previous"
          ? search.findPrevious(query, options)
          : search.findNext(query, options);
      setFindMissed(query !== "" && !hit);
    } catch {
      setFindMissed(true); // A regular expression that isn't finished yet.
      setFound(null);
    }
  }

  function closeRunGuard(run: boolean) {
    const held = pendingRun;
    setPendingRun(null);
    termRef.current?.focus();
    if (!run || !held) return;
    suggestRef.current?.typed(held.rest);
    void onWrite(tab.sessionId, new TextEncoder().encode(held.rest));
  }

  async function handleCopy() {
    termRef.current?.focus();
    const sel = termRef.current?.getSelection();
    if (!sel) {
      onNotify?.("Select text in the terminal first");
      return;
    }
    await navigator.clipboard?.writeText(sel);
    setCopied(true);
    if (copyTimerRef.current !== null) clearTimeout(copyTimerRef.current);
    copyTimerRef.current = setTimeout(() => setCopied(false), 1400);
    onNotify?.("Copied selection", "success");
  }

  async function handleCopyOutput() {
    termRef.current?.focus();
    const text = marksRef.current?.lastOutput();
    if (!text) {
      onNotify?.(text === "" ? "The last command printed nothing" : "No finished command to copy");
      return;
    }
    await navigator.clipboard?.writeText(text);
    onNotify?.("Copied the last command's output", "success");
  }

  async function handlePasteButton() {
    let text = "";
    try {
      text = (await readClipboard?.()) ?? (await navigator.clipboard?.readText()) ?? "";
    } catch {
      onNotify?.(
        `Couldn't read the clipboard. Use ${isMac ? "⌘V" : "Ctrl+Shift+V"} instead.`,
        "error",
      );
    }
    // Enter belongs to the shell again, not to the button that was clicked.
    termRef.current?.focus();
    if (!text) return void pasteCopiedRef.current?.();
    if (needsPasteConfirm(text)) setPendingPaste(cleanPaste(text));
    else sendPaste(text);
  }

  const actions = useRef<Record<TerminalAction, () => void>>(null);
  actions.current = {
    copy: () => void handleCopy(),
    paste: () => void handlePasteButton(),
    find: () => setFindOpen(true),
    all: () => termRef.current?.selectAll(),
  };
  useEffect(() => {
    const el = containerRef.current;
    const act = (e: Event) => actions.current?.[(e as CustomEvent<TerminalAction>).detail]?.();
    el?.addEventListener(TERMINAL_ACTION, act);
    return () => el?.removeEventListener(TERMINAL_ACTION, act);
  }, []);

  function closeFind() {
    setFindOpen(false);
    setFound(null);
    searchRef.current?.clearDecorations();
    termRef.current?.clearSelection();
    termRef.current?.focus();
  }

  async function toggleRecording() {
    termRef.current?.focus();
    const running = recorderRef.current;
    if (running) {
      recorderRef.current = null;
      setRecording(false);
      await running.stop();
      onNotify?.(`Saved ${running.file.path}`, "success");
      return;
    }
    const term = termRef.current;
    if (!term || !onRecord) return;
    try {
      const file = await onRecord(tab.customTitle || tab.title);
      // The tab may have closed, or the button been pressed twice, while the file was created.
      if (termRef.current !== term || recorderRef.current) return file.close();
      recorderRef.current = new Recorder(file, term, tab.title, (err) => {
        recorderRef.current = null;
        setRecording(false);
        onNotify?.(`The recording stopped: ${errorText(err)}`, "error");
      });
      setRecording(true);
      onNotify?.(`Recording to ${file.path}`);
    } catch (err) {
      onNotify?.(`Couldn't record: ${errorText(err)}`, "error");
    }
  }

  const lineCount = pendingPaste ? pendingPaste.split(/\r\n|\r|\n/).length : 0;
  const statusLabel =
    activity === "closed"
      ? "Disconnected"
      : activity === "working"
        ? "Working"
        : activity === "attention"
          ? "Needs attention"
          : "Connected";

  // The host's padding must match the xterm canvas, or light themes show an inset box.
  const termBg = useMemo(
    () => toXtermTheme(settings.terminalTheme, settings.theme).background,
    [settings.terminalTheme, settings.theme],
  );
  const hostStyle = useMemo(
    () => ({ "--term-bg": termBg, "--term-pad": `${settings.padding ?? 8}px` }) as CSSProperties,
    [termBg, settings.padding],
  );

  const badges = (
    <>
      {tab.mosh && (
        <span className="chip chip-quiet" title="Survives sleep and network changes">
          Mosh
        </span>
      )}
      {tab.osc52Clipboard && (
        <span
          className="chip chip-quiet"
          title="Remote programs may write to your clipboard (OSC 52)"
        >
          OSC 52
        </span>
      )}
      <span className="sr-only">{statusLabel}</span>
    </>
  );
  const tools = (
    <div className="pane-tools">
      <IconButton
        label={copied ? "Copied selection" : "Copy selection"}
        shortcut={shortcutLabel("copy")}
        active={copied}
        onClick={() => void handleCopy()}
      >
        {copied ? (
          <Check size={15} className="ic-check-morph" aria-hidden="true" />
        ) : (
          <Copy size={15} aria-hidden="true" />
        )}
      </IconButton>
      {hasMarks && (
        <IconButton label="Copy output of the last command" onClick={() => void handleCopyOutput()}>
          <SquareTerminal size={15} />
        </IconButton>
      )}
      <IconButton label="Paste" onClick={() => void handlePasteButton()}>
        <ClipboardPaste size={15} />
      </IconButton>
      <IconButton
        label="Find in terminal"
        shortcut={shortcutLabel("find")}
        active={findOpen}
        onClick={() => (findOpen ? closeFind() : setFindOpen(true))}
      >
        <Search size={15} />
      </IconButton>
      {onRecord && (
        <IconButton
          label={recording ? "Stop recording" : "Record session (.cast)"}
          active={recording}
          className={recording ? "is-recording" : ""}
          onClick={() => void toggleRecording()}
        >
          <CircleDot size={15} />
        </IconButton>
      )}
      {onOpenSftp && (
        <IconButton label="Browse files (SFTP)" onClick={() => onOpenSftp(tab)}>
          <FolderTree size={15} />
        </IconButton>
      )}
      {onToggleTools && (
        <IconButton label="Server tools" active={toolsOpen} onClick={() => onToggleTools(tab)}>
          <Wrench size={15} />
        </IconButton>
      )}
    </div>
  );

  return (
    <section
      className={`pane${tab.isProd ? " is-prod" : ""}${focused ? " is-focused" : ""}`}
      data-color={color}
      {...envAttributes(tab.environment)}
      hidden={!visible}
      aria-label={`Terminal ${tab.title}`}
    >
      {toolsIn === "soon" || !visible ? null : toolsIn ? (
        createPortal(
          <InTurn>
            {badges}
            {tools}
          </InTurn>,
          toolsIn,
        )
      ) : (
        <div className="pane-bar">
          <div className="pane-title">
            {tab.host ? <ServerIcon host={tab.host} size="sm" /> : null}
            <span className={`activity-dot act-${activity}`} title={statusLabel} />
            <span className="pane-name">{tab.customTitle || tab.title}</span>
            {tab.environment && <EnvPill env={tab.environment} withIcon={tab.isProd} />}
            <span className="pane-sub mono">{tab.remoteTitle || tab.subtitle}</span>
            {badges}
          </div>
          <InTurn>{tools}</InTurn>
          {corner}
        </div>
      )}

      {tab.disconnectedReason && tab.broken && tab.way && (
        <TripLine
          way={tab.way}
          broken={tab.broken}
          trying={tab.reconnect?.at === null}
          answered={tab.answered}
        />
      )}

      {findOpen && (
        <search className="find-bar" aria-label="Find in terminal">
          <Search size={14} aria-hidden="true" />
          <input
            ref={findInputRef}
            type="text"
            aria-label="Find query"
            value={findQuery}
            aria-invalid={findMissed}
            // biome-ignore lint/a11y/noAutofocus: the find bar is opened explicitly to type into it
            autoFocus
            placeholder="Find…"
            onChange={(e) => {
              setFindQuery(e.target.value);
              find(e.target.value, "here");
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape") closeFind();
              if (e.key === "Enter") {
                find(findQuery, e.shiftKey ? "previous" : "next");
              }
            }}
          />
          <span className="find-count" role="status">
            {!findQuery || !found
              ? ""
              : found.of === 0
                ? "No match"
                : found.at < 0
                  ? `${found.of}${found.of >= 1000 ? "+" : ""} matches`
                  : `${found.at + 1} of ${found.of}`}
          </span>
          <div className="find-tools">
            {(["caseSensitive", "regex"] as const).map((k) => (
              <IconButton
                key={k}
                label={k === "regex" ? "Regular expression" : "Match case"}
                aria-pressed={findBy[k]}
                active={findBy[k]}
                onClick={() => {
                  const by = { ...findBy, [k]: !findBy[k] };
                  setFindBy(by);
                  // The addon compares the new options with themselves, and would keep the old marks.
                  searchRef.current?.clearDecorations();
                  find(findQuery, "here", by);
                }}
              >
                {k === "regex" ? <Regex size={15} /> : <CaseSensitive size={15} />}
              </IconButton>
            ))}
            <IconButton label="Previous match" onClick={() => find(findQuery, "previous")}>
              <ChevronUp size={15} />
            </IconButton>
            <IconButton label="Next match" onClick={() => find(findQuery, "next")}>
              <ChevronDown size={15} />
            </IconButton>
            <IconButton
              label="Always colour this word"
              disabled={!findQuery.trim() || findBy.regex}
              onClick={() => {
                if (!addHighlight(findQuery))
                  onNotify?.("Up to 20 words, of 64 letters at most", "error");
              }}
            >
              <Highlighter size={15} />
            </IconButton>
            <IconButton label="Close find" onClick={closeFind}>
              <X size={15} />
            </IconButton>
          </div>
          {colored.length > 0 && (
            <ul className="find-words" aria-label="Always coloured, in every terminal">
              {colored.map((w) => (
                <li key={w.text} className="chip">
                  <button
                    type="button"
                    aria-label={`Another colour for ${w.text}, now ${w.color}`}
                    onClick={() => recolorHighlight(w.text)}
                  >
                    <span
                      className="word-color"
                      style={{ background: HIGHLIGHT_COLORS[w.color] }}
                    />
                  </button>
                  {w.text}
                  <button
                    type="button"
                    aria-label={`Stop colouring ${w.text}`}
                    onClick={() => removeHighlight(w.text)}
                  >
                    <X size={12} aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </search>
      )}

      {pendingPaste !== null && (
        <div
          className="paste-guard"
          role="alertdialog"
          aria-label={`Confirm multi-line paste into ${tab.title}`}
          onKeyDown={(e) => {
            if (e.key === "Escape") setPendingPaste(null);
          }}
        >
          <div className="paste-guard-head">
            <TriangleAlert size={16} aria-hidden="true" />
            <strong>
              Paste {lineCount} lines into {tab.isProd ? "production host " : ""}
              {tab.title}?
            </strong>
          </div>
          <pre className="paste-preview">
            {pendingPaste.slice(0, 600)}
            {pendingPaste.length > 600 ? "\n…" : ""}
          </pre>
          <p className="muted small">Every line runs as soon as it reaches the shell.</p>
          <div className="row-end">
            <button
              ref={cancelPasteRef}
              type="button"
              className="btn"
              onClick={() => {
                setPendingPaste(null);
                termRef.current?.focus();
              }}
            >
              Cancel
            </button>
            <button
              type="button"
              className="btn btn-danger"
              onClick={() => {
                pasteConfirmed.current = true;
                sendPaste(pendingPaste);
                pasteConfirmed.current = false;
                setPendingPaste(null);
                termRef.current?.focus();
              }}
            >
              Paste anyway
            </button>
          </div>
        </div>
      )}

      {pendingRun !== null && (
        <div
          className="paste-guard"
          role="alertdialog"
          aria-label={`Confirm a command on ${tab.title}`}
          onKeyDown={(e) => {
            if (e.key === "Escape") closeRunGuard(false);
          }}
        >
          <div className="paste-guard-head">
            <TriangleAlert size={16} aria-hidden="true" />
            <strong>
              {pendingRun.why}. Run it on {tab.customTitle || tab.title}?
            </strong>
          </div>
          <p className="muted small">
            The command is still on the prompt, and nothing has run. Turn this question off in
            Appearance, Terminal.
          </p>
          <div className="row-end">
            <button
              ref={cancelRunRef}
              type="button"
              className="btn"
              onClick={() => closeRunGuard(false)}
            >
              Don't run
            </button>
            <button type="button" className="btn btn-danger" onClick={() => closeRunGuard(true)}>
              Run it
            </button>
          </div>
        </div>
      )}

      {tab.disconnectedReason && (
        <ReconnectBar
          reason={tab.disconnectedReason}
          auto={tab.reconnect}
          onReconnect={() => onReconnect(tab)}
          onStop={() => onStopReconnect?.(tab.id)}
          onClose={() => onClose(tab)}
        />
      )}

      <ConnectReceipt
        startedAt={tab.connectStartedAt}
        connectedAt={tab.connectedAt}
        shellReadyAt={tab.shellReadyAt}
      />
      {tab.isProd && (
        <div className="prod-watermark" aria-hidden="true">
          {(tab.environment && envName(tab.environment).toUpperCase()) || "PROD"}{" "}
          {tab.customTitle || tab.title}
        </div>
      )}
      <div
        ref={containerRef}
        className="terminal-host"
        style={hostStyle}
        data-terminal-id={tab.id}
      />
      {scrolledUp && (
        <button
          type="button"
          className="btn btn-sm to-latest"
          onClick={() => {
            termRef.current?.scrollToBottom();
            termRef.current?.focus();
          }}
        >
          <ArrowDownToLine size={14} aria-hidden="true" /> Jump to latest
        </button>
      )}
      {link && (
        <div className="link-hint">
          <span className="muted">
            {isMac ? "⌘" : "Ctrl"}+click to {link.does}
          </span>{" "}
          <span className="mono">{link.text}</span>
        </div>
      )}
    </section>
  );
}
