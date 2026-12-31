import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";
import type { UnsentCopy } from "./types";

const copy = (id: string, name: string): UnsentCopy => ({
  id,
  name,
  path: `/data/edits/${id}/${name}`,
  changedAt: Math.floor(Date.now() / 1000) - 7200,
});

beforeEach(() => localStorage.clear());

async function start(copies: UnsentCopy[]) {
  const backend = Object.assign(new MockBackend(), {
    editsUnsent: vi.fn(async () => copies),
    editsDiscard: vi.fn(async (_id: string) => {}),
  });
  await backend.createVault("Work", "supersecretpass");
  await backend.lockVault();
  const user = userEvent.setup();
  render(<App client={backend} />);
  const unlock = async () => {
    await user.type(await screen.findByLabelText("Master password"), "supersecretpass{Enter}");
    await screen.findByRole("navigation", { name: "Main" });
  };
  return { backend, user, unlock };
}

it("asks after unlocking, and says nothing when every file was sent", async () => {
  const { backend, unlock } = await start([]);
  await screen.findByLabelText("Master password");
  expect(backend.editsUnsent).not.toHaveBeenCalled();
  await unlock();
  await waitFor(() => expect(backend.editsUnsent).toHaveBeenCalledTimes(1));
  expect(screen.queryByRole("button", { name: "Show files" })).toBeNull();
});

it("names the files and where they are, and asks before deleting one", async () => {
  const { backend, user, unlock } = await start([copy("a", "nginx.conf"), copy("b", "hosts")]);
  await unlock();
  expect(await screen.findByText(/changes to 2 files never reached/)).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Show files" }));
  const dialog = await screen.findByRole("dialog", { name: "Edited files that were not sent" });
  expect(within(dialog).getByTitle("/data/edits/a/nginx.conf")).toBeInTheDocument();
  expect(within(dialog).getAllByText("Changed 2 h ago")).toHaveLength(2);

  await user.click(within(dialog).getByRole("button", { name: "Delete nginx.conf" }));
  const question = await screen.findByRole("alertdialog");
  expect(backend.editsDiscard).not.toHaveBeenCalled();
  await user.click(within(question).getByRole("button", { name: "Cancel" }));
  expect(backend.editsDiscard).not.toHaveBeenCalled();

  await user.click(within(dialog).getByRole("button", { name: "Delete nginx.conf" }));
  await user.click(
    within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }),
  );
  await waitFor(() => expect(within(dialog).queryByText("nginx.conf")).toBeNull());
  expect(backend.editsDiscard.mock.calls).toEqual([["a"]]);
  expect(within(dialog).getByText("hosts")).toBeInTheDocument();
});

it("a copy that can't be deleted stays in the list", async () => {
  const { backend, user, unlock } = await start([copy("a", "nginx.conf")]);
  backend.editsDiscard.mockRejectedValue(new Error("it is still being edited"));
  await unlock();
  await user.click(await screen.findByRole("button", { name: "Show files" }));
  await user.click(await screen.findByRole("button", { name: "Delete nginx.conf" }));
  await user.click(
    within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }),
  );
  expect(await screen.findByText("it is still being edited")).toBeInTheDocument();
  expect(screen.getByText("nginx.conf")).toBeInTheDocument();
});

it("a locked vault shows neither the list nor the offer, and unlocking makes it once", async () => {
  const { user, unlock } = await start([copy("a", "nginx.conf")]);
  await unlock();
  await screen.findByRole("button", { name: "Show files" });
  await user.click(screen.getByRole("button", { name: "Lock vault" }));
  await screen.findByLabelText("Master password");
  expect(screen.queryByText(/nginx\.conf/)).toBeNull();
  await unlock();
  await waitFor(() =>
    expect(screen.getAllByRole("button", { name: "Show files" })).toHaveLength(1),
  );
});
