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
    expect(PRESETS).toHaveLength(2);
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
