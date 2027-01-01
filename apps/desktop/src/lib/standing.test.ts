import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SessionTabState } from "../components/TerminalTab";
import { bySituation, Commands, standingOf, useSituations } from "./standing";

const tab = (id: string, more: Partial<SessionTabState> = {}) =>
  ({ id, title: id, disconnectedReason: null, isProd: false, ...more }) as SessionTabState;

describe("how a session stands", () => {
  it("needs you when the line broke, a command failed or it rang", () => {
    expect(
      standingOf(tab("a", { disconnectedReason: "timeout", broken: {} as never }), "closed"),
    ).toEqual({ is: "needs", text: "Connection lost" });
    expect(
      standingOf(
        tab("a", { disconnectedReason: "timeout", reconnect: { attempt: 2 } as never }),
        "closed",
      ).text,
    ).toBe("Connection lost, trying again");
    expect(standingOf(tab("a"), "attention")).toEqual({ is: "needs", text: "Terminal bell" });
    expect(
      standingOf(tab("a"), "attention", { last: { ms: 12_000, exitCode: 2 }, unseen: true }),
    ).toEqual({ is: "needs", text: "Command failed after 12 s (exit code 2)" });
  });

  it("is finished until you have looked, then quiet", () => {
    const last = { ms: 252_000, exitCode: 0 };
    expect(standingOf(tab("a"), "attention", { last, unseen: true })).toEqual({
      is: "done",
      text: "Command finished after 4 min 12 s",
    });
    expect(standingOf(tab("a"), "connected", { last, unseen: false }).is).toBe("quiet");
  });

  it("is quiet when the shell ended by itself, and says why", () => {
    expect(standingOf(tab("a", { disconnectedReason: "Shell ended" }), "closed")).toEqual({
      is: "quiet",
      text: "Shell ended",
    });
  });

  it("runs while a command runs, unless it asks for you", () => {
    const ran = { since: 1, unseen: false };
    expect(standingOf(tab("a"), "working", ran).is).toBe("running");
    expect(standingOf(tab("a"), "attention", ran).is).toBe("needs");
  });

  it("sorts sessions, and leaves out what is empty", () => {
    const tabs = [tab("quiet"), tab("rang"), tab("runs")];
    const groups = bySituation(
      tabs,
      new Map([["rang", "attention"]]),
      new Map([["runs", { since: 1, unseen: false }]]),
    );
    expect(groups.map((g) => [g.title, g.sessions.map((s) => s.tab.id)])).toEqual([
      ["Needs you", ["rang"]],
      ["Running", ["runs"]],
      ["Quiet", ["quiet"]],
    ]);
  });
});

describe("the commands of all sessions", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());
  const OK = { ms: 5_000, exitCode: 0 };
  const BAD = { ms: 5_000, exitCode: 2 };
  const setup = () => {
    const c = new Commands();
    const told = vi.fn();
    c.subscribe(told);
    const now = (id = "a") => {
      vi.advanceTimersByTime(300);
      return c.now().get(id);
    };
    return { c, told, now };
  };

  it("says nothing about a command that is over at once in front of you", () => {
    const { c, told, now } = setup();
    c.started("a");
    c.done("a", { ms: 200, exitCode: 0 }, true);
    vi.advanceTimersByTime(5_000);
    expect(now()).toBeUndefined();
    expect(told).not.toHaveBeenCalled();
  });

  it("knows one that takes longer, its end, and that you looked", () => {
    const { c, told, now } = setup();
    c.started("a");
    vi.advanceTimersByTime(5_000);
    expect(now()?.since).toBeTypeOf("number");
    c.done("a", OK, false);
    expect(now()).toEqual({ last: OK, unseen: true });
    c.seen("a");
    c.seen("a");
    expect(now()).toEqual({ last: OK, unseen: false });
    expect(told).toHaveBeenCalledTimes(3);
    c.keep(new Set());
    expect(now()).toBeUndefined();
  });

  it("forgets what ran when the shell is gone", () => {
    const { c, now } = setup();
    c.started("a");
    vi.advanceTimersByTime(5_000);
    c.ended("a");
    expect(now()).toBeUndefined();
    c.started("b");
    c.keep(new Set());
    vi.advanceTimersByTime(5_000);
    expect(now("b")).toBeUndefined();
  });

  it("keeps a failure nobody saw, until somebody looks", () => {
    const { c, now } = setup();
    c.done("a", BAD, false);
    c.done("a", OK, false);
    expect(now()).toEqual({ last: BAD, unseen: true });
    c.started("a");
    vi.advanceTimersByTime(5_000);
    expect(now()).toMatchObject({ last: BAD, unseen: true });
    c.done("a", { ms: 100, exitCode: 0 }, true);
    expect(now()).toBeUndefined();
  });

  it("leaves no timer behind when the app goes", () => {
    const { c } = setup();
    c.started("a");
    c.done("b", BAD, false);
    c.stop();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("draws a flood of marks a few times a second, not once each", () => {
    const { c, told, now } = setup();
    for (let i = 0; i < 5_000; i++) c.done("a", { ms: 0, exitCode: i % 2 }, false);
    now();
    expect(told).toHaveBeenCalledTimes(1);
  });
});

describe("a list to click in", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("moves no row under the pointer, and sorts again when it rests", () => {
    const tabs = [tab("a"), tab("b")];
    const commands = new Commands();
    const none = new Map();
    const { result } = renderHook(() => useSituations(tabs, none, commands));
    const places = () =>
      result.current.groups.map((g) => [g.title, g.sessions.map((s) => `${s.tab.id} ${s.is}`)]);
    const list = document.createElement("div");
    act(() => result.current.on.onPointerMove({ currentTarget: list }));
    act(() => {
      commands.done("b", { ms: 5_000, exitCode: 1 }, false);
      vi.advanceTimersByTime(300);
    });
    expect(places()).toEqual([["Quiet", ["a quiet", "b needs"]]]);
    act(() => vi.advanceTimersByTime(10_000));
    expect(places()).toEqual([
      ["Needs you", ["b needs"]],
      ["Quiet", ["a quiet"]],
    ]);
  });

  it("holds a session that opens meanwhile, lets go when the pointer leaves, and ends its timer", () => {
    const commands = new Commands();
    const none = new Map();
    const { result, rerender, unmount } = renderHook(
      ({ tabs }) => useSituations(tabs, none, commands),
      { initialProps: { tabs: [tab("a")] } },
    );
    const titles = () => result.current.groups.map((g) => g.title);
    const list = document.createElement("div");
    const fail = (id: string) =>
      act(() => {
        commands.done(id, { ms: 5_000, exitCode: 1 }, false);
        vi.advanceTimersByTime(300);
      });
    act(() => result.current.on.onPointerMove({ currentTarget: list }));
    rerender({ tabs: [tab("a"), tab("b")] });
    fail("b");
    expect(titles()).toEqual(["Quiet"]);
    act(() => result.current.on.onPointerLeave({ currentTarget: list }));
    expect(titles()).toEqual(["Needs you", "Quiet"]);
    act(() => result.current.on.onWheel({ currentTarget: list }));
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
