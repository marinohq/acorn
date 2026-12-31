// Saving over an item that a sync or another program changed since the form was opened.
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { DemoBackendClient, nextRevision, put } from "./api/demoClient";
import { MockBackend } from "./test/mockBackend";
import type { HostInput, SnippetInput, SnippetSummary } from "./types";

class Backend extends MockBackend {
  inputs: Array<HostInput | SnippetInput> = [];
  snippets: SnippetSummary[] = [
    {
      id: "s1",
      revision: 3,
      label: "Disk",
      command: "df -h",
      description: null,
      tags: [],
      autoExecute: false,
      placeholders: [],
    },
  ];
  override async saveHost(input: HostInput) {
    this.inputs.push(input);
    return super.saveHost(input);
  }
  async listSnippets() {
    return this.snippets;
  }
  async saveSnippet(input: SnippetInput) {
    this.inputs.push(input);
    const saved = {
      ...input,
      id: input.id ?? "s2",
      revision: nextRevision(this.snippets, input),
      placeholders: [],
    };
    this.snippets = put(this.snippets, saved);
    return saved;
  }
  /** What a sync does. */
  changeHost(notes: string) {
    this.hosts = this.hosts.map((h) => ({ ...h, notes, revision: h.revision + 1 }));
  }
}

beforeEach(() => {
  localStorage.clear();
  // Newer browsers answer with a promise, which an effect must not return.
  Element.prototype.scrollIntoView = (() => Promise.resolve()) as unknown as () => void;
});

async function start() {
  const backend = new Backend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  const user = userEvent.setup();
  render(<App client={backend} />);
  await screen.findByRole("button", { name: "Connect to prod-web" });
  return { backend, user };
}

it("a host form is never saved over a newer version, and can load it", async () => {
  const { backend, user } = await start();
  await user.click(screen.getByRole("button", { name: "Edit prod-web" }));
  const notes = await screen.findByLabelText("Notes");
  await user.clear(notes);
  await user.type(notes, "mine");
  backend.changeHost("theirs");
  await user.click(screen.getByRole("button", { name: "Save host" }));

  expect(await screen.findByRole("alert")).toHaveTextContent("Nothing was saved");
  expect(backend.hosts[0]?.notes).toBe("theirs");
  expect(screen.getByLabelText("Notes")).toHaveValue("mine");
  // The list is new by now. The form still belongs to the version it was opened with.
  await user.click(await screen.findByRole("button", { name: "Load the newer version" }));
  expect(await screen.findByLabelText("Notes")).toHaveValue("theirs");
  expect(screen.queryByRole("alert")).toBeNull();

  await user.type(screen.getByLabelText("Notes"), ", and mine");
  await user.click(screen.getByRole("button", { name: "Save host" }));
  await waitFor(() => expect(backend.hosts[0]?.notes).toBe("theirs, and mine"));
});

it("trying again without loading is refused again", async () => {
  const { backend, user } = await start();
  await user.click(screen.getByRole("button", { name: "Edit prod-web" }));
  await user.type(await screen.findByLabelText("Notes"), "mine");
  backend.changeHost("theirs");
  await user.click(screen.getByRole("button", { name: "Save host" }));
  await screen.findByRole("button", { name: "Load the newer version" });
  await user.click(screen.getByRole("button", { name: "Save host" }));
  await waitFor(() => expect(backend.inputs).toHaveLength(2));
  expect(backend.inputs.map((i) => i.revision)).toEqual([1, 1]);
  expect(await screen.findByRole("alert")).toHaveTextContent("Nothing was saved");
  expect(backend.hosts[0]?.notes).toBe("theirs");
});

it("a host deleted meanwhile keeps the form, with nothing to load", async () => {
  const { backend, user } = await start();
  await user.click(screen.getByRole("button", { name: "Edit prod-web" }));
  await user.type(await screen.findByLabelText("Notes"), "mine");
  backend.hosts = [];
  await user.click(screen.getByRole("button", { name: "Save host" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("deleted in the meantime");
  expect(screen.getByLabelText("Notes")).toHaveValue("mine");
  expect(screen.queryByRole("button", { name: "Load the newer version" })).toBeNull();
});

it("a new host is saved without a revision, and can be edited right away", async () => {
  const { backend, user } = await start();
  await user.click(screen.getByRole("button", { name: "Add a server" }));
  await user.type(await screen.findByLabelText("Hostname"), "db.lan");
  await user.click(screen.getByRole("button", { name: "Save host" }));
  await user.click(await screen.findByRole("button", { name: "Edit db.lan" }));
  expect(backend.inputs[0]?.revision).toBeUndefined();
  await user.type(await screen.findByLabelText("Notes"), "new");
  await user.click(screen.getByRole("button", { name: "Save host" }));
  await waitFor(() => expect(backend.inputs[1]?.revision).toBe(1));
  await waitFor(() => expect(screen.queryByLabelText("Notes")).toBeNull());
});

it("a snippet form does the same", async () => {
  const { backend, user } = await start();
  await user.click(screen.getByRole("button", { name: "Snippets" }));
  await user.click(await screen.findByRole("button", { name: /^Edit/ }));
  const form = await screen.findByRole("dialog", { name: "Edit snippet" });
  await user.type(within(form).getByLabelText("Snippet command"), " /srv");
  backend.snippets = backend.snippets.map((s) => ({ ...s, command: "df -i", revision: 4 }));
  await user.click(within(form).getByRole("button", { name: "Save snippet" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Nothing was saved");
  expect(within(form).getByLabelText("Snippet command")).toHaveValue("df -h /srv");
  await user.click(await screen.findByRole("button", { name: "Load the newer version" }));
  expect(await screen.findByLabelText("Snippet command")).toHaveValue("df -i");
  await user.click(screen.getByRole("button", { name: "Save snippet" }));
  await waitFor(() => expect(backend.snippets[0]?.revision).toBe(5));
  expect(backend.inputs.map((i) => i.revision)).toEqual([3, 4]);
});

it("the demo refuses like the real backend", async () => {
  const demo = new DemoBackendClient();
  const [host] = await demo.listHosts();
  const [snippet] = await demo.listSnippets();
  if (!host || !snippet) throw new Error("the demo has hosts and snippets");
  expect((await demo.saveHost(host)).revision).toBe(host.revision + 1);
  await expect(demo.saveHost(host)).rejects.toThrow("changed in the meantime");
  await expect(demo.saveHost({ ...host, revision: undefined })).rejects.toThrow("changed");
  await demo.saveSnippet(snippet);
  await expect(demo.saveSnippet(snippet)).rejects.toThrow("changed in the meantime");
  expect((await demo.listSnippets()).filter((s) => s.id === snippet.id)).toHaveLength(1);
  await demo.deleteHost(host.id);
  await expect(demo.saveHost(host)).rejects.toThrow("deleted in the meantime");
});
