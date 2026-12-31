import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";
import type { ConnectResult } from "./types";

beforeEach(() => localStorage.clear());

async function leaveWhileConnecting() {
  const backend = new MockBackend();
  await backend.createVault("Lab", "my-passphrase-123");
  await backend.saveHost({
    label: "alpha",
    hostname: "alpha.lan",
    port: 22,
    username: "root",
    groupId: null,
    tags: [],
    environment: "none",
    credentialId: null,
    notes: null,
  });
  let finish: (r: ConnectResult) => void = () => {};
  backend.connectHost = vi.fn(() => new Promise<ConnectResult>((r) => (finish = r)));
  const user = userEvent.setup();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Hosts" }));
  await user.click(await screen.findByRole("button", { name: "Connect to alpha" }));
  await user.click(screen.getByRole("button", { name: "Snippets" }));
  await screen.findByRole("heading", { name: "Snippets" });
  return (r: ConnectResult) => act(async () => finish(r));
}

it("stays on the page you went to when the connection is ready", async () => {
  const finish = await leaveWhileConnecting();
  await finish({ status: "connected", sessionId: "s1", hostFingerprint: "SHA256:x" });
  expect(await screen.findByText("Connected to alpha")).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Snippets" })).toBeVisible();
});

it("says so when it fails while you are elsewhere", async () => {
  const finish = await leaveWhileConnecting();
  await finish({ status: "error", message: "timed out" });
  expect(await screen.findByText(/Couldn't connect to alpha: timed out/)).toBeInTheDocument();
});
