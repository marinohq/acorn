import type { Terminal } from "@xterm/xterm";
import { afterEach, expect, it } from "vitest";
import { completion, followTyping, forgetCommands, rememberCommand, Suggestions } from "./suggest";

afterEach(forgetCommands);

const type = (...keys: string[]) => keys.reduce<string | null>(followTyping, "");

it("follows a line being typed and gives up when it can't know", () => {
  expect(type("l", "s", " ", "-x", "\x7f", "la")).toBe("ls -la");
  expect(type("l", "\x1b[I", "s")).toBe("ls");
  expect(type("l", "\x1b[D", "s")).toBeNull();
  expect(type("l", "\t", "s", "\r", "pwd")).toBe("pwd");
  expect(type("rm", "\x03", "ls")).toBe("ls");
});

it("suggests the latest command of the same server, then snippets", () => {
  rememberCommand("web", "git show");
  rememberCommand("web", "git pull --rebase");
  rememberCommand("db", "git log");
  expect(completion("git ", "web", ["git fetch"])).toBe("pull --rebase");
  expect(completion("git s", "web", [])).toBe("how");
  expect(completion("git f", "web", ["git fetch"])).toBe("etch");
  expect(completion("g", "web", []), "too short").toBeNull();
  expect(completion("git log", "db", []), "complete").toBeNull();
  expect(completion("ec", "db", ["echo a\nrm b"]), "several lines").toBeNull();
});

it("never remembers a command that carries a secret, and forgets on lock", () => {
  for (const c of ["mysql -phunter2", "export TOKEN=abc", "curl -d password=x", " hidden one"])
    rememberCommand("web", c);
  for (const typed of ["mysql", "export", "curl", " hidden"])
    expect(completion(typed, "web", [])).toBeNull();
  rememberCommand("web", "uptime");
  forgetCommands();
  expect(completion("up", "web", [])).toBeNull();
});

/** A screen that prints only what the test says. */
function screen() {
  const rows = ["$ "];
  let draw = () => {};
  const line = (text = "") => ({
    translateToString: (_: boolean, from = 0, to = text.length) => text.slice(from, to),
  });
  const active = {
    type: "normal",
    viewportY: 0,
    baseY: 0,
    get cursorY() {
      return rows.length - 1;
    },
    get cursorX() {
      return rows.at(-1)?.length ?? 0;
    },
    getLine: (y: number) => line(rows[y]),
  };
  const term = {
    buffer: { active },
    onRender: (f: () => void) => {
      draw = f;
      return { dispose() {} };
    },
  } as unknown as Terminal;
  const print = (text: string) => {
    const [first = "", ...more] = text.split("\n");
    rows[rows.length - 1] += first;
    rows.push(...more);
    draw();
  };
  return { term, print };
}

it("learns what the server printed back, even when Enter came first", () => {
  const { term, print } = screen();
  const s = new Suggestions(term, "web");
  for (const key of "uptime") s.typed(key);
  print("upt"); // The rest is still on its way.
  s.typed("\r");
  expect(completion("up", "web", [])).toBeNull();
  print("ime\n14:02 up 3 days\n$ ");
  expect(completion("up", "web", [])).toBe("time");
  for (const key of "upt") s.typed(key);
  print("upt");
  expect(s.shown).toBe("ime");
});

it("never learns an answer the server hides, even if the screen happens to hold it", () => {
  const { term, print } = screen();
  const s = new Suggestions(term, "web");
  print("su root\nPassword: ");
  for (const key of "root") s.typed(key);
  print("");
  s.typed("\r");
  print("\n$ ");
  expect(completion("ro", "web", [])).toBeNull();
  expect(s.shown).toBeNull();
});
