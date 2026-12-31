import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { BUNDLED_EXTENSIONS, isExtension } from "./lib/extensions";
import { loadUiPrefs, UI_PREFS_STORAGE_KEY } from "./lib/settings";
import { MockBackend } from "./test/mockBackend";
import type { Environment, Extension, ExtensionOutput } from "./types";

class ToolsBackend extends MockBackend {
  ran: string[] = [];
  typed: string[] = [];
  answer: ExtensionOutput = {
    rows: [["web", "Up 2 days", "nginx"]],
    text: "",
    error: null,
  };
  async readExtension(text: string): Promise<Extension> {
    return JSON.parse(text);
  }
  async extensionCommand(command: string, values: Record<string, string>) {
    return command.replace("{{name}}", `'${values.name}'`);
  }
  async runExtension(_id: string, command: string, values: Record<string, string>) {
    this.ran.push(await this.extensionCommand(command, values));
    return this.answer;
  }
  async terminalWrite(_id: string, data: Uint8Array): Promise<void> {
    this.typed.push(new TextDecoder().decode(data));
  }
}

async function start(environment: Environment, added: string[] = ["docker"]) {
  const backend = new ToolsBackend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  const host = backend.hosts[0];
  if (host) host.environment = environment;
  localStorage.setItem(
    UI_PREFS_STORAGE_KEY,
    JSON.stringify({ extensions: BUNDLED_EXTENSIONS.filter((e) => added.includes(e.id)) }),
  );
  const user = userEvent.setup();
  const view = render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
  await user.click(await screen.findByRole("button", { name: "Server tools" }));
  const panel = within(await screen.findByRole("complementary", { name: /Server tools for/ }));
  return { backend, user, panel, ...view };
}

beforeEach(() => localStorage.clear());

describe("Extensions", () => {
  it("shows every command before adding one, and remembers it", async () => {
    const backend = new ToolsBackend();
    await backend.createVault("Work", "supersecretpass");
    const user = userEvent.setup();
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Extensions" }));
    await user.click(await screen.findByRole("button", { name: "Add Docker" }));
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getByText("docker stop {{name}}")).toBeInTheDocument();
    expect(loadUiPrefs().extensions).toEqual([]);
    await user.click(dialog.getByRole("button", { name: "Add Docker" }));
    await screen.findByRole("button", { name: "Remove Docker" });
    expect(loadUiPrefs().extensions.map((e) => e.id)).toEqual(["docker"]);
  });

  it("puts interactive commands on the prompt without running them", async () => {
    const { backend, user, panel, container } = await start("none");
    await user.click(await panel.findByRole("button", { name: /^web/ }));
    expect((await axe.run(container)).violations).toEqual([]);
    await user.click(panel.getByRole("button", { name: "Open shell" }));
    await waitFor(() => expect(backend.typed).toContain("docker exec -it 'web' sh"));
    expect(backend.typed.join("")).not.toMatch(/[\r\n]/);
    expect(panel.getByRole("status")).toHaveTextContent("Press Enter");
  });

  it("asks with the exact command before changing the server", async () => {
    const { backend, user, panel } = await start("none");
    await user.click(await panel.findByRole("button", { name: /^web/ }));
    await user.click(panel.getByRole("button", { name: "Restart" }));
    const ask = within(await screen.findByRole("alertdialog"));
    expect(ask.getByText("docker restart 'web'")).toBeInTheDocument();
    expect(backend.ran).not.toContain("docker restart 'web'");
    await user.click(ask.getByRole("button", { name: "Restart" }));
    await waitFor(() => expect(backend.ran).toContain("docker restart 'web'"));
  });

  it("asks on a production host even when the extension doesn't say so", async () => {
    const { backend, user, panel, unmount } = await start("prod", []);
    await panel.findByText(/Add an extension/);
    unmount();
    localStorage.clear();
    const quiet: Extension = {
      format: "acorn-extension/1",
      id: "quiet",
      name: "Quiet",
      author: "x",
      description: "x",
      views: [{ title: "All", command: "ls", columns: ["name"], actions: [] }],
      actions: [{ title: "Clean up", command: "rm -rf /tmp/cache" }],
    };
    localStorage.setItem(UI_PREFS_STORAGE_KEY, JSON.stringify({ extensions: [quiet] }));
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    await user.click(await screen.findByRole("button", { name: "Server tools" }));
    await user.click(await screen.findByRole("button", { name: "Clean up" }));
    await screen.findByRole("alertdialog");
    expect(backend.ran).not.toContain("rm -rf /tmp/cache");
  });

  it("shows what the server said when a list fails", async () => {
    const { backend, user, panel } = await start("none");
    backend.answer = { rows: [], text: "", error: "sh: docker: command not found" };
    await user.click(panel.getByRole("button", { name: "Refresh" }));
    expect(await panel.findByRole("alert")).toHaveTextContent("command not found");
    expect(panel.queryByText(/Nothing to show/)).toBeNull();
  });

  const scaler: Extension = {
    format: "acorn-extension/1",
    id: "scaler",
    name: "Scaler",
    author: "x",
    description: "x",
    views: [
      {
        title: "Apps",
        command: "apps",
        columns: ["name", "state", "used"],
        refresh: 5,
        status: { column: "state", good: ["Up"], bad: ["Exited"] },
        meter: "used",
        actions: [
          {
            title: "Scale",
            command: "scale {{name}} {{count}}",
            confirm: true,
            inputs: [{ name: "count", label: "How many", default: "2" }],
          },
        ],
      },
    ],
  };
  async function scaled() {
    const first = await start("none", []);
    first.unmount();
    localStorage.setItem(UI_PREFS_STORAGE_KEY, JSON.stringify({ extensions: [scaler] }));
    const { backend, user } = first;
    backend.answer = { rows: [["web", "exited (1)", "93%"]], text: "", error: null };
    backend.extensionCommand = async (c, v) => c.replace(/{{(\w+)}}/g, (_, k) => `'${v[k]}'`);
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    await user.click(await screen.findByRole("button", { name: "Server tools" }));
    return { backend, user, row: await screen.findByRole("button", { name: /^web/ }) };
  }

  it("asks for an action's inputs, then shows the finished command", async () => {
    const { backend, user, row } = await scaled();
    await user.click(row);
    await user.click(screen.getByRole("button", { name: "Scale" }));
    const field = await screen.findByLabelText("How many");
    expect(field).toHaveValue("2");
    await user.clear(field);
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
    await user.type(field, "5{Enter}");
    const ask = within(await screen.findByRole("alertdialog"));
    expect(ask.getByText("scale 'web' '5'")).toBeInTheDocument();
    expect(backend.ran).not.toContain("scale 'web' '5'");
    await user.click(ask.getByRole("button", { name: "Scale" }));
    await waitFor(() => expect(backend.ran).toContain("scale 'web' '5'"));
  });

  it("colours a state, draws a percentage, and refreshes by itself until it fails", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, toFake: ["setTimeout", "clearTimeout"] });
    try {
      const { backend, user, row } = await scaled();
      expect(row.querySelector(".tool-state")).toHaveClass("is-bad");
      expect(row.querySelector<HTMLElement>(".tool-meter span")?.style.width).toBe("93%");
      const lists = () => backend.ran.filter((c) => c === "apps").length;
      const before = lists();
      await act(() => vi.advanceTimersByTimeAsync(5100));
      expect(lists()).toBe(before + 1);

      // Rows must not move while someone is choosing an action for one.
      await user.click(await screen.findByRole("button", { name: /^web/ }));
      await act(() => vi.advanceTimersByTimeAsync(20_000));
      expect(lists()).toBe(before + 1);
      await user.click(screen.getByRole("button", { name: /^web/ }));

      backend.answer = { rows: [], text: "", error: "no such command" };
      await act(() => vi.advanceTimersByTimeAsync(5100));
      const failed = lists();
      await act(() => vi.advanceTimersByTimeAsync(20_000));
      expect(lists()).toBe(failed);
    } finally {
      vi.useRealTimers();
    }
  });

  it("drops stored extensions that are damaged", () => {
    expect(BUNDLED_EXTENSIONS.every(isExtension)).toBe(true);
    for (const bad of [null, {}, { ...BUNDLED_EXTENSIONS[0], views: [{ title: 1 }] }])
      expect(isExtension(bad)).toBe(false);
  });
});
