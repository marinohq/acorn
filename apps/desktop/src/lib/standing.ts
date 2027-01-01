import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import type { SessionActivity, SessionTabState } from "../components/TerminalTab";
import { type CommandDone, commandText, failed } from "./commandDone";

/** What a session wants from you, most urgent first. */
export type Situation = "needs" | "running" | "done" | "quiet";

export interface Ran {
  /** A command runs since then (epoch ms). */
  since?: number;
  /** The one that ended last. */
  last?: CommandDone;
  /** It ended while nobody was looking. */
  unseen: boolean;
}

export interface Standing {
  is: Situation;
  text: string;
}

const clock = (ms: number) =>
  new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

export function standingOf(
  tab: SessionTabState,
  activity: SessionActivity | undefined,
  ran?: Ran,
): Standing {
  if (tab.reconnect) return { is: "needs", text: "Connection lost, trying again" };
  if (tab.broken) return { is: "needs", text: "Connection lost" };
  if (tab.disconnectedReason) return { is: "quiet", text: tab.disconnectedReason };
  const last = ran?.last && commandText(ran.last);
  if (ran?.unseen && ran.last && last)
    return { is: failed(ran.last) ? "needs" : "done", text: last };
  if (activity === "attention") return { is: "needs", text: "Terminal bell" };
  // No clock that counts: it would draw the list again every second.
  if (ran?.since) return { is: "running", text: `Running since ${clock(ran.since)}` };
  return { is: "quiet", text: last ?? "Connected" };
}

const TITLES: ReadonlyArray<[Situation, string]> = [
  ["needs", "Needs you"],
  ["running", "Running"],
  ["done", "Finished"],
  ["quiet", "Quiet"],
];

/**
 * The sessions by what they want from you. In each part they keep their order.
 * `held`: where a session stays for now, whatever it wants.
 */
export function bySituation(
  tabs: readonly SessionTabState[],
  activity: ReadonlyMap<string, SessionActivity>,
  commands: ReadonlyMap<string, Ran>,
  held?: ReadonlyMap<string, Situation>,
) {
  const all = tabs.map((tab) => {
    const now = standingOf(tab, activity.get(tab.id), commands.get(tab.id));
    return { tab, ...now, in: held?.get(tab.id) ?? now.is };
  });
  return TITLES.map(([is, title]) => ({
    is,
    title,
    sessions: all.filter((s) => s.in === is),
  })).filter((g) => g.sessions.length > 0);
}

const HOLD_MS = 10_000;

/**
 * Sessions by situation, for a list to click in. While the pointer moves over it, the wheel turns,
 * or the keyboard is in it, no row changes its place: the click would land on another one. The
 * words stay true.
 */
export function useSituations(
  tabs: readonly SessionTabState[],
  activity: ReadonlyMap<string, SessionActivity>,
  commands: Commands,
  /** Enclosing area whose rows would move too, such as the server list below. */
  area?: { current: Element | null },
) {
  const ran = useSyncExternalStore(commands.subscribe, commands.now);
  const [held, setHeld] = useState<ReadonlyMap<string, Situation>>();
  const groups = bySituation(tabs, activity, ran, held);
  const places = useRef<ReadonlyMap<string, Situation>>(new Map());
  places.current = new Map(groups.flatMap((g) => g.sessions.map((s) => [s.tab.id, g.is])));
  useEffect(() => {
    // A session opened while places are held keeps the place it arrived in.
    if (held && tabs.some((t) => !held.has(t.id))) setHeld(places.current);
  }, [held, tabs]);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const pointer = useRef(false);
  useEffect(() => () => clearTimeout(timer.current), []);

  const focusedIn = (list: Element) => list.contains(document.activeElement) && document.hasFocus();
  const stop = () => {
    clearTimeout(timer.current);
    setHeld(undefined);
  };
  const hold = (list: Element, byPointer: boolean) => {
    if (byPointer) pointer.current = true;
    setHeld((h) => h ?? places.current);
    clearTimeout(timer.current);
    // A pointer that only rests there doesn't keep the order for ever.
    const release = () => {
      pointer.current = false;
      if (focusedIn(list)) timer.current = setTimeout(release, HOLD_MS);
      else setHeld(undefined);
    };
    timer.current = setTimeout(release, HOLD_MS);
  };
  const leave = (list: Element) => {
    pointer.current = false;
    if (!focusedIn(list)) stop();
  };
  const blur = (list: Element, next: EventTarget | null) => {
    if (next instanceof Node && list.contains(next)) return;
    if (!pointer.current) stop();
  };

  const live = useRef({ hold, leave, blur });
  live.current = { hold, leave, blur };
  useEffect(() => {
    const el = area?.current;
    if (!el) return;
    const onMove = () => live.current.hold(el, true);
    const onWheel = () => live.current.hold(el, true);
    const onLeave = () => live.current.leave(el);
    const onFocusIn = () => live.current.hold(el, false);
    const onFocusOut = (e: Event) => live.current.blur(el, (e as FocusEvent).relatedTarget);
    el.addEventListener("pointermove", onMove);
    el.addEventListener("wheel", onWheel, { passive: true });
    el.addEventListener("pointerleave", onLeave);
    el.addEventListener("focusin", onFocusIn);
    el.addEventListener("focusout", onFocusOut);
    return () => {
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("pointerleave", onLeave);
      el.removeEventListener("focusin", onFocusIn);
      el.removeEventListener("focusout", onFocusOut);
    };
  }, [area]);

  const on = {
    onPointerMove: (e: { currentTarget: Element }) => hold(e.currentTarget, true),
    onWheel: (e: { currentTarget: Element }) => hold(e.currentTarget, true),
    onPointerLeave: (e: { currentTarget: Element }) => leave(e.currentTarget),
    onFocus: (e: { currentTarget: Element }) => hold(e.currentTarget, false),
    onBlur: (e: { currentTarget: Element; relatedTarget: EventTarget | null }) =>
      blur(e.currentTarget, e.relatedTarget),
  };
  return { groups, on };
}

/** A command that is over sooner isn't worth moving a line for. */
const TAKES_LONGER_MS = 2_000;
/** A server can print thousands of marks in a second. The lists are drawn this often at most. */
const TELL_MS = 250;

/**
 * The commands of all sessions, outside of React: most of them change nothing on the page, and
 * those that do draw only the lists that show them.
 */
export class Commands {
  private ran: ReadonlyMap<string, Ran> = new Map();
  private told = this.ran;
  private telling: ReturnType<typeof setTimeout> | undefined;
  private readonly starting = new Map<string, ReturnType<typeof setTimeout>>();
  private readonly listeners = new Set<() => void>();

  now = () => this.told;

  subscribe = (tell: () => void) => {
    this.listeners.add(tell);
    return () => {
      this.listeners.delete(tell);
    };
  };

  started(id: string) {
    this.stopWaiting(id);
    const since = Date.now();
    this.starting.set(
      id,
      setTimeout(() => {
        this.starting.delete(id);
        this.change(id, { ...this.missed(id), since });
      }, TAKES_LONGER_MS),
    );
  }

  done(id: string, last: CommandDone, watched: boolean) {
    this.stopWaiting(id);
    if (!watched) this.change(id, this.missed(id) ?? { last, unseen: true });
    else if (last.ms >= TAKES_LONGER_MS) this.change(id, { last, unseen: false });
    // What an earlier one said is old news now.
    else this.change(id, null);
  }

  /** The shell is gone, and whatever ran in it. */
  ended(id: string) {
    this.stopWaiting(id);
    const ran = this.ran.get(id);
    if (ran?.since) this.change(id, ran.last ? { last: ran.last, unseen: ran.unseen } : null);
  }

  seen(id: string) {
    const ran = this.ran.get(id);
    if (ran?.unseen) this.change(id, { ...ran, unseen: false });
  }

  /** Forget the sessions that are gone. */
  keep(ids: ReadonlySet<string>) {
    for (const id of this.starting.keys()) if (!ids.has(id)) this.stopWaiting(id);
    for (const id of this.ran.keys()) if (!ids.has(id)) this.change(id, null);
  }

  /** The app is going. Nothing may still be waiting after it. */
  stop() {
    for (const id of this.starting.keys()) this.stopWaiting(id);
    clearTimeout(this.telling);
    this.telling = undefined;
  }

  /** A failure stays until somebody has looked, whatever the shell does after it. */
  private missed(id: string): { last: CommandDone; unseen: boolean } | undefined {
    const ran = this.ran.get(id);
    return ran?.unseen && ran.last && failed(ran.last)
      ? { last: ran.last, unseen: true }
      : undefined;
  }

  private stopWaiting(id: string) {
    clearTimeout(this.starting.get(id));
    this.starting.delete(id);
  }

  private change(id: string, to: (Omit<Ran, "unseen"> & { unseen?: boolean }) | null) {
    if (!to && !this.ran.has(id)) return;
    const next = new Map(this.ran);
    if (to) next.set(id, { unseen: false, ...to });
    else next.delete(id);
    this.ran = next;
    this.telling ??= setTimeout(() => {
      this.telling = undefined;
      this.told = this.ran;
      for (const l of this.listeners) l();
    }, TELL_MS);
  }
}
