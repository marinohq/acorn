import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { FontSelect, type Fonts } from "./components/FontPicker";
import { DEFAULT_FONT_STACK } from "./lib/settings";
import { MockBackend } from "./test/mockBackend";

const STORE = "acorn.ui.v1";
const stored = () => JSON.parse(localStorage.getItem(STORE) ?? "{}");
beforeEach(() => localStorage.clear());

async function open(prefs: object = {}) {
  localStorage.setItem(STORE, JSON.stringify(prefs));
  const backend = new MockBackend();
  await backend.createVault("Lab", "my-passphrase-123");
  for (const [label, environment] of [
    ["web", "prod"],
    ["db", "prod"],
    ["nas", "none"],
  ] as const)
    await backend.saveHost({
      label,
      hostname: `${label}.example`,
      port: 22,
      username: "me",
      environment,
      tags: [],
      groupId: null,
      credentialId: null,
      notes: null,
    });
  const user = userEvent.setup();
  const view = render(<App client={backend} />);
  await screen.findByRole("heading", { name: "Hosts" });
  return { user, backend, ...view };
}

describe("the sidebar", () => {
  it("is hidden and shown with a button that keeps the focus", async () => {
    const { user, container } = await open();
    await user.click(screen.getByRole("button", { name: "Hide the sidebar" }));
    expect(screen.queryByRole("complementary", { name: "Servers" })).toBeNull();
    expect(stored().layout.list).toBe(false);
    const show = screen.getByRole("button", { name: "Show the sidebar" });
    expect(show).toHaveFocus();
    expect(show).toHaveAttribute("aria-expanded", "false");
    expect((await axe.run(container)).violations).toEqual([]);
    await user.keyboard("{Enter}");
    expect(screen.getByRole("complementary", { name: "Servers" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Hide the sidebar" })).toHaveFocus();
  });

  it("can leave the page icons, which then hold the button", async () => {
    const { user } = await open({ layout: { list: false, icons: true } });
    const pages = screen.getByRole("navigation", { name: "Main" });
    expect(screen.queryByRole("complementary", { name: "Servers" })).toBeNull();
    await user.click(within(pages).getByRole("button", { name: "Show the sidebar" }));
    expect(screen.getByRole("complementary", { name: "Servers" })).toBeInTheDocument();
  });

  it("can be looked at from the window's edge without changing the layout", async () => {
    const { user, container } = await open({ layout: { list: false } });
    const edge = container.querySelector(".peek-edge") as HTMLElement;
    fireEvent.pointerEnter(edge, { buttons: 1 });
    await new Promise((r) => setTimeout(r, 250));
    expect(screen.queryByRole("complementary", { name: "Servers" })).toBeNull();
    fireEvent.pointerEnter(edge);
    expect(await screen.findByRole("complementary", { name: "Servers" })).toBeInTheDocument();
    expect(stored().layout.list).toBe(false);
    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(screen.queryByRole("complementary", { name: "Servers" })).toBeNull(),
    );
  });

  it("folds a group, remembers it, and still finds what is in it", async () => {
    const { user } = await open();
    const list = screen.getByRole("complementary", { name: "Servers" });
    const group = within(list).getByRole("button", { name: "Production" });
    expect(group).toHaveAttribute("aria-expanded", "true");
    await user.click(group);
    await waitFor(() =>
      expect(within(list).queryByRole("button", { name: "Open web" })).toBeNull(),
    );
    expect(within(list).getByRole("button", { name: "Open nas" })).toBeInTheDocument();
    expect(stored().foldedGroups).toEqual(["prod"]);
    await user.type(within(list).getByRole("searchbox"), "db");
    expect(within(list).getByRole("button", { name: "Open db" })).toBeInTheDocument();
  });

  it("puts the terminal's buttons in the header, and back when the header goes", async () => {
    const { user, container } = await open();
    await user.click(screen.getByRole("button", { name: "Connect to web" }));
    const find = await screen.findByRole("button", { name: /^Find in terminal/ });
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: /^Find in terminal/ }).closest(".server-head"),
      ).not.toBeNull(),
    );
    expect(find).toBeDefined();
    expect(container.querySelector(".pane-bar")).toBeNull();
    fireEvent.keyDown(window, { key: "B", ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(container.querySelector(".pane-bar")).not.toBeNull());
    expect(screen.getAllByRole("button", { name: /^Find in terminal/ })).toHaveLength(1);
  });
});

describe("the font list", () => {
  const fonts: Fonts = {
    installed: [
      { family: "Hack", monospace: true },
      { family: "Inter", monospace: false },
    ],
    mine: [{ family: "Mona", files: 2, bytes: 10 }],
    refresh: async () => {},
  };
  const show = (stack: string, onChange = vi.fn()) => {
    render(
      <FontSelect
        label="Font"
        kind="mono"
        stack={stack}
        fallback={{ stack: DEFAULT_FONT_STACK, label: "Default" }}
        fonts={fonts}
        onChange={onChange}
      />,
    );
    return onChange;
  };

  it("offers the user's, the included and the installed monospaced fonts", async () => {
    const user = userEvent.setup();
    const onChange = show(DEFAULT_FONT_STACK);
    await user.click(screen.getByRole("combobox", { name: "Font" }));
    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual([
      "Default",
      "Monayours",
      "JetBrains Monoincluded",
      "Hack",
    ]);
    await user.click(screen.getByRole("option", { name: "Hack" }));
    expect(onChange).toHaveBeenCalledWith(expect.stringMatching(/^"Hack", .*monospace$/));
    await user.click(screen.getByRole("checkbox"));
    await user.click(screen.getByRole("combobox", { name: "Font" }));
    expect(screen.getByRole("option", { name: "Inter" })).toBeInTheDocument();
  });

  it("says when the chosen font isn't on this computer", () => {
    show('"Operator Mono", monospace');
    expect(screen.getByRole("status")).toHaveTextContent("Operator Mono isn't on this computer");
  });
});
