import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { loadUiPrefs } from "./lib/settings";
import { MockBackend } from "./test/mockBackend";

beforeEach(() => localStorage.clear());

async function open(chooseAgent: (path: string) => Promise<void>) {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  const agentsFound = async () => [
    { name: "Bitwarden", path: "/home/me/.bitwarden-ssh-agent.sock" },
  ];
  const user = userEvent.setup();
  render(<App client={Object.assign(backend, { chooseAgent, agentsFound })} />);
  await user.click(await screen.findByRole("button", { name: "Vault & sync" }));
  const panel = await screen.findByRole("region", { name: "Agent for signing in" });
  await user.click(within(panel).getByRole("combobox", { name: "SSH agent" }));
  return { user, panel };
}

it("signs in with the agent of a password manager, also after a restart", async () => {
  const chooseAgent = vi.fn(async () => {});
  const { user } = await open(chooseAgent);
  expect(chooseAgent).toHaveBeenCalledWith("");
  await user.click(await screen.findByRole("option", { name: /Bitwarden/ }));
  await waitFor(() => expect(loadUiPrefs().agentSocket).toBe("/home/me/.bitwarden-ssh-agent.sock"));
  expect(chooseAgent).toHaveBeenLastCalledWith("/home/me/.bitwarden-ssh-agent.sock");
});

it("says why a path can't be used, and doesn't remember it", async () => {
  const { user, panel } = await open(async (path) => {
    if (path === "agent.sock") throw new Error("Enter the full path");
  });
  await user.click(await screen.findByRole("option", { name: "Another socket" }));
  await user.type(within(panel).getByLabelText("Path of the socket"), "agent.sock{Enter}");
  expect(await within(panel).findByRole("alert")).toHaveTextContent("Enter the full path");
  expect(loadUiPrefs().agentSocket).toBe("");
});
