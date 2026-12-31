import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

const moves = vi.hoisted(() => ({ on: false }));
vi.mock("./lib/motion", async (real) => ({
  ...(await real<typeof import("./lib/motion")>()),
  motionOn: () => moves.on,
}));

beforeEach(() => localStorage.clear());
afterEach(() => {
  moves.on = false;
});

async function connected(layout: object) {
  localStorage.setItem("acorn.ui.v1", JSON.stringify({ layout }));
  const backend = new MockBackend();
  await backend.createVault("Lab", "my-passphrase-123");
  await backend.saveHost({
    label: "nas",
    hostname: "nas.example",
    port: 22,
    username: "me",
    environment: "none",
    tags: [],
    groupId: null,
    credentialId: null,
    notes: null,
  });
  const user = userEvent.setup();
  const { container } = render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Connect to nas" }));
  await screen.findByRole("button", { name: "Find in terminal" });
  return { user, container };
}

it.each([
  ["under their server", {}, 0],
  ["as tabs", { sessions: "tabs" }, 1],
])("has one set of buttons for each terminal, with sessions %s", async (_, layout, own) => {
  const { user, container } = await connected(layout);
  expect(container.querySelectorAll(".pane > .pane-bar")).toHaveLength(own);
  await user.click(screen.getByRole("button", { name: "Split right" }));
  await waitFor(() =>
    expect(screen.getAllByRole("button", { name: "Find in terminal" })).toHaveLength(2),
  );
  expect(container.querySelectorAll(".pane > .pane-bar")).toHaveLength(0);
  await user.click(screen.getByRole("button", { name: "Hosts" }));
  await user.click(screen.getByRole("button", { name: /^Terminals/ }));
  expect(await screen.findAllByRole("button", { name: "Find in terminal" })).toHaveLength(2);
});

it("never builds a bar that is thrown away when the header or a panel takes the buttons", async () => {
  const { user, container } = await connected({});
  const built: Element[] = [];
  const seen = new MutationObserver((all) => {
    for (const m of all)
      for (const n of m.addedNodes)
        if (n instanceof Element)
          built.push(
            ...n.querySelectorAll(".pane-bar .pane-title"),
            ...(n.matches(".pane > .pane-bar") ? [n] : []),
          );
  });
  seen.observe(container, { childList: true, subtree: true });
  await user.click(screen.getByRole("button", { name: "Hosts" }));
  await user.click(screen.getByRole("button", { name: /^Terminals/ }));
  await user.click(screen.getByRole("button", { name: "Split right" }));
  await waitFor(() =>
    expect(screen.getAllByRole("button", { name: "Find in terminal" })).toHaveLength(2),
  );
  seen.disconnect();
  expect(built).toHaveLength(0);
});

it("makes a terminal in a frame of its own when things move", async () => {
  moves.on = true;
  const { user, container } = await connected({});
  await waitFor(() => expect(container.querySelectorAll(".xterm")).toHaveLength(1));
  await user.click(screen.getByRole("button", { name: "Split right" }));
  await waitFor(() => expect(container.querySelectorAll(".xterm")).toHaveLength(2));
  await waitFor(() =>
    expect(screen.getAllByRole("button", { name: "Find in terminal" })).toHaveLength(2),
  );
});
