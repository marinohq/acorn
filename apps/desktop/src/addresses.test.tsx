import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { atChosenAddress } from "./lib/addresses";
import { loadUiPrefs } from "./lib/settings";
import { MockBackend } from "./test/mockBackend";
import type { HostSummary } from "./types";

beforeEach(() => localStorage.clear());

const nas = {
  id: "nas",
  revision: 1,
  label: "nas",
  hostname: "nas.lan",
  otherAddresses: ["100.64.0.7", "nas.example.net"],
  port: 22,
  username: "me",
  groupId: null,
  tags: [],
  environment: "none",
  credentialId: null,
  notes: null,
} as HostSummary;

it("shows the chosen address, and the main one if the chosen one is gone", () => {
  const at = (address: string) => atChosenAddress([nas], { nas: address })[0];
  expect(at("100.64.0.7")).toMatchObject({
    hostname: "100.64.0.7",
    otherAddresses: ["nas.lan", "nas.example.net"],
  });
  expect(at("10.0.0.1")).toBe(nas);
  expect(at("nas.lan")).toBe(nas);
});

it("is chosen in the details, remembered, and never saved as the main address", async () => {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  backend.hosts = [nas];
  const chooseAddresses = vi.fn(async () => {});
  const user = userEvent.setup();
  render(<App client={Object.assign(backend, { chooseAddresses })} />);
  const nav = await screen.findByRole("navigation", { name: "Main" });
  await user.click(within(nav).getByRole("button", { name: "Hosts" }));
  await user.click(await screen.findByRole("button", { name: /details.*nas|nas.*details/i }));
  await user.click(await screen.findByRole("combobox", { name: "Connect to this address" }));
  await user.click(screen.getByRole("option", { name: "100.64.0.7" }));
  expect(chooseAddresses).toHaveBeenLastCalledWith({ nas: "100.64.0.7" });
  expect(loadUiPrefs().hostAddresses).toEqual({ nas: "100.64.0.7" });
  expect(screen.getAllByText(/me@100\.64\.0\.7/).length).toBeGreaterThan(0);

  await user.click(screen.getAllByRole("button", { name: /^Edit( nas)?$/ })[0] as HTMLElement);
  expect(await screen.findByLabelText("Hostname")).toHaveValue("nas.lan");
  await user.click(screen.getByRole("button", { name: /^Save/ }));
  expect(backend.hosts[0]).toMatchObject({
    hostname: "nas.lan",
    otherAddresses: ["100.64.0.7", "nas.example.net"],
  });
});
