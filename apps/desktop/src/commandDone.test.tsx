import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import type { SessionTabState } from "./components/TerminalTab";
import type { CommandDone } from "./lib/commandDone";
import { MockBackend } from "./test/mockBackend";

const seen = vi.hoisted(() => ({
  done: (_id: string, _done: { ms: number; exitCode?: number }) => {},
  tabs: new Map<string, string>(),
}));
vi.mock("./components/TerminalTab", async (real) => ({
  ...(await real<typeof import("./components/TerminalTab")>()),
  TerminalTab: (p: {
    tab: SessionTabState;
    onCommandDone: (id: string, done: CommandDone) => void;
  }) => {
    seen.done = p.onCommandDone;
    seen.tabs.set(p.tab.title, p.tab.id);
    return null;
  },
}));

const attention = vi.fn(async () => {});
class Backend extends MockBackend {
  askForAttention = attention;
}
const LONG = { ms: 42_000, exitCode: 0 };
const TEXT = "nas: command finished after 42 s";
const ended = (done = LONG) => act(async () => seen.done(seen.tabs.get("nas") ?? "", done));

async function connected() {
  const user = userEvent.setup();
  const backend = new Backend();
  await backend.createVault("Lab", "my-passphrase-123");
  await backend.saveHost({
    label: "nas",
    hostname: "nas.example",
    port: 22,
    username: "me",
    environment: "none",
    tags: [],
    groupId: null,
    credentialId: null,
    notes: null,
  });
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Connect to nas" }));
  await waitFor(() => expect(seen.tabs.has("nas")).toBe(true));
  return user;
}

describe("a long command that ended", () => {
  beforeEach(() => {
    localStorage.clear();
    seen.tabs.clear();
    attention.mockClear();
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
  });
  afterEach(() => vi.restoreAllMocks());

  it("says nothing about the session you are looking at", async () => {
    await connected();
    await ended();
    expect(screen.queryByText(TEXT)).toBeNull();
    expect(attention).not.toHaveBeenCalled();
  });

  it("is told on another page, with a way to the session", async () => {
    const user = await connected();
    await user.click(screen.getByRole("button", { name: /^Hosts/ }));
    await ended({ ms: 3_000, exitCode: 0 });
    expect(screen.queryByText(/nas: command/)).toBeNull();
    await ended();
    await screen.findByText(TEXT);
    expect(attention).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Show" }));
    await ended({ ms: 50_000, exitCode: 0 });
    expect(screen.queryByText("nas: command finished after 50 s")).toBeNull();
  });

  it("marks the window when it is in the background", async () => {
    await connected();
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    await ended();
    await screen.findByText(TEXT);
    expect(attention).toHaveBeenCalledTimes(1);
  });

  it("can be turned off", async () => {
    localStorage.setItem("acorn.settings.v1", JSON.stringify({ tellWhenDone: false }));
    await connected();
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    await ended();
    expect(screen.queryByText(TEXT)).toBeNull();
    expect(attention).not.toHaveBeenCalled();
  });
});
