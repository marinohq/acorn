import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { iconsFrom, isImageUrl, readImage } from "./lib/images";
import { loadSettings, loadUiPrefs, sanitizeSettings, UI_PREFS_STORAGE_KEY } from "./lib/settings";
import { MockBackend } from "./test/mockBackend";

const SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><path d="M0 0h8v8z"/></svg>';
const svgFile = (text = SVG, name = "nas.svg") => new File([text], name, { type: "image/svg+xml" });

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());

describe("reading an image", () => {
  it("keeps an SVG as it is", async () => {
    const url = await readImage(svgFile());
    expect(atob(url.split(",")[1] ?? "")).toBe(SVG);
    expect(isImageUrl(url)).toBe(true);
  });

  it("explains what is wrong with a bad file", async () => {
    await expect(readImage(svgFile("<html><body/></html>"))).rejects.toThrow(/isn't an SVG/);
    await expect(readImage(svgFile("<svg"))).rejects.toThrow(/isn't an SVG/);
    await expect(readImage(svgFile(`<svg>${" ".repeat(300_000)}</svg>`))).rejects.toThrow(/200 KB/);
    await expect(readImage(new File(["x"], "a.gif", { type: "image/gif" }))).rejects.toThrow(
      /SVG or PNG/,
    );
  });

  it("drops stored icons that aren't inline images", () => {
    const ok = { id: "a", name: "A", url: `data:image/svg+xml;base64,${btoa(SVG)}` };
    expect(
      iconsFrom([
        ok,
        { ...ok, id: "b", url: "https://example.com/track.png" },
        { ...ok, id: "c", url: "data:text/html;base64,AAAA" },
        { id: 4 },
        null,
      ]),
    ).toEqual([ok]);
  });
});

async function openEditor() {
  const user = userEvent.setup();
  const client = new MockBackend();
  await client.createVault("Personal", "master-password");
  await client.saveHost({
    label: "nas",
    hostname: "10.0.0.2",
    port: 22,
    username: "root",
    groupId: null,
    tags: [],
    environment: "dev",
    credentialId: null,
    notes: "Backups live here",
  });
  const view = render(<App client={client} />);
  await user.click(await screen.findByRole("button", { name: "Edit nas" }));
  return { user, view, client, dialog: await screen.findByRole("dialog", { name: "Edit host" }) };
}

describe("a host's own icon", () => {
  it("is added, saved, shown, and can be deleted again", async () => {
    const { user, view, dialog } = await openEditor();
    await user.click(within(dialog).getByRole("button", { name: /^Icon Automatic/ }));
    await user.upload(within(dialog).getByLabelText("Add SVG or PNG"), svgFile());
    expect(await within(dialog).findByRole("button", { name: "Icon nas" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Save host" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(view.container.querySelector(".host .server-icon img")).not.toBeNull();
    expect(Object.values(loadUiPrefs().hostIcons)).toHaveLength(1);

    await user.click(screen.getByRole("button", { name: "Edit nas" }));
    const again = await screen.findByRole("dialog", { name: "Edit host" });
    await user.click(within(again).getByRole("button", { name: "Icon nas" }));
    await user.click(within(again).getByRole("button", { name: "Delete “nas”" }));
    expect(within(again).getByRole("button", { name: /^Icon Automatic/ })).toBeInTheDocument();
    expect(loadUiPrefs().icons).toEqual([]);
    expect(loadUiPrefs().hostIcons).toEqual({});
  });

  it("says so when there is no room to store it", async () => {
    const { user, dialog } = await openEditor();
    const real = Storage.prototype.setItem;
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(function (this: Storage, k, v) {
      if (k === UI_PREFS_STORAGE_KEY && v.includes("data:image")) throw new Error("quota");
      real.call(this, k, v);
    });
    await user.click(within(dialog).getByRole("button", { name: /^Icon Automatic/ }));
    await user.upload(within(dialog).getByLabelText("Add SVG or PNG"), svgFile());
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(/no room/i);
    expect(within(dialog).queryByRole("option", { name: "nas" })).toBeNull();
  });
});

describe("the app's own icons", () => {
  it("can be scrolled through, searched, and saved with the host", async () => {
    const { user, view, dialog, client } = await openEditor();
    await user.click(within(dialog).getByRole("button", { name: /^Icon Automatic/ }));
    // Everything is there without typing.
    for (const name of ["Router", "Switch", "Layer 3 switch", "Access point", "Ubuntu", "Cisco"])
      expect(within(dialog).getByRole("option", { name })).toBeInTheDocument();
    expect((await axe.run(dialog)).violations).toEqual([]);

    const box = within(dialog).getByRole("combobox", { name: "Search icons" });
    expect(box).toHaveFocus();
    await user.type(box, "l3");
    expect(within(dialog).getAllByRole("option")[0]).toHaveAccessibleName("Layer 3 switch");
    await user.keyboard("{Enter}");
    // The list closes, the dialog stays, and the focus is back where it was.
    expect(within(dialog).queryByRole("listbox", { name: "Icons" })).toBeNull();
    expect(within(dialog).getByRole("button", { name: "Icon Layer 3 switch" })).toHaveFocus();
    await user.click(within(dialog).getByRole("button", { name: "Save host" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect((await client.listHosts())[0]?.icon).toBe("switch-l3");
    expect(view.container.querySelector('.host [data-icon="switch-l3"]')).not.toBeNull();
    // Nothing about it stays behind on this computer only.
    expect(loadUiPrefs().hostIcons).toEqual({});
  });

  it("goes by arrow keys, and Escape closes only the list", async () => {
    const { user, dialog } = await openEditor();
    await user.click(within(dialog).getByRole("button", { name: /^Icon Automatic/ }));
    await user.keyboard("{ArrowRight}{Enter}");
    expect(within(dialog).getByRole("button", { name: "Icon Router" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Icon Router" }));
    await user.type(within(dialog).getByRole("combobox", { name: "Search icons" }), "zzzz");
    expect(dialog).toHaveTextContent("No icon is called “zzzz”");
    await user.keyboard("{Escape}");
    expect(within(dialog).queryByRole("listbox", { name: "Icons" })).toBeNull();
    expect(dialog).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Use automatic" }));
    expect(within(dialog).getByRole("button", { name: /^Icon Automatic/ })).toBeInTheDocument();
  });
});

describe("the details beside the hosts", () => {
  it("show a host's notes, close, and come back from its row", async () => {
    const { user, dialog } = await openEditor();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    const pane = await screen.findByRole("region", { name: "Details of nas" });
    expect(pane).toHaveTextContent("Backups live here");
    expect(pane).toHaveTextContent("System SSH agent");
    await user.click(within(pane).getByRole("button", { name: "Close details" }));
    expect(screen.queryByRole("region", { name: "Details of nas" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show details of nas" }));
    expect(screen.getByRole("region", { name: "Details of nas" })).toBeInTheDocument();
  });
});

describe("interface size", () => {
  it("is applied, remembered, and kept within reason", async () => {
    const user = userEvent.setup();
    const client = new MockBackend();
    await client.createVault("Personal", "master-password");
    render(<App client={client} />);
    // With no hosts yet, the page offers each action once.
    expect(await screen.findAllByRole("button", { name: "New host" })).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "Appearance" }));
    await user.click(await screen.findByRole("tab", { name: "Interface" }));
    await user.click(screen.getByRole("radio", { name: "Large" }));
    expect(document.documentElement.style.getPropertyValue("--ui-scale")).toBe("1.15");
    expect(loadSettings().uiScale).toBe(1.15);
    expect(sanitizeSettings({ uiScale: 40 }).uiScale).toBe(1.5);
  });
});
