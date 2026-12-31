/**
 * App-level keyboard shortcuts.
 *
 * Rule: a shortcut must never steal a key a shell or TUI needs. On Linux and
 * Windows every app shortcut therefore uses Ctrl+Shift (like Kitty, GNOME
 * Terminal and Windows Terminal). Plain Ctrl+K is only honoured when focus is
 * outside a terminal. On macOS, ⌘ never reaches the shell, so ⌘ combos are safe.
 */
export type ShortcutAction =
  | "palette"
  | "newConnection"
  | "closeTab"
  | "nextTab"
  | "prevTab"
  | "split"
  | "splitDown"
  | "nextPane"
  | "prevPane"
  | "zoomPane"
  | "zen"
  | "compose"
  | "list"
  | "lock"
  | "find"
  | "copy"
  | "clear"
  | "gotoTab";

export const isMac =
  typeof navigator !== "undefined" &&
  /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

function isInTerminal(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(".xterm") !== null;
}

export interface MatchedShortcut {
  action: ShortcutAction;
  index?: number;
}

export function matchShortcut(e: KeyboardEvent, mac = isMac): MatchedShortcut | null {
  const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  if (e.ctrlKey && !e.altKey && !e.metaKey && key === "Tab") {
    return { action: e.shiftKey ? "prevTab" : "nextTab" };
  }
  if (mac) {
    if (!e.metaKey || e.ctrlKey || e.altKey) return null;
    if (!e.shiftKey) {
      if (e.code === "BracketRight") return { action: "nextPane" };
      if (e.code === "BracketLeft") return { action: "prevPane" };
      if (key === "k" || key === "p") return { action: "palette" };
      if (key === "t") return { action: "newConnection" };
      if (key === "w") return { action: "closeTab" };
      if (key === "d") return { action: "split" };
      if (key === "f") return { action: "find" };
      if (key === "b") return { action: "list" };
      if (/^[1-9]$/.test(key)) return { action: "gotoTab", index: Number(key) - 1 };
      return null;
    }
    if (key === "d") return { action: "splitDown" };
    if (key === "Enter") return { action: "zoomPane" };
    if (key === "z") return { action: "zen" };
    if (key === "m") return { action: "compose" };
    if (key === "l") return { action: "lock" };
    if (key === "k") return { action: "clear" };
    if (key === "[") return { action: "prevTab" };
    if (key === "]") return { action: "nextTab" };
    return null;
  }
  if (e.metaKey || e.altKey || !e.ctrlKey) return null;
  if (e.shiftKey) {
    // Shift turns brackets into braces, and differently per keyboard: go by the key itself.
    if (e.code === "BracketRight") return { action: "nextPane" };
    if (e.code === "BracketLeft") return { action: "prevPane" };
    switch (key) {
      case "e":
        return { action: "splitDown" };
      case "Enter":
        return { action: "zoomPane" };
      case "p":
        return { action: "palette" };
      case "t":
        return { action: "newConnection" };
      case "w":
        return { action: "closeTab" };
      case "d":
        return { action: "split" };
      case "z":
        return { action: "zen" };
      case "m":
        return { action: "compose" };
      case "b":
        return { action: "list" };
      case "l":
        return { action: "lock" };
      case "f":
        return { action: "find" };
      case "c":
        return { action: "copy" };
      case "k":
        return { action: "clear" };
      default:
        return null;
    }
  }
  // Plain Ctrl combos below are real keys in a shell (Ctrl+K kills the line,
  // Ctrl+2 is NUL, Ctrl+3 is ESC), so they only act outside the terminal.
  if (isInTerminal(e.target)) return null;
  if (key === "k") return { action: "palette" };
  if (/^[1-9]$/.test(key)) return { action: "gotoTab", index: Number(key) - 1 };
  return null;
}

const LABELS: Record<Exclude<ShortcutAction, "gotoTab">, [string, string]> = {
  palette: ["Ctrl+Shift+P", "⌘K"],
  newConnection: ["Ctrl+Shift+T", "⌘T"],
  closeTab: ["Ctrl+Shift+W", "⌘W"],
  nextTab: ["Ctrl+Tab", "⌘⇧]"],
  prevTab: ["Ctrl+Shift+Tab", "⌘⇧["],
  split: ["Ctrl+Shift+D", "⌘D"],
  splitDown: ["Ctrl+Shift+E", "⌘⇧D"],
  nextPane: ["Ctrl+Shift+]", "⌘]"],
  prevPane: ["Ctrl+Shift+[", "⌘["],
  zoomPane: ["Ctrl+Shift+Enter", "⌘⇧Enter"],
  list: ["Ctrl+Shift+B", "⌘B"],
  zen: ["Ctrl+Shift+Z", "⌘⇧Z"],
  compose: ["Ctrl+Shift+M", "⌘⇧M"],
  lock: ["Ctrl+Shift+L", "⌘⇧L"],
  find: ["Ctrl+Shift+F", "⌘F"],
  copy: ["Ctrl+Shift+C", "⌘C"],
  clear: ["Ctrl+Shift+K", "⌘⇧K"],
};

export function shortcutLabel(action: Exclude<ShortcutAction, "gotoTab">, mac = isMac): string {
  return LABELS[action][mac ? 1 : 0];
}
