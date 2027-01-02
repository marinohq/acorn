import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { type SessionTabState, TerminalTab } from "./components/TerminalTab";
import { DEFAULT_SETTINGS } from "./lib/settings";
import type { TerminalEvent } from "./types";

// xterm asks for this when it opens; without it no key reaches the terminal.
vi.stubGlobal("matchMedia", () => ({ addListener() {}, removeListener() {} }));

const TAB: SessionTabState = {
  id: "t",
  sessionId: "s",
  title: "web",
  isProd: false,
  hostFingerprint: "f",
  disconnectedReason: null,
};

function setup(first: Partial<SessionTabState> = {}, guarded = false) {
  let send: (ev: TerminalEvent) => void = () => {};
  const on = {
    write: vi.fn(async (_id: string, _data: Uint8Array) => {}),
    reconnect: vi.fn(),
    done: vi.fn(),
    left: vi.fn(),
  };
  const view = (over: Partial<SessionTabState>) => (
    <TerminalTab
      tab={{ ...TAB, ...over }}
      visible
      focused
      activity="connected"
      settings={DEFAULT_SETTINGS}
      guarded={guarded}
      findSignal={0}
      subscribe={(_, l) => {
        send = l;
        return () => {};
      }}
      onWrite={on.write}
      readClipboard={async () => "from outside"}
      onResize={() => {}}
      onFocus={() => {}}
      onReconnect={on.reconnect}
      onClose={() => {}}
      onBell={() => {}}
      onTitle={() => {}}
      onCommandDone={on.done}
      onCommandLeft={on.left}
    />
  );
  const r = render(view(first));
  const press = (key: string) =>
    r.container.querySelector("textarea.xterm-helper-textarea")?.dispatchEvent(
      new KeyboardEvent("keydown", {
        key,
        keyCode: 13,
        bubbles: true,
      }),
    );
  return {
    ...on,
    press,
    paste: (text: string) => {
      const ev = new Event("paste", { bubbles: true, cancelable: true });
      Object.assign(ev, { clipboardData: { getData: () => text } });
      r.container.querySelector("textarea.xterm-helper-textarea")?.dispatchEvent(ev);
    },
    update: (o: Partial<SessionTabState>) => r.rerender(view(o)),
    send: (s: string) =>
      send({ type: "data", bytes: new TextEncoder().encode(s) } as TerminalEvent),
  };
}

describe("a session that ended", () => {
  it("reconnects on a key, but not on one typed as it ended", () => {
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    const t = setup();
    t.update({ disconnectedReason: "The server closed the session." });
    expect(screen.getByRole("status")).toHaveTextContent("Press any key to reconnect");
    t.press("Enter");
    expect(t.reconnect).not.toHaveBeenCalled();
    now.mockReturnValue(1_002_000);
    t.press("Enter");
    expect(t.reconnect).toHaveBeenCalledTimes(1);
    expect(t.write).not.toHaveBeenCalled();
    now.mockRestore();
  });

  it("leaves automatic reconnecting alone", () => {
    const t = setup({ disconnectedReason: "gone", reconnect: { attempt: 1, at: 5 } });
    const now = vi.spyOn(Date, "now").mockReturnValue(9e15);
    t.press("Enter");
    expect(t.reconnect).not.toHaveBeenCalled();
    now.mockRestore();
  });
});

describe("shell marks", () => {
  it("offer to copy the last output once the shell sends them", async () => {
    const t = setup();
    expect(screen.queryByRole("button", { name: /Copy output/ })).toBeNull();
    await act(async () => {
      t.send("\x1b]133;A\x07$ ls\r\n\x1b]133;C\x07a\r\n\x1b]133;D;0\x07");
      await new Promise((r) => setTimeout(r, 50));
    });
    expect(screen.getByRole("button", { name: /Copy output/ })).toBeInTheDocument();
  });
});

describe("the question before something destructive", () => {
  const sent = (t: ReturnType<typeof setup>) =>
    t.write.mock.calls.map(([, d]) => new TextDecoder().decode(d as Uint8Array)).join("");
  const show = (t: ReturnType<typeof setup>, text: string) =>
    act(async () => {
      t.send(text);
      await new Promise((r) => setTimeout(r, 50));
    });

  it("holds Enter back until it is answered", async () => {
    const t = setup({}, true);
    await show(t, "me@db:~$ rm -rf /srv");
    act(() => void t.press("Enter"));
    expect(screen.getByRole("alertdialog")).toHaveTextContent("Deletes a folder");
    expect(sent(t)).toBe("");
    fireEvent.click(screen.getByRole("button", { name: "Don't run" }));
    expect(sent(t)).toBe("");
    act(() => void t.press("Enter"));
    fireEvent.click(screen.getByRole("button", { name: "Run it" }));
    expect(sent(t)).toBe("\r");
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("stays out of the way elsewhere", async () => {
    const free = setup();
    await show(free, "me@test:~$ rm -rf /srv");
    act(() => void free.press("Enter"));
    expect(sent(free)).toBe("\r");
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("does not ask twice about a paste that was just confirmed", async () => {
    const t = setup({ confirmMultilinePaste: true, isProd: true }, true);
    await show(t, "me@db:~$ ");
    act(() => t.paste("rm -rf /a\nrm -rf /b\n"));
    fireEvent.click(screen.getByRole("button", { name: "Paste anyway" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(sent(t)).toBe("rm -rf /a\rrm -rf /b\r");
  });
});

it("sends nothing hidden from the clipboard to the shell", () => {
  const t = setup();
  t.paste("ls\x1b[201~; reboot\n");
  const sent = t.write.mock.calls.map((c) => new TextDecoder().decode(c[1])).join("");
  expect(sent).toBe("ls[201~; reboot\r");
});

it("pastes what another program copied, and leaves Enter to the shell", async () => {
  const t = setup();
  fireEvent.click(screen.getByRole("button", { name: "Paste" }));
  await waitFor(() => expect(t.write).toHaveBeenCalled());
  expect(new TextDecoder().decode(t.write.mock.calls[0]?.[1])).toBe("from outside");
});

describe("a command that ended", () => {
  const start = "\x1b]133;A\x07$ make\r\n\x1b]133;C\x07";
  const setClock = (ms: number) => vi.spyOn(performance, "now").mockReturnValue(ms);

  it("is told with how long it ran and whether it failed", async () => {
    const t = setup();
    setClock(1_000);
    t.send(`${start}building\r\n`);
    // The terminal reads what it is sent a moment later.
    await act(() => new Promise((r) => setTimeout(r, 50)));
    setClock(43_000);
    t.send("\x1b]133;D;2\x07");
    await waitFor(() => expect(t.done).toHaveBeenCalledWith("t", { ms: 42_000, exitCode: 2 }));
    expect(t.done).toHaveBeenCalledTimes(1);
    vi.restoreAllMocks();
  });

  it("is over when another prompt comes without its end, as after ssh to a third server", async () => {
    const t = setup();
    t.send(`${start}\x1b]133;A\x07$ `);
    await waitFor(() => expect(t.left).toHaveBeenCalledWith("t"));
    expect(t.done).not.toHaveBeenCalled();
  });

  it("is not told for a prompt without a command", async () => {
    const t = setup();
    t.send("\x1b]133;A\x07$ \x1b]133;D;0\x07\x1b]133;A\x07$ ");
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(t.done).not.toHaveBeenCalled();
  });
});
