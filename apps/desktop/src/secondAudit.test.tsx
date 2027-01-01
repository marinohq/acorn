import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { sshOption } from "./lib/tunnel";
import { MockBackend } from "./test/mockBackend";

beforeEach(() => localStorage.clear());

const host = (label: string) => ({
  label,
  hostname: `${label}.example.com`,
  port: 22,
  username: "me",
  groupId: null,
  environment: "dev" as const,
  tags: [],
  credentialId: null,
  notes: null,
});

async function withNas() {
  const backend = new MockBackend();
  await backend.createVault("Lab", "my-passphrase-123");
  await backend.saveHost(host("nas"));
  return backend;
}

it("doesn't take a vault it couldn't read for an empty one", async () => {
  const backend = await withNas();
  const list = backend.listHosts.bind(backend);
  backend.listHosts = () => Promise.reject(new Error("the database is locked"));
  render(<App client={backend} />);
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("Couldn't read your hosts");
  expect(alert).toHaveTextContent("the database is locked");
  expect(screen.queryByText("Connect to your first server")).toBeNull();
  expect(screen.queryByText("Your servers will be listed here.")).toBeNull();
  backend.listHosts = list;
  await userEvent.click(within(alert).getByRole("button", { name: "Try again" }));
  expect((await screen.findAllByText("nas")).length).toBeGreaterThan(0);
});

it("says so when snippets or tunnels can't be read", async () => {
  const no = () => Promise.reject(new Error("no luck"));
  const backend = Object.assign(await withNas(), {
    listSnippets: no,
    listTunnels: no,
    saveTunnel: no,
  });
  const user = userEvent.setup();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Snippets" }));
  expect(await screen.findByText("Couldn't read your snippets")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Port forwarding" }));
  expect(await screen.findByText("Couldn't read your tunnels")).toBeInTheDocument();
});

it("opens a setting where it is, with the keyboard on it", async () => {
  const user = userEvent.setup();
  render(<App client={await withNas()} />);
  await screen.findAllByText("nas");
  await user.keyboard("{Control>}{Shift>}p{/Shift}{/Control}");
  await user.type(await screen.findByRole("combobox"), "pictures in the");
  await user.keyboard("{Enter}");
  await waitFor(() =>
    expect(screen.getByRole("switch", { name: /Pictures in the terminal/ })).toHaveFocus(),
  );
});

it("goes to a setting again after another tab was looked at", async () => {
  const user = userEvent.setup();
  render(<App client={await withNas()} />);
  await screen.findAllByText("nas");
  const go = async () => {
    await user.keyboard("{Control>}{Shift>}p{/Shift}{/Control}");
    const palette = await screen.findByRole("dialog");
    await user.type(within(palette).getByRole("combobox"), "pictures in the");
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(screen.getByRole("switch", { name: /Pictures in the terminal/ })).toHaveFocus(),
    );
  };
  await go();
  await user.click(screen.getByRole("tab", { name: "Interface" }));
  expect(screen.queryByRole("switch", { name: /Pictures in the terminal/ })).toBeNull();
  await go();
});

it("edits a server by name from the palette", async () => {
  const user = userEvent.setup();
  render(<App client={await withNas()} />);
  await screen.findAllByText("nas");
  await user.keyboard("{Control>}{Shift>}p{/Shift}{/Control}");
  await user.type(await screen.findByRole("combobox"), "edit nas");
  expect(screen.getByRole("option", { name: /Files on|Edit nas/ })).toBeInTheDocument();
  await user.keyboard("{Enter}");
  expect(await screen.findByRole("dialog", { name: "Edit host" })).toBeInTheDocument();
});

it("comes back to the snippet that a terminal was opened for, and doesn't run it", async () => {
  const snippet = { id: "s1", label: "Disk space", command: "df -h", description: null };
  const backend = Object.assign(await withNas(), {
    listSnippets: async () => [
      { ...snippet, tags: [], placeholders: [], autoExecute: false, revision: 1 },
    ],
  });
  const write = vi.spyOn(backend, "terminalWrite");
  const user = userEvent.setup();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Snippets" }));
  await user.click(await screen.findByRole("button", { name: "Open a terminal to run this" }));
  await user.click((await screen.findAllByText("nas"))[0] as HTMLElement);
  await user.click(await screen.findByRole("button", { name: "Connect" }));
  expect(await screen.findByRole("button", { name: /Run in nas/ })).toBeInTheDocument();
  expect(write).not.toHaveBeenCalled();
});

it("writes a tunnel the way ssh takes it", () => {
  const local = { mode: "local" as const, bind: "127.0.0.1:5432", target: "10.24.1.8:5432" };
  expect(sshOption(local)).toBe("-L 127.0.0.1:5432:10.24.1.8:5432");
  expect(sshOption({ ...local, bind: "::1:80", target: "db:5432" })).toBe("-L [::1]:80:db:5432");
  expect(sshOption({ mode: "dynamic", bind: "127.0.0.1:1080", target: null })).toBe(
    "-D 127.0.0.1:1080",
  );
});
