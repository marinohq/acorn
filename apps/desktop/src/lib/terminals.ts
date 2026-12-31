/** Names for the terminal ids saved with a host. Which ones are installed comes from the backend. */
const NAMES: Record<string, string> = {
  kitty: "Kitty",
  ghostty: "Ghostty",
  wezterm: "WezTerm",
  alacritty: "Alacritty",
  "windows-terminal": "Windows Terminal",
  tmux: "tmux",
  system: "the system terminal",
};

export const terminalName = (id: string): string => NAMES[id] ?? id;
