import type { Terminal } from "@xterm/xterm";
import { beforeEach, expect, it, vi } from "vitest";

const made = vi.hoisted(() => ({ with: [] as unknown[], disposed: 0 }));
vi.mock("@xterm/addon-image", () => ({
  ImageAddon: class {
    constructor(options: unknown) {
      made.with.push(options);
    }
    dispose() {
      made.disposed += 1;
    }
  },
}));

import { PICTURE_LIMITS, showPictures } from "./pictures";

const terminal = () =>
  ({ element: document.createElement("div"), loadAddon: vi.fn() }) as unknown as Terminal;
beforeEach(() => {
  made.with = [];
  made.disposed = 0;
});

it("shows pictures with limits, until it is turned off", async () => {
  const term = terminal();
  const stop = showPictures(term);
  await vi.waitFor(() => expect(term.loadAddon).toHaveBeenCalledOnce());
  expect(made.with).toEqual([PICTURE_LIMITS]);
  stop();
  expect(made.disposed).toBe(1);
});

it("leaves a terminal alone that closed while the code was fetched", async () => {
  const term = terminal();
  showPictures(term)();
  await import("@xterm/addon-image");
  await Promise.resolve();
  expect(term.loadAddon).not.toHaveBeenCalled();
});
