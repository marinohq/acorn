import { ImageAddon } from "@xterm/addon-image";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Terminal } from "@xterm/xterm";
import { describe, expect, it } from "vitest";
import { PICTURE_LIMITS } from "./pictures";
import { ShellMarks } from "./shellMarks";
import { TERMINAL_FEATURES, type TerminalFeature } from "./terminalFeatures";

function terminal() {
  const term = new Terminal({ allowProposedApi: false, cols: 20, rows: 5 });
  const replies: string[] = [];
  term.onData((d) => replies.push(d));
  const write = (s: string) => new Promise<void>((done) => term.write(s, done));
  /** What the terminal answers to a query. */
  const ask = async (query: string) => {
    replies.length = 0;
    await write(query);
    return replies.join("");
  };
  /** 1 or 2 means the mode exists and is on or off; 0 means unknown. */
  const hasMode = async (mode: number) =>
    /\$y$/.test(await ask(`\x1b[?${mode}$p`)) && !replies.join("").includes(`?${mode};0$`);
  return { term, write, ask, hasMode };
}

const PROBES: Record<TerminalFeature, () => Promise<boolean>> = {
  truecolor: async () => {
    const t = terminal();
    await t.write("\x1b[38;2;1;2;3mx");
    const cell = t.term.buffer.active.getLine(0)?.getCell(0);
    return !!cell?.isFgRGB() && cell.getFgColor() === 0x010203;
  },
  bracketedPaste: () => terminal().hasMode(2004),
  mouse: () => terminal().hasMode(1006),
  syncOutput: () => terminal().hasMode(2026),
  underlines: async () => {
    const t = terminal();
    await t.write("\x1b[4:3;58:2::1:2:3mx\x1b[0my");
    const line = t.term.buffer.active.getLine(0);
    return !!line?.getCell(0)?.isUnderline() && !line.getCell(1)?.isUnderline();
  },
  links: async () => {
    const t = terminal();
    t.term.loadAddon(new WebLinksAddon(() => {}));
    await t.write("\x1b]8;;https://example.com\x1b\\text\x1b]8;;\x1b\\");
    return t.term.buffer.active.getLine(0)?.translateToString(true) === "text";
  },
  shellMarks: async () => {
    const t = terminal();
    const marks = new ShellMarks(t.term);
    await t.write("\x1b]133;A\x07$ ");
    return marks.any;
  },
  clipboard: async () => true, // our own handler; usability.test.tsx covers it
  kittyKeyboard: async () => (await terminal().ask("\x1b[?u")) !== "",
  pictures: async () => {
    const t = terminal();
    t.term.loadAddon(new ImageAddon(PICTURE_LIMITS));
    return /[?;]4[;c]/.test(await t.ask("\x1b[c"));
  },
  kittyGraphics: async () => (await terminal().ask("\x1b_Gi=1,a=q,s=1,v=1;AAAA\x1b\\")) !== "",
  notifications: async () => (await terminal().ask("\x1b]99;i=1:p=?;\x1b\\")) !== "",
};

describe("the list of terminal features", () => {
  it.each(TERMINAL_FEATURES)("is right about: $label", async ({ id, supported }) => {
    expect(await PROBES[id]()).toBe(supported);
  });
});

describe("shell marks", () => {
  const prompt = "\x1b]133;A\x07$ \x1b]133;B\x07";
  const run = (cmd: string, out: string, code: number) =>
    `${prompt}${cmd}\r\n\x1b]133;C\x07${out}\x1b]133;D;${code}\x07`;

  it("copies the last output, with wrapped lines joined, and reports the exit code", async () => {
    const t = terminal();
    const codes: Array<number | undefined> = [];
    const marks = new ShellMarks(t.term, (c) => codes.push(c));
    expect(marks.lastOutput()).toBeNull();
    await t.write(run("ls", "one\r\ntwo\r\n", 0));
    expect(marks.lastOutput()).toBe("one\ntwo\n");
    const long = "a".repeat(25);
    await t.write(run("long", `${long}\r\nend\r\n`, 2) + prompt);
    expect(marks.lastOutput()).toBe(`${long}\nend\n`);
    expect(codes).toEqual([undefined, 0, 2]);
  });

  it("keeps the last line of output that has no newline", async () => {
    const t = terminal();
    const marks = new ShellMarks(t.term);
    await t.write(run("printf", "no newline", 0));
    await t.write(`\r\n${prompt}`);
    expect(marks.lastOutput()).toBe("no newline\n");
  });

  it("jumps between prompts and stops at the ends", async () => {
    const t = terminal();
    const marks = new ShellMarks(t.term);
    for (let i = 0; i < 4; i++) await t.write(run(`c${i}`, "x\r\n".repeat(6), 0));
    await t.write(prompt);
    const top = () => t.term.buffer.active.viewportY;
    const start = top();
    expect(marks.jump("next")).toBe(true);
    while (marks.jump("previous"));
    expect(top()).toBe(0);
    expect(marks.jump("next")).toBe(true);
    expect(top()).toBeGreaterThan(0);
    expect(top()).toBeLessThan(start);
  });

  it("ignores marks from full-screen programs", async () => {
    const t = terminal();
    const marks = new ShellMarks(t.term);
    await t.write(`\x1b[?1049h${prompt}`);
    expect(marks.any).toBe(false);
  });
});
