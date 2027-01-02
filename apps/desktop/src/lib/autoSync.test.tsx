import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { BackendClient } from "../api/client";
import type { SyncResult } from "../types";
import { useAutoSync } from "./autoSync";

const same: SyncResult = {
  older: false,
  sent: 0,
  received: 0,
  conflicts: 0,
  ignoredFiles: 0,
  damagedFiles: [],
  passwordChanged: false,
  recoveryChanged: false,
  notWritten: null,
};
beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());
const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

function setup(first: Partial<SyncResult> = {}, folder: string | null = "/s") {
  const sync = vi.fn(async () => ({ ...same, ...first }));
  const client = { syncFolderNow: sync } as unknown as BackendClient;
  const onReceived = vi.fn();
  const notify = vi.fn();
  const view = renderHook(
    (p: { changed: number; folder: string | null }) =>
      useAutoSync({ client, onReceived, notify, ...p }),
    { initialProps: { changed: 0, folder } },
  );
  return { sync, onReceived, notify, ...view };
}

it("syncs at unlock, once after several changes, and every minute", async () => {
  const { sync, rerender, onReceived } = setup();
  await pass(0);
  expect(sync).toHaveBeenCalledTimes(1);
  expect(sync).toHaveBeenCalledWith("/s", false, false);
  await pass(20_000);
  const settled = sync.mock.calls.length;
  for (const changed of [1, 2, 3]) {
    rerender({ changed, folder: "/s" });
    await pass(1000);
  }
  expect(sync).toHaveBeenCalledTimes(settled);
  await pass(5000);
  expect(sync).toHaveBeenCalledTimes(settled + 1);
  await pass(60_000);
  expect(sync).toHaveBeenCalledTimes(settled + 2);
  expect(onReceived).not.toHaveBeenCalled();
});

it("does nothing while the vault is locked", async () => {
  const { sync, rerender } = setup({}, null);
  await pass(120_000);
  expect(sync).not.toHaveBeenCalled();
  rerender({ changed: 0, folder: "/s" });
  await pass(0);
  rerender({ changed: 0, folder: null });
  await pass(120_000);
  expect(sync).toHaveBeenCalledTimes(1);
});

it("never accepts a folder that went back in time", async () => {
  const { sync, notify, rerender } = setup({ older: true });
  await pass(0);
  rerender({ changed: 1, folder: "/s" });
  await pass(300_000);
  expect(sync).toHaveBeenCalledTimes(1);
  expect(notify).toHaveBeenCalledTimes(1);
});

it("shows what arrived, and complains once about a missing folder", async () => {
  const { sync, onReceived, notify } = setup({ received: 2 });
  await pass(0);
  expect(onReceived).toHaveBeenCalledTimes(1);
  sync.mockRejectedValue(new Error("not a folder"));
  await pass(200_000);
  expect(sync.mock.calls.length).toBeGreaterThan(3);
  expect(notify).toHaveBeenCalledTimes(1);
});

it("says so when another computer changed the master password", async () => {
  const { notify } = setup({ passwordChanged: true });
  await pass(0);
  expect(notify).toHaveBeenCalledWith(
    "The master password was changed on another computer. From now on, use the new one here too.",
    "keep",
  );
});

it("says nothing while a slow folder is still being read", async () => {
  const { sync, notify } = setup();
  sync.mockRejectedValue(new Error("a sync is still running"));
  await pass(130_000);
  expect(notify).not.toHaveBeenCalled();
});

it("mentions a damaged file once, and the next one when it comes", async () => {
  const { sync, notify } = setup({ ignoredFiles: 1, damagedFiles: ["a.item"] });
  await pass(0);
  expect(notify).toHaveBeenCalledTimes(1);
  expect(notify.mock.calls[0]?.[0]).toContain("a.item");
  await pass(60_000);
  expect(notify).toHaveBeenCalledTimes(1);
  sync.mockResolvedValue({ ...same, ignoredFiles: 2, damagedFiles: ["a.item", "b.item"] });
  await pass(60_000);
  expect(notify).toHaveBeenCalledTimes(2);
  expect(notify.mock.calls[1]?.[0]).toContain("skipped: b.item.");
});

it("says once that the file of a computer is missing, and again when it is one more", async () => {
  const { sync, notify } = setup({ missingComputers: 1 });
  await pass(0);
  expect(notify.mock.calls.map(([text]) => text)).toEqual([
    expect.stringContaining("A computer synced here before, and its file is missing"),
  ]);
  await pass(60_000);
  expect(notify).toHaveBeenCalledTimes(1);
  sync.mockResolvedValue({ ...same, missingComputers: 2 });
  await pass(60_000);
  expect(notify).toHaveBeenCalledTimes(2);
  expect(notify.mock.calls[1]?.[0]).toContain("2 computers");
});

it("says once that the folder can't be written, and again only after it worked", async () => {
  const { sync, notify } = setup({ passwordChanged: true, notWritten: "disk full" });
  const said = () => notify.mock.calls.filter(([text]) => text.includes("disk full")).length;
  await pass(0);
  expect(said()).toBe(1);
  await pass(60_000);
  expect(said()).toBe(1);
  sync.mockResolvedValueOnce(same);
  await pass(120_000);
  expect(said()).toBe(2);
});

it("stops when the server refuses the sign-in: repeating it can get the address blocked", async () => {
  const { sync, notify } = setup({ refused: "wrong password" });
  await pass(0);
  await pass(180_000);
  expect(sync).toHaveBeenCalledTimes(1);
  expect(notify).toHaveBeenCalledTimes(1);
  expect(notify.mock.calls[0]?.[0]).toMatch(/wrong password.*stopped/);
});
