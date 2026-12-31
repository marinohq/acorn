import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { BackendClient } from "./api/client";
import { useFonts } from "./components/FontPicker";

afterEach(() => vi.useRealTimers());

it("installed fonts are read once, and again when the list is old or failed", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  const hack = [{ family: "Hack", monospace: true }];
  const systemFonts = vi.fn(async () => hack);
  const client = { systemFonts } as unknown as BackendClient;
  const visit = async () => {
    const page = renderHook(() => useFonts(client));
    await act(async () => {});
    page.unmount();
    return page.result.current.installed;
  };
  expect(await visit()).toEqual(hack);
  expect(await visit()).toEqual(hack);
  expect(systemFonts).toHaveBeenCalledOnce();

  // Somebody may have installed one meanwhile.
  vi.setSystemTime(Date.now() + 61_000);
  systemFonts.mockRejectedValueOnce(new Error("busy"));
  expect(await visit()).toEqual([]);
  expect(await visit()).toEqual(hack);
  expect(systemFonts).toHaveBeenCalledTimes(3);
});
