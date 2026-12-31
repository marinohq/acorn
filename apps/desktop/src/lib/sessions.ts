import type { SessionTabState } from "../components/TerminalTab";

export const sameServer = (a: SessionTabState, b: SessionTabState) =>
  a.hostId ? a.hostId === b.hostId : !b.hostId && a.title === b.title;

/** The lowest number no other session of this server has. It keeps it when others close or move. */
export function nextNumber(tabs: readonly SessionTabState[], tab: SessionTabState): number {
  const taken = new Set(tabs.filter((t) => sameServer(t, tab)).map((t) => t.number));
  let number = 1;
  while (taken.has(number)) number++;
  return number;
}

/** A name that no other open session has, for lists where the servers are mixed. */
export function fullName(tab: SessionTabState, tabs: readonly SessionTabState[]): string {
  if (tab.customTitle) return `${tab.title}, ${tab.customTitle}`;
  const alone = !tabs.some((t) => t.id !== tab.id && sameServer(t, tab));
  return alone ? tab.title : `${tab.title}, Session ${tab.number ?? 1}`;
}
