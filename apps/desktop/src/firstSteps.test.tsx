import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { ToastRegion, useToasts } from "./components/Toasts";
import { MockBackend } from "./test/mockBackend";

beforeEach(() => localStorage.clear());
afterEach(() => vi.useRealTimers());

async function start() {
  const backend = Object.assign(new MockBackend(), {
    listTunnels: async () => [],
    saveTunnel: async () => {
      throw new Error("not in this test");
    },
  });
  await backend.createVault("Work", "supersecretpass");
  const user = userEvent.setup();
  render(<App client={backend} />);
  await screen.findByRole("navigation", { name: "Main" });
  return { backend, user };
}

it("without hosts, every empty page leads to adding one", async () => {
  const { user } = await start();
  expect(screen.getByText("Your servers will be listed here.")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Terminals" }));
  await user.click(await screen.findByRole("button", { name: "Add a host" }));
  expect(await screen.findByLabelText("Hostname")).toHaveFocus();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  await user.click(screen.getByRole("button", { name: "Port forwarding" }));
  await user.click(await screen.findByRole("button", { name: "Add a host first" }));
  expect(await screen.findByLabelText("Hostname")).toBeInTheDocument();
});

it("a host needs only its address", async () => {
  const { backend, user } = await start();
  await user.click(screen.getByRole("button", { name: "Add a server" }));
  await user.type(await screen.findByLabelText("Hostname"), "db.lan");
  await user.click(screen.getByRole("button", { name: "Save host" }));
  await screen.findByRole("button", { name: "Connect to db.lan" });
  expect(backend.hosts[0]?.label).toBe("db.lan");
});

it("a message that must not be missed stays until it is closed", () => {
  vi.useFakeTimers();
  function Page() {
    const { toasts, notify, dismiss } = useToasts();
    return (
      <>
        <button type="button" onClick={() => notify("Your version is in /tmp/x", "keep")}>
          Keep
        </button>
        <button type="button" onClick={() => notify("Saved")}>
          Other
        </button>
        <ToastRegion toasts={toasts} onDismiss={dismiss} />
      </>
    );
  }
  render(<Page />);
  fireEvent.click(screen.getByText("Keep"));
  for (let i = 0; i < 6; i++) fireEvent.click(screen.getByText("Other"));
  act(() => vi.advanceTimersByTime(60_000));
  expect(screen.getByRole("alert")).toHaveTextContent("Your version is in /tmp/x");
});
