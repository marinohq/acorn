import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import type { SessionTabState } from "./components/TerminalTab";
import { MockBackend } from "./test/mockBackend";

const seen = vi.hoisted(() => ({
  draws: 0,
  title: (_id: string, _title: string) => {},
  tab: null as null | { id: string },
}));
vi.mock("./components/TerminalTab", async (real) => ({
  ...(await real<typeof import("./components/TerminalTab")>()),
  TerminalTab: (p: { tab: SessionTabState; onTitle: (id: string, title: string) => void }) => {
    seen.draws++;
    seen.title = p.onTitle;
    seen.tab = p.tab;
    return <p data-testid="title">{p.tab.remoteTitle ?? "no title"}</p>;
  },
}));
beforeEach(() => localStorage.clear());

it("draws nothing again when a prompt repeats the title it had", async () => {
  const backend = new MockBackend();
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
  await userEvent.click(await screen.findByRole("button", { name: "Connect to nas" }));
  const shows = (title: string) =>
    waitFor(() => expect(screen.getByTestId("title")).toHaveTextContent(title));
  await shows("no title");
  const say = (title: string) => act(async () => seen.title(seen.tab?.id ?? "", title));
  await say("me@nas: ~");
  await shows("me@nas: ~");
  // Until the marks of a new session have settled.
  await act(() => new Promise((r) => setTimeout(r, 1500)));
  const before = seen.draws;
  await say("me@nas: ~");
  await act(() => new Promise((r) => setTimeout(r, 200)));
  expect(seen.draws).toBe(before);
  await say("me@nas: /etc");
  await shows("me@nas: /etc");
});
