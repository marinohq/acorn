import { terminalTheme, uiTheme } from "../lib/look";
import { type ContrastAudit, rgbToHex, type TerminalTheme, type ThemePreset } from "../types";

/** Rust writes a colour as "#1e1e2e", the page works with its red, green and blue. */
type Sent = { id: string; name: string; terminal: unknown; ui: unknown };

export function readPresets(sent: Sent[]): ThemePreset[] {
  return sent.flatMap(({ id, name, terminal, ui }) => {
    const colours = terminalTheme(terminal);
    return colours ? [{ id, name, terminal: colours, ui: uiTheme(ui) ?? undefined }] : [];
  });
}

export function readAudited([sent, audit]: [unknown, ContrastAudit]): [
  TerminalTheme,
  ContrastAudit,
] {
  const theme = terminalTheme(sent);
  if (!theme) throw new Error("This theme has missing or invalid colours.");
  return [theme, audit];
}

export function themeForRust(t: TerminalTheme) {
  return {
    name: t.name,
    foreground: rgbToHex(t.foreground),
    background: rgbToHex(t.background),
    cursor: rgbToHex(t.cursor),
    selection_background: rgbToHex(t.selection_background),
    ansi: t.ansi.map(rgbToHex),
  };
}
