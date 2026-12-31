import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { FilePane } from "./components/FilePane";
import { ToolsPanel } from "./components/ToolsPanel";
import { MockBackend } from "./test/mockBackend";
import type { Extension } from "./types";

const entry = (name: string, dir = false) => ({
  name,
  path: `/srv/${name}`,
  is_dir: dir,
  kind: dir ? "directory" : "file",
  size: 10,
});

it("finds a file by its name, from the field or by typing on a row", async () => {
  const user = userEvent.setup();
  const list = vi.fn(async (path: string | null) => ({
    path: path ?? "/srv",
    parent: "/",
    entries: [
      entry("logs", true),
      entry("nginx.conf"),
      entry("notes.md"),
      entry("docker-compose.yml"),
    ],
  }));
  const onCopy = vi.fn();
  render(
    <FilePane
      side="remote"
      name="Server"
      title="web"
      verb="Download"
      list={list as never}
      refresh={0}
      onListing={() => {}}
      onCopy={onCopy}
      onDropFromOther={() => {}}
      onDragEntries={() => {}}
    />,
  );
  await user.click(await screen.findByRole("checkbox", { name: "Select notes.md" }));
  screen.getByRole("button", { name: "nginx.conf" }).focus();
  await user.keyboard("dcy");
  const field = screen.getByRole("searchbox", { name: "Find in the remote folder" });
  expect(field).toHaveValue("dcy");
  expect(screen.getAllByRole("checkbox")).toHaveLength(1);
  // What was ticked before still counts.
  expect(screen.getByRole("button", { name: "Download 1" })).toBeEnabled();
  await user.clear(field);
  await user.type(field, "log{Enter}");
  await waitFor(() => expect(list).toHaveBeenLastCalledWith("/srv/logs"));
  // Another folder begins without a search.
  await waitFor(() => expect(field).toHaveValue(""));
});

it("narrows a long list of server tools and acts on the right row", async () => {
  const user = userEvent.setup();
  const client = new MockBackend();
  const rows = Array.from({ length: 12 }, (_, i) => [`app-${i}`, i === 7 ? "exited" : "up"]);
  const extensionCommand = vi.fn(async (_: string, v: Record<string, string>) => `x ${v.name}`);
  Object.assign(client, {
    runExtension: async () => ({ rows, text: "", error: null }),
    extensionCommand,
  });
  const ext: Extension = {
    id: "docker",
    name: "Docker",
    views: [
      {
        title: "Containers",
        command: "docker ps",
        columns: ["name", "state"],
        actions: [{ title: "Logs", command: "docker logs {name}", run: "terminal" }],
      },
    ],
  } as never;
  const onType = vi.fn();
  render(
    <ToolsPanel
      client={client}
      extensions={[ext]}
      session={{ sessionId: "s", title: "web", protected: false }}
      selected={null}
      onSelect={() => {}}
      onType={onType}
      onAddExtensions={() => {}}
      onClose={() => {}}
      notify={() => {}}
    />,
  );
  await user.type(await screen.findByRole("searchbox", { name: "Search Containers" }), "exited");
  const row = screen.getByRole("listitem");
  await user.click(within(row).getByRole("button", { name: /app-7/ }));
  await user.click(within(row).getByRole("button", { name: "Logs" }));
  await waitFor(() => expect(onType).toHaveBeenCalledWith("x app-7"));
});

it("shows the details of a host that was found, not of one that was filtered out", async () => {
  const user = userEvent.setup();
  const client = new MockBackend();
  await client.createVault("Personal", "master-password");
  for (const label of ["alpha", "core-switch"])
    await client.saveHost({
      label,
      hostname: `${label}.lan`,
      port: 22,
      username: null,
      groupId: null,
      tags: [],
      environment: "none",
      credentialId: null,
      notes: null,
    });
  render(<App client={client} />);
  expect(await screen.findByRole("region", { name: "Details of alpha" })).toBeInTheDocument();
  await user.type(screen.getByPlaceholderText(/^Search hosts/), "swich"); // typos:ignore
  expect(screen.getByRole("region", { name: "Details of core-switch" })).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Reset filters" }));
  expect(screen.getByRole("region", { name: "Details of alpha" })).toBeInTheDocument();
});
