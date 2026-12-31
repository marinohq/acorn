import { describe, expect, it } from "vitest";
import { because, nearly, pieces, rank, search } from "./search";

const find = (query: string, ...names: string[]) => search(names, query, (n) => [n]);

describe("search", () => {
  it("ranks the beginning over a later word, over the middle of one, over abbreviations", () => {
    const names = ["a-rust-dev", "trusty", "rust-box", "r-u-s-t"];
    expect(find("rust", ...names)).toEqual(["rust-box", "a-rust-dev", "trusty", "r-u-s-t"]);
  });

  it("finds abbreviations made of the beginnings of words", () => {
    expect(find("ppp", "prod-pg-primary")).toHaveLength(1);
    expect(find("sk8", "staging-k8s-01")).toHaveLength(1);
    expect(find("drb", "dev-rust-box")).toHaveLength(1);
  });

  it("does not take scattered letters for a match", () => {
    // Regression: "dev-rust" listed every host in the palette.
    expect(find("dev-rust", "prod-pg-primary postgres 10.24.1.8 debian")).toEqual([]);
    expect(find("kube", "staging-cache admin 10.40.3.7 redis debian")).toEqual([]);
  });

  it("wants every word, in any order and any field", () => {
    const hosts = [
      ["web-1", "deploy@10.0.0.1", "nginx"],
      ["web-2", "deploy@10.0.0.2", "caddy"],
    ];
    expect(search(hosts, "caddy web", (h) => h)).toEqual([hosts[1]]);
    expect(search(hosts, "caddy db", (h) => h)).toEqual([]);
  });

  it("puts a match in the name above one elsewhere", () => {
    const rows = [
      ["alpha", "redis"],
      ["redis", "alpha"],
    ];
    expect(search(rows, "redis", (r) => r)[0]).toBe(rows[1]);
  });

  it("forgives one mistake, but only when nothing fits as typed", () => {
    expect(find("ubunut", "ubuntu", "debian")).toEqual(["ubuntu"]); // typos:ignore
    expect(find("swich", "switch", "router")).toEqual(["switch"]); // typos:ignore
    expect(find("cisco", "cisco", "disco", "cisca")).toEqual(["cisco"]);
    expect(find("abc", "abd")).toEqual([]); // typos:ignore
  });

  it("ignores case and accents, and keeps the order without a query", () => {
    expect(find("zurich", "Zürich")).toEqual(["Zürich"]);
    expect(find("ZÜR", "zurich")).toEqual(["zurich"]);
    expect(find("  ", "b", "a")).toEqual(["b", "a"]);
  });

  it("stays quick on a long line and a hostile query", () => {
    const from = performance.now();
    const lines = Array(200).fill(`${"a-".repeat(200)}b`);
    for (const q of [`${"a".repeat(60)}b`, `${"a".repeat(14)}bb`]) rank(lines, q, (t) => [t]);
    expect(performance.now() - from).toBeLessThan(1500);
  });
});

it("knows one wrong, missing, extra or swapped letter", () => {
  for (const [a, b] of [
    ["test", "tost"],
    ["tst", "test"], // typos:ignore
    ["teest", "test"], // typos:ignore
    ["tset", "test"], // typos:ignore
  ] as const)
    expect(nearly(a, b)).toBe(true);
  expect(nearly("tset", "tost")).toBe(false); // typos:ignore
});

it("marks what matched and leaves the text as it was", () => {
  const cut = pieces("Zürich-DB", "db zur");
  expect(cut.map((p) => p.text).join("")).toBe("Zürich-DB");
  expect(cut.filter((p) => p.hit).map((p) => p.text)).toEqual(["Zür", "DB"]);
  expect(pieces("plain", "")).toEqual([{ text: "plain", hit: false }]);
});

it("says what was found where the texts on screen don't show it", () => {
  const tags = ["proxmox", "debian"];
  expect(because("pro", ["pve-01", "root@10.0.0.1"], tags)).toEqual(["proxmox"]);
  // Only for the words that aren't on screen, and once.
  expect(because("pve deb debi", ["pve-01"], tags)).toEqual(["debian"]);
  expect(because("pve", ["pve-01"], ["pve"])).toEqual([]);
  expect(because("proxmxo", ["pve-01"], tags)).toEqual(["proxmox"]);
});
