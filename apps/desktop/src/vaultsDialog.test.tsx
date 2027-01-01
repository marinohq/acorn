import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

beforeEach(() => localStorage.clear());

it("opens and creates other vaults from the lock screen", async () => {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  await backend.lockVault();
  const vaultWindow = vi.fn(async (name: string | null) => {
    if (name === "a/b") throw new Error("Use letters");
  });
  const vaultsList = vi.fn(async () => ({
    current: "Work",
    names: ["Busy", "Lab", "Work"],
    open: ["Busy", "Work"],
  }));
  render(<App client={Object.assign(backend, { vaultWindow, vaultsList })} />);
  const user = userEvent.setup();
  const show = async () => {
    await user.click(await screen.findByRole("button", { name: "Other vaults" }));
    return screen.findByRole("dialog", { name: "Other vaults" });
  };

  let dialog = await show();
  await user.click(await within(dialog).findByRole("button", { name: "Open Main vault" }));
  expect(vaultWindow).toHaveBeenLastCalledWith(null);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

  dialog = await show();
  await within(dialog).findByRole("button", { name: "Open Lab" });
  // Two windows with one vault would overwrite each other's settings.
  expect(within(dialog).getByRole("button", { name: "Open Busy" })).toBeDisabled();
  expect(dialog).toHaveTextContent("open in another window");
  // This window is it already.
  expect(within(dialog).queryByRole("button", { name: "Open Work" })).toBeNull();
  expect((await axe.run(dialog)).violations).toEqual([]);
  const name = within(dialog).getByLabelText("New vault");
  await user.type(name, "a/b{Enter}");
  expect(await within(dialog).findByRole("alert")).toHaveTextContent("Use letters");
  await user.clear(name);
  await user.type(name, "Home{Enter}");
  expect(vaultWindow).toHaveBeenLastCalledWith("Home");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});
