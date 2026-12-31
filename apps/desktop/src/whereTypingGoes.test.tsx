import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { Menu } from "./components/Menu";
import { Sheet } from "./components/ui";
import { MockBackend } from "./test/mockBackend";
import type { ConnectResult } from "./types";

async function connected() {
  const user = userEvent.setup();
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
  await waitFor(() => expect(document.querySelector("[data-slot]")).not.toBeNull());
  return { user, backend };
}

it("never types into a session that is hidden behind a connection being opened", async () => {
  const { backend } = await connected();
  const slot = document.querySelector("[data-slot]") as HTMLElement;
  expect(slot).not.toHaveAttribute("inert");
  let answer = (_: ConnectResult) => {};
  vi.spyOn(backend, "connectHost").mockReturnValue(
    new Promise<ConnectResult>((r) => {
      answer = r;
    }),
  );
  // Another session of the same server, while the first one is still there.
  fireEvent.click(screen.getByRole("button", { name: "New session" }));
  const card = await screen.findByRole("region", { name: "Connecting to prod-web" });
  expect(slot, "out of reach of the keyboard").toHaveAttribute("inert");
  expect(card).toHaveFocus();
  fireEvent.click(within(card).getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(slot).not.toHaveAttribute("inert"));
  answer({ status: "failed" } as never);
});

it("gives the keyboard back to the button of a menu when nothing else took it", () => {
  const run = vi.fn();
  render(<Menu label="Panels" icon="x" items={[{ id: "a", icon: null, label: "Zoom", run }]} />);
  fireEvent.click(screen.getByRole("button", { name: "Panels" }));
  const item = screen.getByRole("menuitem");
  item.focus();
  fireEvent.click(item);
  expect(run).toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "Panels" })).toHaveFocus();
});

it("asks before Escape throws away what was typed in a sheet", () => {
  const onClose = vi.fn();
  render(
    <Sheet label="Add host" title="New host" onClose={onClose}>
      <input aria-label="Name" />
    </Sheet>,
  );
  const name = screen.getByLabelText("Name");
  fireEvent.input(name, { target: { value: "web" } });
  fireEvent.keyDown(name, { key: "Escape" });
  expect(onClose).not.toHaveBeenCalled();
  const ask = screen.getByRole("alertdialog", { name: "Discard what you entered?" });
  act(() => within(ask).getByRole("button", { name: "Discard" }).click());
  expect(onClose).toHaveBeenCalledTimes(1);
});

it("closes an untouched sheet at once", () => {
  const onClose = vi.fn();
  render(
    <Sheet label="Add host" title="New host" onClose={onClose}>
      <input aria-label="Name" />
    </Sheet>,
  );
  fireEvent.keyDown(screen.getByLabelText("Name"), { key: "Escape" });
  expect(onClose).toHaveBeenCalledTimes(1);
});
