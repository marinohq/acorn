import { describe, expect, it } from "vitest";
import {
  arrange,
  dropPane,
  MAX_PANES,
  mapPanes,
  type PaneTree,
  paneIds,
  panesFrom,
  place,
  setRatio,
  showIn,
  splitPane,
  stepPane,
  swapPanes,
} from "./panes";

const abc = splitPane(splitPane("a", "a", "row", "b"), "b", "column", "c") as PaneTree;

describe("panels", () => {
  it("splits the chosen panel and leaves the others alone", () => {
    expect(paneIds(abc)).toEqual(["a", "b", "c"]);
    const { panes, seams } = place(abc);
    expect(panes.get("a")).toEqual({ x: 0, y: 0, w: 0.5, h: 1 });
    expect(panes.get("b")).toEqual({ x: 0.5, y: 0, w: 0.5, h: 0.5 });
    expect(panes.get("c")).toEqual({ x: 0.5, y: 0.5, w: 0.5, h: 0.5 });
    expect(seams.map((s) => [s.dir, s.path])).toEqual([
      ["row", ""],
      ["column", "b"],
    ]);
  });

  it("gives a closed panel's room to its neighbour", () => {
    expect(place(dropPane(abc, "b")).panes.get("c")).toEqual({ x: 0.5, y: 0, w: 0.5, h: 1 });
    expect(dropPane("a", "a")).toBeNull();
    expect(dropPane(abc, "nobody")).toEqual(abc);
  });

  it("never shows a session twice", () => {
    expect(splitPane(abc, "a", "row", "c")).toEqual(abc);
    expect(showIn(abc, "a", "c")).toEqual(abc);
    expect(paneIds(showIn(abc, "a", "d"))).toEqual(["d", "b", "c"]);
    expect(showIn(null, null, "d")).toBe("d");
  });

  it("uses another panel when the one to split is gone", () => {
    expect(paneIds(splitPane(abc, "closed", "row", "d"))).toEqual(["a", "b", "c", "d"]);
  });

  it("stops at the most panels it can show", () => {
    let tree: PaneTree | null = "0";
    for (let i = 1; i < 20; i++) tree = splitPane(tree, String(i - 1), "row", String(i));
    expect(paneIds(tree)).toHaveLength(MAX_PANES);
  });

  it("resizes one seam and keeps every panel usable", () => {
    const t = setRatio(abc, "b", 0.99);
    expect(place(t).panes.get("b")?.h).toBe(0.85);
    expect(place(t).panes.get("a")).toEqual({ x: 0, y: 0, w: 0.5, h: 1 });
  });

  it("moves and steps through panels", () => {
    expect(paneIds(swapPanes(abc, "a", "c"))).toEqual(["c", "b", "a"]);
    expect(stepPane(abc, "c", 1)).toBe("a");
    expect(stepPane(abc, "a", -1)).toBe("c");
  });

  it("arranges any number evenly", () => {
    const ids = ["a", "b", "c", "d", "e"];
    for (const kind of ["columns", "rows", "grid", "main"] as const) {
      const tree = arrange(ids, kind);
      expect(paneIds(tree)).toEqual(ids);
      const area = [...place(tree).panes.values()].reduce((n, b) => n + b.w * b.h, 0);
      expect(area).toBeCloseTo(1);
    }
    for (const b of place(arrange(ids, "columns")).panes.values()) expect(b.w).toBeCloseTo(0.2);
    expect(place(arrange(ids, "main")).panes.get("a")).toEqual({ x: 0, y: 0, w: 0.5, h: 1 });
  });

  it("reads a saved arrangement without trusting it", () => {
    const saved = JSON.parse(JSON.stringify(mapPanes(abc, (id) => "abc".indexOf(id))));
    expect(panesFrom(saved, 3)).toEqual(saved);
    expect(panesFrom(saved, 2)).toEqual({ dir: "row", ratio: 0.5, a: 0, b: 1 });
    expect(panesFrom({ dir: "row", ratio: "x", a: 0, b: 0 }, 3)).toBe(0);
    let deep: unknown = 0;
    for (let i = 0; i < 5000; i++) deep = { dir: "row", ratio: 0.5, a: deep, b: 1 };
    expect(() => panesFrom(deep, 3)).not.toThrow();
    expect(panesFrom("x", 3)).toBeNull();
  });
});
