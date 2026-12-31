import { expect, it, vi } from "vitest";
import { DemoShell } from "./demoShell";

const P = "$ ";
const make = (exit = () => {}) => new DemoShell({ user: "ops", host: "edge" }, P, exit);
/** The last line on screen, as the shell would draw it. */
const last = (out: string) => out.slice(out.lastIndexOf("\r") + 1).replace("\x1b[K", "");

it("runs a command on Enter and gives a new prompt on the next line", () => {
  const shell = make();
  expect(shell.feed("whoami")).toBe("whoami");
  expect(shell.feed("\r")).toBe("\r\nops\r\n$ ");
  expect(shell.feed("\r")).toBe("\r\n$ ");
  expect(shell.feed("nonsense\r")).toContain("nonsense: not in this preview");
});

it("clears the screen", () => {
  expect(make().feed("clear\r")).toBe("clear\x1b[2J\x1b[H$ ");
});

it("edits the line like a shell", () => {
  const shell = make();
  expect(last(shell.feed("echo ac\x1b[Db"))).toBe("$ echo abc\x1b[1D");
  expect(shell.feed("\r")).toBe("\r\nabc\r\n$ ");
  expect(shell.feed("abc\x7f\x7f")).toBe("abc\b \b\b \b");
  expect(shell.feed("\x03")).toBe("^C\r\n$ ");
  expect(shell.feed("\x7f")).toBe("");
  expect(last(shell.feed("one two\x17"))).toBe("$ one ");
  expect(last(shell.feed("\x15"))).toBe("$ ");
});

it("finds earlier commands with the arrows", () => {
  const shell = make();
  shell.feed("pwd\rdate\r");
  expect(last(shell.feed("\x1b[A"))).toBe("$ date");
  expect(last(shell.feed("\x1bOA"))).toBe("$ pwd");
  expect(last(shell.feed("\x1b[B\x1b[B"))).toBe("$ ");
});

it("ends the session on exit", () => {
  const exit = vi.fn();
  make(exit).feed("exit\r");
  make(exit).feed("\x04");
  expect(exit).toHaveBeenCalledTimes(2);
});
