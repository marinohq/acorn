// Pictures pasted into a terminal, and files dropped on it.
import { fireEvent, render, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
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

function setup(over: Partial<SessionTabState> = {}, copied?: Uint8Array<ArrayBuffer>) {
  let send: (ev: TerminalEvent) => void = () => {};
  const written: string[] = [];
  const put = vi.fn(
    async (_tab: SessionTabState, folder: string, name: string, _b: Uint8Array) =>
      `${folder}/${name}`,
  );
  const notify = vi.fn();
  const r = render(
    <TerminalTab
      tab={{ ...TAB, ...over }}
      visible
      focused
      activity="connected"
      settings={DEFAULT_SETTINGS}
      guarded={false}
      findSignal={0}
      subscribe={(_, l) => {
        send = l;
        return () => {};
      }}
      onWrite={async (_id, data) => void written.push(new TextDecoder().decode(data))}
      readClipboard={async () => ""}
      onResize={() => {}}
      onFocus={() => {}}
      onReconnect={() => {}}
      onClose={() => {}}
      onBell={() => {}}
      onTitle={() => {}}
      onPutFile={put}
      readPicture={async () => copied ?? null}
      onNotify={notify}
    />,
  );
  const host = r.container.querySelector(".terminal-host") as HTMLElement;
  return {
    put,
    notify,
    host,
    typed: () => written.join(""),
    data: (s: string) =>
      send({ type: "data", bytes: new TextEncoder().encode(s) } as TerminalEvent),
    paste: (text: string, files: File[]) => {
      const ev = new Event("paste", { bubbles: true, cancelable: true });
      Object.assign(ev, { clipboardData: { getData: () => text, files } });
      r.container.querySelector("textarea.xterm-helper-textarea")?.dispatchEvent(ev);
      return ev;
    },
    drop: (files: File[]) => fireEvent.drop(host, { dataTransfer: { types: ["Files"], files } }),
  };
}

const picture = new File(["x"], "image.png", { type: "image/png" });

it("sends a pasted picture and types its path, without Enter", async () => {
  const t = setup();
  expect(t.paste("", [picture]).defaultPrevented).toBe(true);
  await waitFor(() => expect(t.typed()).toMatch(/^\/tmp\/pasted-\d{8}-\d{6}\.png $/));
});

it("asks for the picture where the paste is silent about it", async () => {
  const t = setup({}, new Uint8Array([1, 2]));
  // The middle button pastes the selection, and an empty one is nothing.
  fireEvent(t.host, new MouseEvent("pointerdown", { button: 1, bubbles: true }));
  t.paste("", []);
  await new Promise((r) => setTimeout(r, 20));
  expect(t.put).not.toHaveBeenCalled();

  const now = vi.spyOn(performance, "now").mockReturnValue(performance.now() + 5000);
  t.paste("", []);
  now.mockRestore();
  await waitFor(() => expect(t.typed()).toMatch(/^\/tmp\/pasted-.*png $/));
});

it("pastes nothing when nothing was copied", async () => {
  const t = setup();
  t.paste("", []);
  await new Promise((r) => setTimeout(r, 20));
  expect(t.put).not.toHaveBeenCalled();
  expect(t.notify).not.toHaveBeenCalled();
});

it("pastes the text when there is a picture of it as well", async () => {
  const t = setup();
  t.paste("a table", [picture]);
  await waitFor(() => expect(t.typed()).toBe("a table"));
  expect(t.put).not.toHaveBeenCalled();
});

it("puts dropped files where the shell is", async () => {
  const t = setup();
  t.data("\x1b]7;file://web/srv/app\x1b\\");
  await new Promise((r) => setTimeout(r, 20));
  // Not taking the drop would open the file in place of the app.
  expect(t.drop([new File(["x"], "a.txt"), new File(["y"], "b.txt")])).toBe(false);
  await waitFor(() => expect(t.typed()).toBe("/srv/app/a.txt /srv/app/b.txt "));
});

it("shows where a drop lands, and says why it failed", async () => {
  const t = setup();
  fireEvent.dragOver(t.host, { dataTransfer: { types: ["Files"] } });
  expect(t.host).toHaveClass("is-drop-target");
  t.put.mockRejectedValue(new Error("the disk is full"));
  t.drop([new File(["x"], "a.txt")]);
  expect(t.host).not.toHaveClass("is-drop-target");
  await waitFor(() => expect(t.notify).toHaveBeenCalledWith("the disk is full", "error"));
  expect(t.typed()).toBe("");
});

it("sends nothing into a session that ended", async () => {
  const t = setup({ disconnectedReason: "The server closed the session." });
  t.drop([new File(["x"], "a.txt")]);
  t.paste("", [picture]);
  await new Promise((r) => setTimeout(r, 20));
  expect(t.put).not.toHaveBeenCalled();
});
