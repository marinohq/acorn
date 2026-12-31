import { describe, expect, it } from "vitest";
import { usesOverlayTitleBar } from "./platform";

describe("usesOverlayTitleBar", () => {
  it("is on only for the macOS desktop app", () => {
    const tauri = { __TAURI_INTERNALS__: {} };
    expect(usesOverlayTitleBar(tauri, true)).toBe(true);
    expect(usesOverlayTitleBar(tauri, false)).toBe(false); // Windows/Linux keep native frames
    expect(usesOverlayTitleBar({}, true)).toBe(false); // browser preview on a Mac
  });
});
