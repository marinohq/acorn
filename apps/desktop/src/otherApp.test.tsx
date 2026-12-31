import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

beforeEach(() => localStorage.clear());

it("shows what another app's file holds before importing it", async () => {
  const backend = new MockBackend();
  await backend.createVault("Lab", "my-passphrase-123");
  const otherAppImport = vi.fn(async () => 1);
  const otherAppRead = vi.fn(async (path: string) => {
    if (path !== "/d/putty.reg") throw new Error("choose a .reg file");
    return {
      source: "PuTTY",
      hosts: [{ name: "web", address: "web.example", port: 2222, username: "me" }],
      alreadyThere: 2,
      skipped: ["switch: uses telnet, not SSH"],
      secretsIgnored: 1,
    };
  });
  const user = userEvent.setup();
  const otherAppFiles = async () => ["/d/putty.reg"];
  render(<App client={Object.assign(backend, { otherAppFiles, otherAppRead, otherAppImport })} />);
  const direct = await screen.findByRole("button", { name: /From another app|Import hosts/ });
  await user.click(direct);
  const item = screen.queryByRole("menuitem", { name: "From another app" });
  if (item) await user.click(item);

  await user.type(await screen.findByLabelText("Path of the file"), "x.txt{Enter}");
  expect(await screen.findByRole("alert")).toHaveTextContent("choose a .reg file");
  expect(screen.getByRole("button", { name: "Import 0 hosts" })).toBeDisabled();

  await user.click(await screen.findByRole("button", { name: "/d/putty.reg" }));
  expect(
    await screen.findByText(/Found 1 new host in PuTTY, and 2 you already have/),
  ).toBeVisible();
  expect(screen.getByText("me@web.example:2222")).toBeInTheDocument();
  expect(screen.getByText(/passwords or keys/)).toBeInTheDocument();
  expect(screen.getByText("switch: uses telnet, not SSH")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Import 1 host" }));
  await waitFor(() => expect(otherAppImport).toHaveBeenCalledWith("/d/putty.reg"));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
});
