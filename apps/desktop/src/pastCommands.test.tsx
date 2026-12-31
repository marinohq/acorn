// The palette finds what was typed in the focused terminal, and only puts it on the prompt.
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { forgetCommands, rememberCommand, rememberedAs } from "./lib/suggest";
import { MockBackend } from "./test/mockBackend";

vi.mock("./components/TerminalTab", async (real) => ({
  ...(await real<typeof import("./components/TerminalTab")>()),
  TerminalTab: () => <p>shell</p>,
}));

beforeEach(() => {
  localStorage.clear();
  forgetCommands();
});

it("puts a past command on the prompt of the same server without running it", async () => {
  const user = userEvent.setup();
  const backend = new MockBackend();
  const write = vi.spyOn(backend, "terminalWrite");
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  const web = (await backend.listHosts()).find((h) => h.label === "prod-web");
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
  await screen.findByText("shell");
  rememberCommand(rememberedAs({ id: "x", hostId: web?.id }), "journalctl -u nginx -f");
  rememberCommand("another server", "journalctl -u postgres");
  write.mockClear();

  await user.keyboard("{Control>}k{/Control}");
  await user.type(await screen.findByRole("combobox"), "journal");
  expect(screen.getByText("Typed on this server")).toBeInTheDocument();
  expect(screen.getAllByRole("option")).toHaveLength(1);
  await user.keyboard("{Enter}");
  expect(screen.queryByRole("dialog")).toBeNull();
  const sent = write.mock.calls.map(([, data]) => new TextDecoder().decode(data)).join("");
  expect(sent).toBe("journalctl -u nginx -f");
});
