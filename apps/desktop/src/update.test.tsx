import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import type { ComponentProps } from "react";
import { expect, it, vi } from "vitest";
import mainWindow from "../src-tauri/capabilities/default.json";
import { AboutPanel } from "./components/AboutPanel";
import { RELEASES } from "./lib/update";
import type { UpdateCloses, UpdateProgress, UpdateWay } from "./types";

/** A promise that the test settles when it wants to. */
function later<T>() {
  let done: (value: T) => void = () => {};
  let fail: (why: unknown) => void = () => {};
  const promise = new Promise<T>((yes, no) => {
    done = yes;
    fail = no;
  });
  return { promise, done, fail };
}

/** In the part of the window where the app shows it. */
const open = (client: ComponentProps<typeof AboutPanel>["client"]) =>
  render(
    <main>
      <AboutPanel notify={vi.fn()} client={client} />
    </main>,
  );

function setUp(way: UpdateWay = "itself", closes: Partial<UpdateCloses> = {}) {
  const look = later<string | null>();
  const download = later<boolean>();
  const install = later<void>();
  let onProgress: (p: UpdateProgress) => void = () => {};
  const client = {
    updateWay: vi.fn(async () => way),
    updateLook: vi.fn(() => look.promise),
    updateDownload: vi.fn((tell: (p: UpdateProgress) => void) => {
      onProgress = tell;
      return download.promise;
    }),
    updateStop: vi.fn(async () => {}),
    updateCloses: vi.fn(async () => ({
      sessions: 0,
      tunnels: 0,
      otherWindows: false,
      ...closes,
    })),
    updateInstall: vi.fn(() => install.promise),
    openLink: vi.fn(async () => {}),
  };
  const view = open(client);
  const tell = (p: UpdateProgress) => act(() => onProgress(p));
  return { client, look, download, install, tell, view, user: userEvent.setup() };
}

const button = (name: string) => screen.findByRole("button", { name });
const accessible = async () => expect((await axe.run(document.body)).violations).toEqual([]);

it("asks nobody until the button is pressed", async () => {
  const { client, look, user } = setUp();
  const ask = await button("Look for an update");
  await accessible();
  expect(client.updateLook).not.toHaveBeenCalled();

  await user.click(ask);
  expect(await button("Looking…")).toHaveFocus();
  expect(screen.getByRole("status")).toHaveTextContent("Looking for an update");
  await user.click(await button("Looking…"));
  expect(client.updateLook).toHaveBeenCalledOnce();
  await accessible();

  look.done(null);
  await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("nothing newer"));
  expect(await button("Look for an update")).toHaveFocus();
  await accessible();
});

it("only links to the releases in a build that can't check updates", async () => {
  const { client, user } = setUp("never");
  await user.click(await button("Open releases page"));
  expect(client.openLink).toHaveBeenCalledWith(RELEASES);
  expect(screen.queryByRole("button", { name: /update/ })).toBeNull();
  await accessible();
});

it("sends people with a package to the releases, and never downloads there", async () => {
  const { client, look, user } = setUp("by_hand");
  await user.click(await button("Look for an update"));
  look.done("0.2.0");
  expect(
    await screen.findByText("Acorn 0.2.0 is available", { selector: ".set-text span" }),
  ).toBeVisible();
  expect(screen.getByText(/can't replace itself/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Download" })).toBeNull();
  await user.click(await button("Open releases page"));
  expect(client.openLink).toHaveBeenCalledWith(RELEASES);
  await accessible();
});

it("downloads, says what will close, and restarts only after a yes", async () => {
  const s = setUp("itself", { sessions: 3, tunnels: 1 });
  const { client, user } = s;
  await user.click(await button("Look for an update"));
  s.look.done("0.2.0");
  await user.click(await button("Download"));
  await accessible();
  s.tell({ done: 1024 * 1024, total: null });
  expect(await screen.findByText("1.0 MB")).toBeVisible();
  s.tell({ done: 1024 * 1024, total: 4 * 1024 * 1024 });
  expect(await screen.findByText("1.0 MB of 4.0 MB")).toBeVisible();
  expect(screen.getByRole("progressbar")).toHaveAttribute("value", String(1024 * 1024));
  await accessible();

  // Stop goes away with the download. The keyboard must not lose its place.
  const stop = await button("Stop");
  stop.focus();
  s.tell({ done: 2 * 1024 * 1024, total: 4 * 1024 * 1024 });
  expect(await screen.findByText("2.0 MB of 4.0 MB")).toBeVisible();
  expect(stop).toHaveFocus();

  // It goes on while the user looks at another page.
  s.view.unmount();
  s.download.done(true);
  open(client);
  await user.click(await button("Install and restart…"));
  const dialog = await screen.findByRole("alertdialog", { name: "Install Acorn 0.2.0?" });
  expect(dialog).toHaveTextContent("closes 3 open sessions and 1 open tunnel");
  await accessible();
  await user.click(await button("Cancel"));
  expect(client.updateInstall).not.toHaveBeenCalled();

  await user.click(await button("Install and restart…"));
  await user.click(await button("Install and restart"));
  expect(client.updateInstall).toHaveBeenCalledOnce();
  await button("Installing…");
  await accessible();

  s.install.fail("The disk is full.");
  expect(await screen.findByRole("alert")).toHaveTextContent("The disk is full.");
  await button("Install and restart…");
  await button("Open releases page");
  await accessible();
});

it("stops a download", async () => {
  const s = setUp();
  await s.user.click(await button("Look for an update"));
  s.look.done("0.2.0");
  await s.user.click(await button("Download"));
  await s.user.click(await button("Stop"));
  expect(s.client.updateStop).toHaveBeenCalledOnce();
  s.download.done(false);
  await button("Download");
  expect(screen.queryByRole("alert")).toBeNull();
});

it("says why it failed, and lets people try again", async () => {
  const offline = setUp();
  await offline.user.click(await button("Look for an update"));
  offline.look.fail("GitHub could not be reached. Are you online?");
  expect(await screen.findByRole("alert")).toHaveTextContent("Are you online?");
  await button("Look for an update");
  await accessible();
  offline.view.unmount();

  const forged = setUp();
  await forged.user.click(await button("Look for an update"));
  forged.look.done("0.2.0");
  await forged.user.click(await button("Download"));
  forged.download.fail("Acorn threw it away.");
  expect(await screen.findByRole("alert")).toHaveTextContent("Acorn threw it away.");
  expect(screen.queryByRole("button", { name: /Install/ })).toBeNull();
  await button("Download");
});

it("waits for the window of another vault", async () => {
  const s = setUp("itself", { otherWindows: true });
  await s.user.click(await button("Look for an update"));
  s.look.done("0.2.0");
  await s.user.click(await button("Download"));
  s.download.done(true);
  await s.user.click(await button("Install and restart…"));
  expect(await screen.findByRole("alertdialog")).toHaveTextContent(
    "Acorn is open in another window or terminal",
  );
  expect(await button("Install and restart")).toBeDisabled();
});

it("says so when it can't tell whether Acorn is open elsewhere", async () => {
  const s = setUp("itself", { otherWindows: null });
  await s.user.click(await button("Look for an update"));
  s.look.done("0.2.0");
  await s.user.click(await button("Download"));
  (await button("Stop")).focus();
  s.download.done(true);
  const install = await button("Install and restart…");
  expect(install, "the Stop button is gone").toHaveFocus();
  await s.user.click(install);
  expect(await screen.findByRole("alertdialog")).toHaveTextContent("can't tell whether it is open");
  expect(await button("Install and restart")).toBeEnabled();
});

it("gives the page no way around our own commands", () => {
  expect(JSON.stringify(mainWindow.permissions)).not.toContain("updater");
});
