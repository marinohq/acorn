import type { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { latencyOf, QuickEcho } from "./quickEcho";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = "";
});

/** A server that answers after `delay` ms, and what the user sees meanwhile. */
function server(prompt = "me@box:~$ ", delay = 200) {
  document.body.innerHTML = '<div id="t"><div class="xterm-screen"></div></div>';
  const rows = [prompt];
  let draw = () => {};
  let left = 0;
  const active = {
    type: "normal",
    viewportY: 0,
    baseY: 0,
    get cursorY() {
      return rows.length - 1;
    },
    get cursorX() {
      return (rows.at(-1)?.length ?? 0) - left;
    },
    getLine: (y: number) => ({
      translateToString: (_: boolean, from = 0, to = 80) => (rows[y] ?? "").slice(from, to),
    }),
  };
  const term = {
    element: document.getElementById("t"),
    cols: 80,
    rows: 24,
    options: { fontSize: 14, fontFamily: "mono", theme: {} },
    buffer: { active },
    registerMarker: () => ({ line: rows.length - 1, dispose() {} }),
    onRender: (f: () => void) => {
      draw = f;
      return { dispose() {} };
    },
  } as unknown as Terminal;
  const echo = new QuickEcho(term, "tab");
  const say = (change: (row: string) => string, wait = delay) =>
    setTimeout(() => {
      const next = change(rows.pop() ?? "").split("\n");
      rows.push(...next);
      draw();
    }, wait);
  const press = (key: string, echoed = true) => {
    echo.typed(key);
    if (echoed) say((row) => (key === "\x7f" ? row.slice(0, -1) : row + key));
  };
  const enter = (output: string) => {
    echo.typed("\r");
    say((row) => `${row}\n${output}`);
  };
  const ghost = () => document.querySelector(".quick-echo")?.textContent ?? null;
  const pass = (ms: number) => vi.advanceTimersByTime(ms);
  const back = (cells: number) => {
    left = cells;
  };
  return { term, active, echo, say, press, enter, ghost, pass, back };
}

it("shows typing at once when the server is slow, until its answer is there", () => {
  const { press, ghost, pass } = server();
  press("l");
  expect(ghost(), "nobody knows yet whether this is a password").toBeNull();
  pass(200);
  press("s");
  press(" ");
  expect(ghost()).toBe("s  ");
  pass(200);
  expect(ghost(), "the server has said it all").toBeNull();
});

it("trusts a prompt that printed typing back before, from the first key on", () => {
  const { press, enter, ghost, pass } = server();
  press("l");
  pass(200);
  enter("a file\nme@box:~$ ");
  pass(200);
  press("p");
  expect(ghost()).toBe("p ");
});

it("never draws a password, however long the server takes", () => {
  const { press, enter, ghost, pass } = server();
  press("s");
  press("u");
  pass(200);
  enter("Password: ");
  pass(200);
  for (const key of "hunter2") {
    press(key, false);
    expect(ghost()).toBeNull();
    pass(500);
    expect(ghost()).toBeNull();
  }
  enter("\nPassword: ");
  pass(200);
  press("x", false);
  pass(500);
  expect(ghost()).toBeNull();
});

it("doesn't draw a password typed before its prompt has arrived", () => {
  const { press, enter, ghost, pass } = server();
  press("s");
  press("u");
  pass(200);
  enter("Password: ");
  press("h", false);
  press("i", false);
  expect(ghost()).toBeNull();
  pass(1000);
  expect(ghost()).toBeNull();
});

it("doesn't draw a password typed while the trusted prompt is still on screen", () => {
  const { press, enter, ghost, pass } = server();
  press("l");
  pass(200);
  enter("me@box:~$ ");
  pass(200);
  // All of this is sent before the server has answered any of it.
  for (const key of "su") press(key);
  enter("Password: ");
  for (const key of "su-secret") {
    press(key, false);
    expect(ghost()).toBeNull();
    pass(30);
    expect(ghost()).toBeNull();
  }
});

it("doesn't draw a password when two commands were sent ahead", () => {
  const { press, enter, ghost, pass } = server();
  press("l");
  pass(200);
  enter("me@box:~$ ");
  pass(200);
  press("w");
  enter("me@box:~$ ");
  pass(20);
  press("s", false);
  press("u", false);
  enter("");
  pass(185); // The first command is done and its prompt is there. `su` hasn't been answered.
  for (const key of "hunter2") {
    press(key, false);
    expect(ghost()).toBeNull();
  }
  pass(3000);
  expect(ghost()).toBeNull();
});

it("takes letters away at once too", () => {
  const { press, ghost, pass } = server();
  press("a");
  press("b");
  pass(200);
  press("\x7f");
  // One cell for the cursor and one that covers the old cursor.
  expect(ghost()).toBe("  ");
  pass(200);
  expect(ghost()).toBeNull();
});

it("stays out of the way on a fast connection, but not when an answer is late", () => {
  const { press, ghost, pass } = server("me@box:~$ ", 5);
  press("a");
  pass(5);
  press("b");
  expect(ghost()).toBeNull();
  pass(5);
  press("c", false);
  pass(60);
  expect(ghost()).toBe("c ");
});

it("gives up when only the shell knows the line, or a program has the screen", () => {
  const { active, press, ghost, pass } = server();
  press("a");
  pass(200);
  press("\t", false);
  press("b");
  expect(ghost()).toBeNull();
  const other = server();
  other.press("a");
  other.pass(200);
  active.type = "alternate";
  other.active.type = "alternate";
  other.press("b");
  expect(other.ghost()).toBeNull();
});

it("leaves letters alone that aren't one cell wide, and lines that would wrap", () => {
  const { press, ghost, pass } = server();
  press("a");
  pass(200);
  press("界");
  expect(ghost()).toBeNull();
  const long = server(`${"x".repeat(77)}$ `);
  long.press("a", false);
  long.pass(300);
  expect(long.ghost()).toBeNull();
});

it("says how long the server takes, and only when it is slow", () => {
  const slow = server();
  slow.press("a");
  slow.pass(200);
  expect(latencyOf("tab")).toBe(200);
  slow.echo.dispose();
  expect(latencyOf("tab")).toBeNull();
  const fast = server("$ ", 10);
  fast.press("a");
  fast.pass(10);
  expect(latencyOf("tab")).toBeNull();
});

it("can be switched off", () => {
  const { echo, press, ghost, pass } = server();
  echo.enabled = false;
  press("a");
  pass(200);
  press("b");
  pass(100);
  expect(ghost()).toBeNull();
});

it("doesn't blame the connection for a slow computer", async () => {
  const s = server(undefined, 200);
  const type = async (key: string) => {
    s.press(key);
    // It took this computer 180 of the 200 ms to even send the key.
    s.echo.sending(new Promise((done) => setTimeout(done, 180)));
    await vi.advanceTimersByTimeAsync(300);
  };
  for (const key of "ls -la /srv/app/current") await type(key);
  expect(latencyOf("tab")).toBeNull();
  s.press("x");
  s.pass(60);
  expect(s.ghost()).toBeNull();
});

/** A key such as Tab, and what the server makes of the line. */
const special = (s: ReturnType<typeof server>, key: string, change: (row: string) => string) => {
  s.echo.typed(key);
  s.say(change);
};

it("goes on after Tab completed a name, once the server has printed a letter back", () => {
  const s = server();
  s.press("c");
  s.pass(200);
  special(s, "\t", (row) => `${row}at notes`);
  s.pass(450);
  s.press(".");
  expect(s.ghost(), "this could be a password by now").toBeNull();
  s.pass(200);
  s.press("t");
  s.press("x");
  expect(s.ghost()).toBe("tx ");
  s.pass(200);
  expect(s.ghost()).toBeNull();
});

it("draws nothing after Tab while its answer may still be on the way", () => {
  const s = server();
  s.press("c");
  s.pass(200);
  special(s, "\t", (row) => `${row}at notes`);
  s.pass(20);
  for (const key of ".txt") {
    s.press(key);
    expect(s.ghost()).toBeNull();
    s.pass(20);
  }
});

it("draws nothing over the rest of a line the cursor went back into", () => {
  const s = server();
  for (const key of "ls") s.press(key);
  s.pass(200);
  s.echo.typed("\x1b[D");
  s.back(1);
  s.pass(450);
  s.press("x");
  s.pass(200);
  s.press("y");
  expect(s.ghost()).toBeNull();
});

it("never draws a password after Tab or an arrow key either", () => {
  const s = server();
  for (const key of "su") s.press(key);
  s.pass(200);
  s.enter("Password: ");
  s.pass(200);
  s.echo.typed("\x1b[A");
  s.pass(450);
  for (const key of " hunter") {
    s.press(key, false);
    s.pass(450);
    expect(s.ghost()).toBeNull();
  }
});
