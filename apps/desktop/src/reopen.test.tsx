import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

beforeEach(() => localStorage.clear());

it("brings back the tab that was closed last", async () => {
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
  const connect = vi.spyOn(backend, "connectHost");
  const user = userEvent.setup();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Hosts" }));
  await user.click(await screen.findByRole("button", { name: "Connect to alpha" }));
  await waitFor(() => expect(document.querySelector(".xterm, .terminal-host")).not.toBeNull());
  await user.keyboard("{Control>}{Shift>}w{/Shift}{/Control}");
  await waitFor(() => expect(document.querySelector(".terminal-host")).toBeNull());
  await user.keyboard("{Control>}{Shift>}p{/Shift}{/Control}");
  await user.click(await screen.findByText("Reopen alpha"));
  await waitFor(() => expect(connect).toHaveBeenCalledTimes(2));
});
