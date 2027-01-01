import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

it("a click on Terminals while it is open gives the keyboard back to the terminal", async () => {
  localStorage.clear();
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  const user = userEvent.setup();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
  await screen.findByRole("tab", { name: /prod-web/ });
  const typing = () => document.activeElement?.classList.contains("xterm-helper-textarea");
  await waitFor(() => expect(typing()).toBe(true));
  const rail = within(screen.getByRole("navigation", { name: "Main" }));
  await user.click(rail.getByRole("button", { name: "Terminals" }));
  await waitFor(() => expect(typing()).toBe(true));
});
