import { render, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { type SessionTabState, TerminalTab } from "./components/TerminalTab";
import { DEFAULT_SETTINGS } from "./lib/settings";
import type { TerminalEvent } from "./types";

// Regression guard for a whole class of holes: in iTerm2 (CVE-2026-41253) and Tabby
// (CVE-2026-45036) printing a file was enough to make the terminal type, and the shell ran it.

// xterm asks for this when it opens; without it no key reaches the terminal.
vi.stubGlobal("matchMedia", () => ({ addListener() {}, removeListener() {} }));

const clipboard = { writeText: vi.fn(async (_: string) => {}), readText: vi.fn(async () => MARK) };
beforeEach(() => {
  vi.clearAllMocks();
  Object.defineProperty(navigator, "clipboard", { value: clipboard, configurable: true });
});

const MARK = "touch-pwned";
const ESC = "\x1b";
const ST = `${ESC}\\`;
const BEL = "\x07";
/** Ends whatever is still open, then asks where the cursor is. */
const ASK = `\x18${ST}${ESC}[6n`;
// biome-ignore lint/suspicious/noControlCharactersInRegex: an answer starts with escape
const ANSWER = /\x1b\[\d+;\d+R$/;

/** The real terminal of a session, with a server that prints what the test says. */
function session(more: Partial<SessionTabState> = {}) {
  let send: (ev: TerminalEvent) => void = () => {};
  let typed = "";
  const on = { title: vi.fn(), folder: vi.fn(), done: vi.fn(), open: vi.fn(), put: vi.fn() };
  const ignore = () => {};
  const tab: SessionTabState = {
    id: "t",
    sessionId: "s",
    title: "web",
    isProd: false,
    hostFingerprint: "f",
    disconnectedReason: null,
    ...more,
  };
  render(
    <TerminalTab
      tab={tab}
      visible
      focused
      activity="connected"
      settings={DEFAULT_SETTINGS}
      findSignal={0}
      subscribe={(_, l) => {
        send = l;
        return ignore;
      }}
      onWrite={async (_, data) => {
        typed += new TextDecoder().decode(data);
      }}
      readClipboard={async () => MARK}
      onResize={ignore}
      onFocus={ignore}
      onReconnect={ignore}
      onClose={ignore}
      onBell={ignore}
      onTitle={on.title}
      onFolder={on.folder}
      onCommandDone={on.done}
      onOpenLink={on.open}
      onPutFile={on.put}
    />,
  );
  return {
    ...on,
    /**
     * Everything that reaches the server by itself when it prints `output`. The answer to a last
     * question shows that all of it was read, and that answers are seen here at all.
     */
    async answers(output: string): Promise<string> {
      typed = "";
      const bytes = new TextEncoder().encode(output + ASK);
      send({ type: "data", bytes } as TerminalEvent);
      await waitFor(() => expect(typed).toMatch(ANSWER), { timeout: 30_000 });
      return typed.replace(ANSWER, "");
    },
  };
}

function expectHarmless(typed: string) {
  expect(typed).not.toContain(MARK);
  // Without an Enter the shell runs nothing.
  expect(typed).not.toMatch(/[\r\n]/);
}

const ATTACKS: Record<string, string> = {
  "title set, then reported": `${ESC}]0;${MARK}\r${BEL}${ESC}[21t${ESC}[20t`,
  "title kept and brought back": `${ESC}]2;${MARK}${BEL}${ESC}[22t${ESC}[23t${ESC}[21t`,
  "setting asked for (DECRQSS)": `${ESC}P$q${MARK}\r${ST}`,
  "terminfo name (XTGETTCAP)": `${ESC}P+q${MARK}\r${ST}`,
  "iTerm2 conductor": `${ESC}P2000p${MARK}\r${ST}${ESC}]135;:${MARK}\r${ST}`,
  "iTerm2 file and variable": `${ESC}]1337;File=inline=0:${MARK}${BEL}${ESC}]1337;ReportVariable=${MARK}${BEL}`,
  "ZMODEM start": `**\x18B00000000000000\r\n\x8a\x11${MARK}\r`,
  answerback: `\x05${MARK}`,
  "clipboard asked for (OSC 52)": `${ESC}]52;c;?${ST}${ESC}]52;;?${BEL}`,
  "colour asked for": `${ESC}]10;?${ST}${ESC}]11;?${ST}${ESC}]4;1;?${ST}`,
  "colour with a command": `${ESC}]4;1;${MARK}\r;2;?${ST}${ESC}]10;${MARK};?${ST}`,
  "macro defined and called": `${ESC}P1;0;0!z${MARK}\r${ST}${ESC}[1*z`,
  "key redefined": `${ESC}P0;1|17/${MARK}0d${ST}`,
  "position and kind asked for": `${ESC}[6n${ESC}[c${ESC}[>c${ESC}[=c${ESC}[5n${ESC}[?1$p`,
  "screen read back (DECRQCRA, print)": `${MARK}${ESC}[1;1;1;1;9;99*y${ESC}[5i${MARK}\r${ESC}[4i${ESC}[i`,
  "signs of eight bits": `\x9d0;${MARK}\r\x9c\x9b21t\x90$q${MARK}\r\x9c`,
  "paste mode": `${ESC}[?2004h${ESC}[200~${MARK}\r${ESC}[201~`,
  "mouse and focus reports": `${ESC}[?1000h${ESC}[?1003h${ESC}[?1006h${ESC}[?1004h${MARK}\r`,
};

describe("output of a hostile server or file", () => {
  it.each(Object.entries(ATTACKS))("types nothing of its own: %s", async (_, output) => {
    expectHarmless(await session().answers(output));
  });

  it("is answered where programs need it, and the test sees that", async () => {
    const typed = await session().answers(`ab${ESC}[6n${ESC}[c${ESC}[5n`);
    expect(typed.split(ESC)).toEqual(["", "[1;3R", expect.stringMatching(/^\[\?[\d;]+c$/), "[0n"]);
    expect(() => expectHarmless(`${typed}${MARK}`)).toThrow();
    expect(() => expectHarmless("\r")).toThrow();
  });

  it("types nothing of its own in any mixture", async () => {
    // The same numbers in every run.
    let seed = 1;
    const below = (n: number) => {
      seed = (seed * 48_271) % 2_147_483_647;
      return seed % n;
    };
    const parts = [
      ...[ESC, `${ESC}[`, `${ESC}]`, `${ESC}P`, `${ESC}_`, `${ESC}^`, ST, BEL, "\x18", "\x05"],
      ...["\x9b", "\x9d", "\x90", "\x9c", "?", ">", "=", "$", "+", "*", ";", ":", "!", " "],
      ...["0", "1", "4", "7", "10", "52", "133", "1337", "21", "99999999999", "-1"],
      ...["c", "n", "t", "q", "p", "y", "z", "u", "h", "l", "R", "A", "C", "D"],
      ...[MARK, `${MARK}\r`, "\r\n", "file://web/", "\ud800", "🐿️", "\0"],
    ];
    const terminal = session();
    for (let round = 0; round < 300; round++) {
      let output = "";
      for (let n = below(40); n >= 0; n--) output += parts[below(parts.length)];
      expectHarmless(await terminal.answers(output));
    }
  });
});

describe("the clipboard (OSC 52)", () => {
  it("is never written unless the user allowed it for this server", async () => {
    expectHarmless(await session().answers(`${ESC}]52;c;${btoa(MARK)}${BEL}`));
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });

  it("is written where that is allowed, and never read", async () => {
    const terminal = session({ osc52Clipboard: true });
    await terminal.answers(`${ESC}]52;c;${btoa("hello")}${BEL}`);
    expect(clipboard.writeText.mock.calls).toEqual([["hello"]]);
    for (const which of ["c", "p", "s0", "", "cps"])
      expect(await terminal.answers(`${ESC}]52;${which};?${BEL}`)).toBe("");
    expect(clipboard.readText).not.toHaveBeenCalled();
    expect(clipboard.writeText).toHaveBeenCalledTimes(1);
  });

  it("stays as it is when the message is broken or far too long", async () => {
    const terminal = session({ osc52Clipboard: true });
    for (const bad of ["", "c", "c;", "c;%%%", "c;a", `c;${btoa(MARK)}!`, ";;;;"])
      expectHarmless(await terminal.answers(`${ESC}]52;${bad}${BEL}`));
    expectHarmless(await terminal.answers(`${ESC}]52;c;${"QUFB".repeat(300_000)}${BEL}`));
    // xterm.js gives up after ten million signs.
    expectHarmless(await terminal.answers(`${ESC}]52;c;${"QUFB".repeat(2_600_000)}${BEL}`));
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });
});

describe("what a shell reports", () => {
  it("names a folder only if it can be one (OSC 7)", async () => {
    const terminal = session();
    for (const bad of [
      "",
      MARK,
      "file://",
      "file://web",
      "file://web/%",
      "file://web/a%0d%0arm",
      "file://web/%1b]0;x",
      "https://web/srv",
      `file://web/${"a".repeat(5_000)}`,
      `file://web/${"%41".repeat(1_000_000)}`,
    ])
      expectHarmless(await terminal.answers(`${ESC}]7;${bad}${BEL}`));
    expect(terminal.folder).not.toHaveBeenCalled();
    // And the next honest one is still heard.
    expect(await terminal.answers(`${ESC}]7;file://web/srv/it's%20%24(id)${BEL}`)).toBe("");
    expect(terminal.folder.mock.calls).toEqual([["t", "/srv/it's $(id)"]]);
    expect(terminal.put).not.toHaveBeenCalled();
  });

  it("marks commands, and no more than it can keep (OSC 133)", async () => {
    const terminal = session();
    const mark = (text: string) => `${ESC}]133;${text}${BEL}`;
    const broken = ["", ";", "D", "D;1", "C", "A;;;;", "Z", `A;${MARK}`, "D;-1", "x".repeat(1e6)];
    expectHarmless(await terminal.answers(broken.map(mark).join("")));
    expect(terminal.done).not.toHaveBeenCalled();
    const one = `${mark("A")}$ \r\n${mark("C")}${MARK}\r\n${mark(`D;${MARK}`)}`;
    expectHarmless(await terminal.answers(one.repeat(3_000)));
    // A code that is no number is no code.
    expect(terminal.done).toHaveBeenCalledTimes(3_000);
    expect(terminal.done.mock.calls.every(([, d]) => d.exitCode === undefined)).toBe(true);
  });

  it("sets a title, and only a title", async () => {
    const terminal = session();
    for (const title of [MARK, `${MARK}\r\n`, "me@web: ~/a", "x".repeat(1_000_000)])
      for (const kind of [0, 1, 2])
        expectHarmless(await terminal.answers(`${ESC}]${kind};${title}${BEL}${ESC}[21t`));
    expect(terminal.title).toHaveBeenCalled();
    for (const [, title] of terminal.title.mock.calls) expect(title).not.toMatch(/\p{Cc}/u);
  });

  it("opens nothing by itself", async () => {
    const terminal = session();
    for (const url of ["https://a.example", "javascript:alert(1)", "file:///etc/passwd"])
      expectHarmless(await terminal.answers(`${ESC}]8;;${url}${ST}click${ESC}]8;;${ST}\r\n`));
    expect(terminal.open).not.toHaveBeenCalled();
  });
});
