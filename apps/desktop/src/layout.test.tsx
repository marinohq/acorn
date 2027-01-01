import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { byEnvironment } from "./components/Servers";
import { DEFAULT_LAYOUT, PRESETS, presetOf, sanitizeLayout, tabsOnTop } from "./lib/layout";
import { MockBackend } from "./test/mockBackend";
import type { HostSummary } from "./types";

const STORE = "acorn.ui.v1";
beforeEach(() => localStorage.clear());

async function open(prefs: object = {}) {
  localStorage.setItem(STORE, JSON.stringify(prefs));
  const backend = new MockBackend();
  await backend.createVault("Lab", "my-passphrase-123");
  const save = (label: string, environment: "prod" | "none") =>
    backend.saveHost({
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
  const web = await save("web", "prod");
  await save("nas", "none");
  const user = userEvent.setup();
  const view = render(<App client={backend} />);
  await screen.findByRole("heading", { name: "Hosts" }).catch(() => {});
  return { user, backend, web, ...view };
}

describe("layout settings", () => {
  it("starts with Servers, and reads damaged storage one value at a time", () => {
    expect(presetOf(DEFAULT_LAYOUT)).toBe("servers");
    expect(sanitizeLayout("x")).toEqual(DEFAULT_LAYOUT);
    const l = sanitizeLayout({
      list: "no",
      files: "page",
      start: 4,
      listWidth: 9999,
      filesWidth: "a",
    });
    expect(l).toEqual({ ...DEFAULT_LAYOUT, files: "page", listWidth: 28 });
    expect(presetOf(l)).toBeNull();
  });

  it("falls back to tabs when the list that would show sessions is hidden", () => {
    expect(tabsOnTop({ ...DEFAULT_LAYOUT, list: false })).toBe(true);
    expect(tabsOnTop(DEFAULT_LAYOUT)).toBe(false);
    expect(tabsOnTop({ ...DEFAULT_LAYOUT, sessions: "tabs" })).toBe(true);
  });

  it("keeps a layout that an older Acorn saved", () => {
    const old = {
      list: false,
      icons: true,
      files: "beside",
      start: "prompt",
      sessions: "tabs",
      listWidth: 20,
      filesWidth: 30,
    };
    const now = sanitizeLayout(old);
    expect(now).toEqual({ ...old, order: "place", way: false });
    expect(presetOf(now)).toBe("focus");
  });

  it("tells every preset from the others, and reads each one back", () => {
    for (const p of PRESETS) {
      const stored = JSON.parse(JSON.stringify({ ...DEFAULT_LAYOUT, ...p.is }));
      expect(presetOf(sanitizeLayout(stored))).toBe(p.id);
    }
    expect(sanitizeLayout({ start: "moon", order: 3, way: "yes" })).toEqual(DEFAULT_LAYOUT);
  });
});

describe("the server list", () => {
  it("lists hosts without an environment under their own group", () => {
    const host = (id: string, environment: string, groupId: string | null) =>
      ({
        id,
        label: id,
        hostname: id,
        port: 22,
        username: null,
        environment,
        groupId,
        tags: [],
      }) as unknown as HostSummary;
    const groups = byEnvironment(
      [
        host("nas", "none", "g1"),
        host("lone", "none", null),
        host("web", "prod", "g1"),
        host("gone", "none", "old"),
      ],
      [
        {
          id: "g1",
          revision: 1,
          label: "Homelab",
          parentId: null,
          username: null,
          credentialId: null,
          jumpHosts: [],
        },
      ],
    );
    expect(groups.map((g) => [g.title, g.hosts.map((h) => h.id)])).toEqual([
      ["Production", ["web"]],
      ["Homelab", ["nas"]],
      ["No group", ["lone", "gone"]],
    ]);
  });

  it("opens a server's page, connects from it, and shows the session under it", async () => {
    const { user, container } = await open();
    await user.click(screen.getByRole("button", { name: "Open web" }));
    expect(screen.getByRole("heading", { name: /^web/ })).toBeInTheDocument();
    expect((await axe.run(container)).violations).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Connect" }));
    const sessions = await screen.findByRole("tablist", { name: "Sessions on web" });
    expect(within(sessions).getByRole("tab", { name: "web Session 1" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect((await axe.run(container)).violations).toEqual([]);
    within(sessions).getByRole("tab").focus();
    await user.keyboard("{Delete}");
    await waitFor(() => expect(screen.queryByRole("tablist", { name: /Sessions/ })).toBeNull());
    // The page of the server it was on, not somewhere else.
    expect(screen.getByRole("button", { name: "Connect" })).toBeInTheDocument();
  });

  it("filters, and is sized with the keyboard", async () => {
    const { user } = await open();
    await user.type(screen.getByRole("searchbox", { name: "Filter servers" }), "na");
    expect(screen.queryByRole("button", { name: "Open web" })).toBeNull();
    screen.getByRole("separator", { name: "Resize the server list" }).focus();
    await user.keyboard("{ArrowRight}");
    expect(JSON.parse(localStorage.getItem(STORE) ?? "").layout.listWidth).toBe(15);
  });

  it("hides and comes back with one shortcut, without closing the session", async () => {
    const { user, backend } = await open();
    const connect = vi.spyOn(backend, "connectHost");
    await user.click(screen.getByRole("button", { name: "Connect to web" }));
    await screen.findByRole("tablist", { name: "Sessions on web" });
    fireEvent.keyDown(window, { key: "B", ctrlKey: true, shiftKey: true });
    expect(await screen.findByRole("tablist", { name: "Open sessions" })).toBeInTheDocument();
    expect(screen.queryByRole("navigation", { name: "Main" })).toBeNull();
    fireEvent.keyDown(window, { key: "B", ctrlKey: true, shiftKey: true });
    expect(await screen.findByRole("tablist", { name: "Sessions on web" })).toBeInTheDocument();
    expect(connect).toHaveBeenCalledTimes(1);
  });
});

describe("Focus", () => {
  it("starts with a prompt, and reaches every page from one menu", async () => {
    const { user, container } = await open({ layout: PRESETS[1]?.is });
    const prompt = await screen.findByRole("textbox", { name: "Connect to" });
    expect((await axe.run(container)).violations).toEqual([]);
    await user.click(screen.getByRole("button", { name: "All pages" }));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    await user.type(prompt, "we{Enter}");
    await screen.findByRole("tab", { name: /web/ });
    await user.click(screen.getByRole("button", { name: "All pages" }));
    await user.keyboard("{ArrowDown}{ArrowUp}{Enter}");
    expect(await screen.findByRole("heading", { name: "Hosts" })).toBeInTheDocument();
  });

  it("starts Servers on the server used last", async () => {
    const backend = await open();
    backend.unmount();
    localStorage.setItem(STORE, JSON.stringify({ recentHostIds: [backend.web.id] }));
    render(<App client={backend.backend} />);
    expect(await screen.findByRole("heading", { name: /^web/ })).toBeInTheDocument();
  });
});

const preset = (id: string) => ({ layout: PRESETS.find((p) => p.id === id)?.is });

describe("Den", () => {
  it("starts where you left off, connects from there, and finds its way back", async () => {
    const { user, container } = await open(preset("den"));
    expect(await screen.findByRole("heading", { name: "Your servers" })).toBeInTheDocument();
    expect(screen.getAllByText("Never connected")).toHaveLength(2);
    expect((await axe.run(container)).violations).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Connect to web" }));
    await screen.findByRole("tablist", { name: "Sessions on web" });
    await user.click(screen.getByRole("button", { name: "Start" }));
    await screen.findByRole("heading", { name: "Pick up where you were" });
    // Only what was used.
    expect(screen.queryByText("Never connected")).toBeNull();
    await user.click(screen.getByRole("button", { name: /^web.*Connected$/ }));
    expect(screen.getByRole("tab", { name: "web Session 1" })).toBeInTheDocument();
  });
});

describe("Route", () => {
  it("starts on the map, whatever the page of the servers shows otherwise", async () => {
    const { user, container } = await open({ ...preset("route"), hostsLayout: "grid" });
    expect(await screen.findByRole("list", { name: "Ways to your servers" })).toBeInTheDocument();
    expect((await axe.run(container)).violations).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Connect to web" }));
    const way = await screen.findByRole("list", { name: "The way here, connected" });
    expect(
      within(way)
        .getAllByRole("listitem")
        .map((l) => l.textContent),
    ).toEqual(["This computer", "web"]);
    expect(screen.getByRole("tablist", { name: "Open sessions" })).toBeInTheDocument();
    // Once: in the header, not in the tab strip as well.
    expect(screen.getAllByRole("button", { name: "Split right" })).toHaveLength(1);
    expect((await axe.run(container)).violations).toEqual([]);
  });
});

describe("Watch", () => {
  it("lists sessions by what they want, and every server below", async () => {
    const { user, container } = await open(preset("watch"));
    await user.click(await screen.findByRole("button", { name: "Connect to web" }));
    const quiet = await screen.findByRole("tablist", { name: "Quiet" });
    expect(within(quiet).getByRole("tab", { name: "web Connected" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.queryByRole("tablist", { name: "Sessions on web" })).toBeNull();
    expect(screen.getByRole("button", { name: "Open nas" })).toBeInTheDocument();
    expect((await axe.run(container)).violations).toEqual([]);
    within(quiet).getByRole("tab").focus();
    await user.keyboard("{Delete}");
    await waitFor(() => expect(screen.queryByRole("tablist", { name: "Quiet" })).toBeNull());
  });

  it("gives the keyboard back when the session in front is chosen again", async () => {
    const { user } = await open(preset("watch"));
    await user.click(await screen.findByRole("button", { name: "Connect to web" }));
    const row = within(await screen.findByRole("tablist", { name: "Quiet" })).getByRole("tab");
    await user.click(row);
    expect(row).not.toHaveFocus();
  });
});
