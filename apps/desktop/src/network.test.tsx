import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import type { BackendClient } from "./api/client";
import { MockBackend } from "./test/mockBackend";

const device = { network: "Tailscale", os: "linux", online: true, known: false };
beforeEach(() => localStorage.clear());

async function open(extra: Partial<BackendClient>) {
  const backend = new MockBackend();
  await backend.createVault("Lab", "my-passphrase-123");
  const user = userEvent.setup();
  render(<App client={Object.assign(backend, extra)} />);
  await user.click(await screen.findByRole("button", { name: "From Tailscale or NetBird" }));
  return user;
}

it("adds only the devices that were chosen", async () => {
  const networkImport = vi.fn(async () => 1);
  const user = await open({
    networkImport,
    networkDevices: async () => ({
      networks: ["Tailscale"],
      problems: ["NetBird is not connected"],
      devices: [
        { ...device, name: "nas", address: "nas.ts.net" },
        { ...device, name: "pi", address: "pi.ts.net" },
        { ...device, name: "web", address: "web.ts.net", known: true },
      ],
    }),
  });
  expect(await screen.findByRole("checkbox", { name: /web.*already added/ })).toBeDisabled();
  expect(screen.getByText("NetBird is not connected")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Add 0 hosts" })).toBeDisabled();
  await user.click(screen.getByRole("checkbox", { name: /pi/ }));
  await user.click(screen.getByRole("button", { name: "Add 1 host" }));
  await waitFor(() => expect(networkImport).toHaveBeenCalledWith(["pi.ts.net"]));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
});

it("says when there is no such network", async () => {
  await open({
    networkImport: async () => 0,
    networkDevices: async () => ({ networks: [], devices: [], problems: [] }),
  });
  expect(await screen.findByText(/Neither Tailscale nor NetBird/)).toBeInTheDocument();
});
