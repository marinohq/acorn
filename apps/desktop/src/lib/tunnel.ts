import type { TunnelInput } from "../types";

export interface ParsedTunnel {
  mode: TunnelInput["mode"];
  bind: string;
  target: string | null;
}

/** The same as `ssh` takes it. An IPv6 address is in brackets there. */
export function sshOption({ mode, bind, target }: ParsedTunnel): string {
  const flag = { local: "-L", remote: "-R", dynamic: "-D" }[mode];
  const end = (text: string) => {
    const at = text.lastIndexOf(":");
    const host = text.slice(0, at);
    return host.includes(":") && !host.startsWith("[") ? `[${host}]${text.slice(at)}` : text;
  };
  return `${flag} ${[bind, ...(target ? [target] : [])].map(end).join(":")}`;
}

/** Parses the backend's OpenSSH-style summary (`-L a:1 -> b:2`, `-D a:1 (SOCKS5)`). */
export function parseTunnelSummary(summary: string): ParsedTunnel {
  const m = /^-(L|R|D)\s+(\S+)(?:\s+->\s+(\S+))?/.exec(summary.trim());
  if (!m) return { mode: "local", bind: summary, target: null };
  const mode: TunnelInput["mode"] = m[1] === "R" ? "remote" : m[1] === "D" ? "dynamic" : "local";
  return { mode, bind: m[2] ?? "", target: m[3] ?? null };
}
