import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MessageDialog } from "./components/MessageDialog";
import { MockBackend } from "./test/mockBackend";
import type { FoundServer } from "./types";

beforeEach(() => localStorage.clear());

const server = (hostname: string, change: Partial<FoundServer> = {}): FoundServer => ({
  hostname,
  port: 22,
  username: "root",
  hasPassword: false,
  known: null,
  ...change,
});

async function open(found: FoundServer[]) {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  const messageTake = vi.fn(async (c: unknown[]) => c.length);
  const messageForget = vi.fn(async () => {});
  const user = userEvent.setup();
  const messageRead = vi.fn(async () => found);
  render(<App client={Object.assign(backend, { messageRead, messageTake, messageForget })} />);
  const nav = await screen.findByRole("navigation", { name: "Main" });
  await user.click(within(nav).getByRole("button", { name: "Hosts" }));
  await user.click(await screen.findByRole("button", { name: "From a copied message" }));
  const dialog = await screen.findByRole("dialog", { name: "Add hosts from a copied message" });
  return { user, dialog, messageTake, messageForget };
}

it("adds what the user agrees to, and leaves out what is already saved", async () => {
  const { user, dialog, messageTake, messageForget } = await open([
    server("192.0.2.10", { hasPassword: true }),
    server("192.0.2.11", { known: "old box" }),
  ]);
  expect(await within(dialog).findByText("already saved as old box")).toBeInTheDocument();
  expect((await axe.run(dialog)).violations).toEqual([]);
  await user.type(within(dialog).getByLabelText("Label"), "web");
  await user.click(within(dialog).getByRole("button", { name: "Add 1 host" }));
  expect(messageTake).toHaveBeenCalledWith(
    [{ index: 0, label: "web", username: "root", keepPassword: true }],
    true,
  );
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(messageForget).toHaveBeenCalled();
});

it("says so when there is no server, and forgets the message when closed", async () => {
  const { user, dialog, messageForget } = await open([]);
  expect(await within(dialog).findByText(/No server in what you copied/)).toBeInTheDocument();
  expect(within(dialog).getByRole("button", { name: "Add 0 hosts" })).toBeDisabled();
  await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(messageForget).toHaveBeenCalled());
});

it("clears the clipboard itself where only the page can, unless something else was copied", async () => {
  const user = userEvent.setup();
  const text = "192.0.2.10 password: Xk9";
  for (const [now, left] of [
    [text, ""],
    ["a shopping list", "a shopping list"],
  ]) {
    await navigator.clipboard.writeText(text);
    const messageRead = vi.fn(async (t?: string) =>
      t === undefined ? null : [server("192.0.2.10", { hasPassword: true })],
    );
    const onAdded = vi.fn();
    const client = Object.assign(new MockBackend(), {
      messageRead,
      messageTake: vi.fn(async () => 1),
      messageForget: vi.fn(async () => {}),
      messageCopied: vi.fn(async (t: string) => t === text),
    });
    const { unmount } = render(
      <MessageDialog client={client} onClose={() => {}} onAdded={onAdded} />,
    );
    const add = await screen.findByRole("button", { name: "Add 1 host" });
    await navigator.clipboard.writeText(now);
    await user.click(add);
    await waitFor(() => expect(onAdded).toHaveBeenCalledWith(1, false));
    // An empty one can't be read here.
    expect(await navigator.clipboard.readText().catch(() => "")).toBe(left);
    unmount();
  }
});
