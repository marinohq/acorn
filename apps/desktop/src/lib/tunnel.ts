import type { TunnelInput } from "../types";

export interface ParsedTunnel {
  mode: TunnelInput["mode"];
  bind: string;
  target: string | null;
}

/** Parses the backend's OpenSSH-style summary (`-L a:1 -> b:2`, `-D a:1 (SOCKS5)`). */
export function parseTunnelSummary(summary: string): ParsedTunnel {
  const m = /^-(L|R|D)\s+(\S+)(?:\s+->\s+(\S+))?/.exec(summary.trim());
  if (!m) return { mode: "local", bind: summary, target: null };
  const mode: TunnelInput["mode"] = m[1] === "R" ? "remote" : m[1] === "D" ? "dynamic" : "local";
  return { mode, bind: m[2] ?? "", target: m[3] ?? null };
}
