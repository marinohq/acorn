import { describe, expect, it } from "vitest";
import { formatAgo, HOST_COLORS } from "./hostColor";
import { loadUiPrefs } from "./settings";

const MIN = 60_000;
const NOW = Date.UTC(2026, 11, 16, 12, 0, 0);

describe("formatAgo", () => {
  it("reads like a person would say it", () => {
    expect(formatAgo(NOW - 20_000, NOW)).toBe("Just now");
    expect(formatAgo(NOW - 5 * MIN, NOW)).toBe("5 min ago");
    expect(formatAgo(NOW - 3 * 60 * MIN, NOW)).toBe("3 h ago");
    expect(formatAgo(NOW - 26 * 60 * MIN, NOW)).toBe("Yesterday");
    expect(formatAgo(NOW - 4 * 24 * 60 * MIN, NOW)).toBe("4 days ago");
  });
  it("falls back to a date for old connections and clock skew", () => {
    expect(formatAgo(Date.UTC(2026, 9, 2), NOW)).toMatch(/Oct/);
    expect(formatAgo(NOW + 10 * MIN, NOW)).toBe("Just now");
  });
});

describe("host colour and last-connected prefs", () => {
  function storage(value: unknown): Storage {
    const data = new Map([["acorn.ui.v1", JSON.stringify(value)]]);
    return {
      getItem: (k: string) => data.get(k) ?? null,
      setItem: () => {},
      removeItem: () => {},
      clear: () => {},
      key: () => null,
      length: data.size,
    };
  }

  it("keeps only known colours and numeric timestamps", () => {
    const prefs = loadUiPrefs(
      storage({
        hostColors: { a: "blue", b: "url(javascript:alert(1))", c: 7 },
        lastConnected: { a: 1_700_000_000_000, b: "yesterday", c: -5 },
      }),
    );
    expect(prefs.hostColors).toEqual({ a: "blue" });
    expect(prefs.lastConnected).toEqual({ a: 1_700_000_000_000 });
  });

  it("offers a small named palette, not free-form colours", () => {
    expect(HOST_COLORS.length).toBeGreaterThanOrEqual(6);
    for (const c of HOST_COLORS) expect(c.key).toMatch(/^[a-z]+$/);
  });
});
