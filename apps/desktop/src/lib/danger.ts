import { followTyping } from "./suggest";

/**
 * Commands that are hard to take back. A seat belt for typing on the wrong server, not a
 * security measure: anyone can get around it, and it can't know every program.
 */
const RULES: Array<[RegExp, string]> = [
  [/^rm\b(?=.*\s(?:-[a-z]*r|--recursive))/i, "Deletes a folder with everything in it"],
  [/^(?:mkfs(?:\.\w+)?|wipefs|fdisk|parted|sgdisk)\b/, "Changes or erases a disk"],
  [/^dd\b.*\bof=\/dev\//, "Overwrites a disk"],
  [/^(?:shutdown|reboot|poweroff|halt)\b|^init\s+[06]\b/, "Turns the server off or restarts it"],
  [/^systemctl\s+(?:\S+\s+)*?(?:reboot|poweroff|halt)\b/, "Turns the server off or restarts it"],
  [/^systemctl\s+(?:-\S+\s+)*(?:stop|disable|mask)\b/, "Stops a service"],
  [/^kubectl\b.*\bdelete\b/, "Deletes from the cluster"],
  [/^(?:terraform|tofu)\b.*\bdestroy\b/, "Destroys infrastructure"],
  [/^(?:docker|podman)\b.*\b(?:prune|volume\s+rm)\b/, "Deletes containers, images or their data"],
  [/^git\s+push\b.*\s(?:--force(?!-with-lease)|-f)\b/, "Overwrites history on the remote"],
  [/^(?:iptables|ip6tables)\s+(?:-F|--flush)\b|^nft\s+flush\b/, "Removes firewall rules"],
  [
    /^(?:chmod|chown)\s+(?:-\S*R\S*|--recursive)\s.*\s\/(?:\s|$)/,
    "Changes rights on the whole system",
  ],
  [/^crontab\s+-r\b/, "Deletes all scheduled jobs"],
  [/^(?:userdel|deluser)\b/, "Deletes a user"],
];
/** Also inside a client such as `psql -c "…"`. */
const SQL: Array<[RegExp, string]> = [
  [/\bdrop\s+(?:table|database|schema)\b/i, "Deletes a table or database"],
  [/\btruncate\s+(?:table\s+)?\w/i, "Empties a table"],
  [/\bdelete\s+from\s+[\w."`]+\s*(?:;|"|'|$)/i, "Deletes every row of a table"],
];
/** Harmless programs that may well mention one of the others. */
const TALK = /^(?:echo|printf|man|tldr|which|type|whatis|grep|rg|history|apropos)\b/;
const WRAPPERS = /^(?:(?:sudo|doas|nohup|time|exec|command|env)\s+(?:-\S+\s+)*|\w+=\S*\s+)+/;

/** Why a command deserves a second look, or null. */
export function danger(command: string): string | null {
  if (/>\s*\/dev\/(?:sd|nvme|vd|hd|mmcblk)/.test(command)) return "Overwrites a disk";
  for (const part of command.split(/&&|\|\||[;|&\n(]/)) {
    const bare = part.trim().replace(WRAPPERS, "");
    if (TALK.test(bare)) continue;
    const hit = RULES.find(([re]) => re.test(bare));
    if (hit) return hit[1];
  }
  if (TALK.test(command.trim())) return null;
  return SQL.find(([re]) => re.test(command))?.[1] ?? null;
}

/** The same for a line on the screen, which begins with some prompt. */
export function dangerOnScreen(line: string): string | null {
  // Whatever stands behind the usual last sign of a prompt, the last one included.
  const starts = [...line.matchAll(/[$#%>❯➜›»λ]\s+/g)].map((m) => m.index + m[0].length);
  for (const at of starts.length ? starts : [0]) {
    const why = danger(line.slice(at));
    if (why) return why;
  }
  return null;
}

const PASTE_START = "\x1b[200~";
const PASTE_END = "\x1b[201~";

/**
 * Looks at input on its way to the shell. When it would run something dangerous, says why and
 * where to cut: what comes before may go out, the rest waits for an answer. Enter doesn't
 * always arrive alone, since fast keys can come grouped.
 */
export function holdBack(
  data: string,
  /** What was typed so far, or null when unknown. */
  typed: string | null,
  /** The prompt's line on the screen, which can lag behind on a slow connection. */
  screen: string,
): { why: string; at: number } | null {
  // The shell shows a marked paste first and runs nothing.
  const end = data.indexOf(PASTE_END);
  if (data.startsWith(PASTE_START) && end > 0 && end === data.length - PASTE_END.length)
    return null;
  let line = typed;
  let from = 0;
  for (const m of data.matchAll(/[\r\n]/g)) {
    const part = data.slice(from, m.index);
    if (part) line = followTyping(line, part);
    const why =
      (line === null ? null : danger(line)) ??
      // Only the first line continues what the screen shows.
      (from === 0 ? dangerOnScreen(screen + part) : null);
    if (why) return { why, at: m.index };
    line = "";
    from = m.index + 1;
  }
  return null;
}
