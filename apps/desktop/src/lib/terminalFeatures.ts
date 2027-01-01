/**
 * What the built-in terminal supports. Shown in Appearance, so it must be true:
 * `terminalFeatures.test.ts` asks the real terminal engine about every line.
 */
export const TERMINAL_FEATURES = [
  { id: "truecolor", label: "16 million colours", supported: true },
  { id: "bracketedPaste", label: "Safe paste (bracketed paste)", supported: true },
  { id: "mouse", label: "Mouse in programs like vim and htop", supported: true },
  { id: "syncOutput", label: "Flicker-free redraw (synchronized output)", supported: true },
  { id: "underlines", label: "Curly and coloured underlines", supported: true },
  { id: "links", label: "Clickable links, shown before they open", supported: true },
  { id: "shellMarks", label: "Jump between commands (shell marks, OSC 133)", supported: true },
  {
    id: "clipboard",
    label: "Clipboard for remote programs, if you allow it per host",
    supported: true,
  },
  { id: "kittyKeyboard", label: "Kitty keyboard protocol", supported: false },
  { id: "pictures", label: "Pictures (Sixel, iTerm), if you switch them on", supported: true },
  { id: "kittyGraphics", label: "Kitty graphics", supported: false },
  { id: "notifications", label: "Desktop notifications (OSC 99)", supported: false },
] as const;

export type TerminalFeature = (typeof TERMINAL_FEATURES)[number]["id"];
