// What the app answers to an action: where an error stands, where the focus goes, what moves.
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { useState } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { EnvironmentPicker } from "./components/EnvironmentPicker";
import { StartPage } from "./components/StartPage";
import { VaultView } from "./components/VaultView";
import { installFieldErrors } from "./lib/fieldErrors";
import css from "./styles/app.css?raw";
import { MockBackend } from "./test/mockBackend";
import type { Environment, SyncResult } from "./types";

const animate = vi.fn((_frames: Keyframe[]) => ({
  finished: Promise.resolve(),
  cancel() {},
  onfinish: null,
}));
beforeEach(() => {
  localStorage.clear();
  animate.mockClear();
  Element.prototype.animate = animate as never;
});
afterEach(() => {
  delete (Element.prototype as Partial<Element>).animate;
  vi.restoreAllMocks();
});

async function start() {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  const user = userEvent.setup();
  render(<App client={backend} />);
  await screen.findByRole("navigation", { name: "Main" });
  return { backend, user };
}
const motion = (level: string) =>
  localStorage.setItem("acorn.settings.v1", JSON.stringify({ animationLevel: level }));
/** jsdom draws nothing, so everything gets a size. */
const giveSizes = () => {
  vi.spyOn(Element.prototype, "getClientRects").mockReturnValue([{}] as never);
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue({
    x: 10,
    y: 10,
    width: 30,
    height: 30,
  } as DOMRect);
};
const flights = () => animate.mock.calls.filter(([f]) => `${f[0]?.transform}`.includes("scale("));

it("the rows of a page are all there within 200 ms, and come in only the first time", async () => {
  const quick = Number(/--quick: calc\((\d+)ms/.exec(css)?.[1]);
  const step = Number(
    /animation-delay: calc\(var\(--quick\) \* ([\d.]+) \* var\(--i/.exec(css)?.[1],
  );
  const last = Math.max(...[...css.matchAll(/^ {2}--i: (\d+);/gm)].map((m) => Number(m[1])));
  expect(css).toContain("animation: row-in var(--quick)");
  expect(quick + quick * step * last).toBeLessThan(200);

  const { user } = await start();
  const page = () => document.querySelector(".page");
  await user.click(screen.getByRole("button", { name: "Snippets" }));
  await waitFor(() => expect(page()).toHaveClass("page-enter"));
  await user.click(screen.getByRole("button", { name: "Keychain" }));
  await user.click(screen.getByRole("button", { name: "Snippets" }));
  expect(page()).not.toHaveClass("page-enter");
});

it("a wrong password is told at the field, which keeps the focus and shakes only with motion", async () => {
  for (const level of ["full", "off"]) {
    motion(level);
    animate.mockClear();
    const backend = new MockBackend();
    await backend.createVault("Work", "supersecretpass");
    await backend.lockVault();
    const user = userEvent.setup();
    const { unmount } = render(<App client={backend} />);
    const field = await screen.findByLabelText("Master password");
    await user.type(field, "nope{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("Wrong master password");
    expect(field).toHaveFocus();
    expect(field).toBeInvalid();
    expect(field).toHaveAccessibleDescription(/Wrong master password/);
    const shakes = animate.mock.calls.filter(([f]) => f.length > 3);
    expect(shakes).toHaveLength(level === "full" ? 1 : 0);
    await user.type(field, "s");
    expect(field).not.toBeInvalid();
    unmount();
  }
});

it("the acorn travels between the lock screen and the app, and stays put without motion", async () => {
  for (const level of ["full", "off"]) {
    motion(level);
    const { user } = await start();
    giveSizes();
    animate.mockClear();
    await user.click(screen.getByRole("button", { name: "Lock vault" }));
    await user.type(await screen.findByLabelText("Master password"), "supersecretpass{Enter}");
    await screen.findByRole("navigation", { name: "Main" });
    expect(flights()).toHaveLength(level === "full" ? 2 : 0);
    // The sidebar cuts off what is outside it, so what flies there is a picture on the page itself.
    for (const el of animate.mock.contexts as unknown as Element[])
      if (level === "off") throw new Error(`${el.className} moved without motion`);
    await waitFor(() => expect(document.querySelector(".tile-picture")).toBeNull());
    document.body.innerHTML = "";
    vi.restoreAllMocks();
  }
});

it("first start: each step tells where you are and says what is wrong at the field", async () => {
  const user = userEvent.setup();
  render(<App client={new MockBackend()} />);
  await user.type(await screen.findByLabelText("Master password"), "short");
  await user.type(screen.getByLabelText("Confirm master password"), "short{Enter}");
  expect(screen.getByRole("alert")).toHaveTextContent("at least 8 characters");
  expect(screen.getByLabelText("Master password")).toHaveFocus();
  await user.clear(screen.getByLabelText("Master password"));
  await user.type(screen.getByLabelText("Master password"), "supersecretpass");
  await user.clear(screen.getByLabelText("Confirm master password"));
  await user.type(screen.getByLabelText("Confirm master password"), "supersecretpass{Enter}");
  expect(await screen.findByRole("heading", { name: "Save your recovery key" })).toHaveFocus();
  await user.click(screen.getByLabelText(/I have saved/));
  await user.click(screen.getByRole("button", { name: "Continue" }));
  expect(screen.getByRole("heading", { name: "Import from OpenSSH" })).toHaveFocus();
});

it("an empty field is told in the app's own look, and the note goes when you type", async () => {
  const { user } = await start();
  await user.click(screen.getByRole("button", { name: "Add a server" }));
  const field = await screen.findByLabelText("Hostname");
  await user.click(screen.getByRole("button", { name: "Save host" }));
  expect(field).toHaveFocus();
  expect(field).toHaveAccessibleDescription("Fill this in first.");
  expect(document.querySelectorAll(".field-tip")).toHaveLength(1);
  await user.type(field, "d");
  expect(document.querySelector(".field-tip")).toBeNull();
  expect(field).not.toHaveAccessibleDescription();
});

const SYNCED: SyncResult = {
  older: false,
  sent: 3,
  received: 1,
  conflicts: 0,
  ignoredFiles: 0,
  damagedFiles: [],
  passwordChanged: false,
  recoveryChanged: false,
  notWritten: null,
};

it("the vault page shows the way to the sync folder, and what every button did", async () => {
  let finish: (r: SyncResult) => void = () => {};
  const audit = vi
    .fn()
    .mockRejectedValueOnce(new Error("vault is busy"))
    .mockResolvedValue({ findings: [] });
  const client = Object.assign(new MockBackend(), {
    auditVaultHealth: audit,
    agentStatus: async () => {
      throw new Error("no agent");
    },
    syncFolderNow: vi
      .fn()
      .mockImplementationOnce(() => new Promise<SyncResult>((r) => (finish = r)))
      .mockRejectedValueOnce(new Error("folder is gone")),
  });
  const notify = vi.fn();
  const user = userEvent.setup();
  const { container } = render(
    <VaultView
      client={client}
      notify={notify}
      syncFolder="/home/you/Sync/vault"
      onSyncFolder={() => {}}
      autoSync={false}
      lockMinutes={15}
      lockWithScreen
      agentSocket=""
      onAgentSocket={() => {}}
      onAutoLock={() => {}}
      onAutoSync={() => {}}
      onLock={() => {}}
      onVaultChanged={() => {}}
    />,
  );
  const health = screen.getByRole("region", { name: "Vault health" });
  expect(await within(health).findByText(/vault is busy/)).toBeInTheDocument();
  await user.click(within(health).getByRole("button", { name: "Re-check" }));
  expect(await within(health).findByText(/^Checked at/)).toBeInTheDocument();
  expect(within(health).queryByText(/vault is busy/)).toBeNull();
  expect(await screen.findByText("Couldn't ask the agent")).toBeInTheDocument();

  const way = () => container.querySelector(".route");
  expect(way()).toHaveClass("is-ready");
  await user.click(screen.getByRole("button", { name: "Sync now" }));
  expect(way()).toHaveClass("is-live");
  finish(SYNCED);
  await waitFor(() => expect(way()).toHaveClass("is-open"));
  await user.click(screen.getByRole("button", { name: "Sync now" }));
  await waitFor(() => expect(way()).toHaveClass("is-failed"));
  expect((await axe.run(container)).violations).toHaveLength(0);
});

it("the environment picker gives the focus back and names its colours", async () => {
  const user = userEvent.setup();
  const existing = [{ name: "homelab", color: "#4fcfc0", protected: false }];
  function Picker() {
    const [value, setValue] = useState<Environment>("none");
    return <EnvironmentPicker value={value} existing={existing} onChange={setValue} />;
  }
  render(<Picker />);
  await user.click(screen.getByRole("button", { name: "New environment" }));
  expect(screen.getByRole("button", { name: "Teal" })).toHaveAttribute("aria-pressed", "true");
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("button", { name: "New environment" })).toHaveFocus();
  await user.click(screen.getByRole("button", { name: "New environment" }));
  await user.type(screen.getByLabelText("Environment name"), "lab{Enter}");
  await waitFor(() => expect(screen.getByRole("radio", { name: "lab" })).toHaveFocus());
});

it("without hosts, the start page draws the way and says only what is true", () => {
  const { container } = render(
    <StartPage
      hosts={[]}
      body="This signs you in first."
      onConnect={() => {}}
      onBrowse={() => {}}
      onAdd={() => {}}
    />,
  );
  expect(container.querySelector(".first-way .first-way-line")).toBeInTheDocument();
  expect(screen.queryByText("This signs you in first.")).toBeNull();
});

// Review of 2026-12-23: Safari before 16.4 can't read them, and one in the main script stops the app.
it("no regular expression looks behind", () => {
  const all = import.meta.glob<string>(["./**/*.{ts,tsx}", "!./**/*.test.*"], {
    query: "?raw",
    import: "default",
    eager: true,
  });
  expect(Object.keys(all).length).toBeGreaterThan(50);
  expect(Object.keys(all).filter((f) => /\(\?<[=!]/.test(all[f] ?? ""))).toEqual([]);
});

it("the note at a field goes away with the field, as when the vault locks", async () => {
  const stop = installFieldErrors();
  const form = document.createElement("form");
  form.innerHTML = "<input required>";
  document.body.append(form);
  form.reportValidity();
  expect(document.getElementById("field-tip")).toBeInTheDocument();
  form.remove();
  await waitFor(() => expect(document.getElementById("field-tip")).toBeNull());
  stop();
});

it("another folder isn't shown as reached before it was synced", async () => {
  const backend = new MockBackend();
  Object.assign(backend, { syncFolderNow: async () => SYNCED });
  const user = userEvent.setup();
  const { container } = render(
    <VaultView
      {...({
        client: backend,
        notify: () => {},
        onLock: () => {},
        onVaultChanged: () => {},
        onSyncFolder: () => {},
        onAutoLock: () => {},
        syncFolder: "/sync/a",
        savedFolder: "/sync/a",
      } as unknown as Parameters<typeof VaultView>[0])}
    />,
  );
  await user.click(await screen.findByRole("button", { name: /Sync now/ }));
  await waitFor(() => expect(container.querySelector(".route.is-open")).not.toBeNull());
  await user.type(screen.getByDisplayValue("/sync/a"), "b");
  expect(container.querySelector(".route.is-open")).toBeNull();
});
