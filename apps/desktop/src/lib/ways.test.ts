import { expect, it } from "vitest";
import type { GroupSummary, HostSummary } from "../types";
import { loadUiPrefs } from "./settings";
import { LOST, legsOf, NOT_KNOWN, stopAsking, whereItBroke, whyBroken } from "./trip";
import { jumpsOf, waysOf } from "./ways";

const host = (id: string, more: Partial<HostSummary> = {}): HostSummary => ({
  id,
  revision: 1,
  label: id,
  hostname: `${id}.lan`,
  port: 22,
  username: null,
  groupId: null,
  tags: [],
  environment: "none",
  credentialId: null,
  notes: null,
  ...more,
});
const group = (id: string): GroupSummary => ({
  id,
  revision: 1,
  label: id,
  parentId: null,
  username: null,
  credentialId: null,
  jumpHosts: [],
});

it("sorts servers by the way that leads to them", () => {
  const all = [
    host("gate", { groupId: "shop" }),
    host("api", { jumpHosts: ["gate"], groupId: "shop" }),
    host("db", { jumpHosts: ["gate"], groupId: "shop" }),
    host("deep", { jumpHosts: ["gate", "gone"] }),
    host("onion", { proxy: "socks5://127.0.0.1:9050" }),
    host("box"),
  ];
  const ways = waysOf(all, all, [group("shop")]);
  expect(ways.map((w) => [w.kind, w.label, w.hosts.map((h) => h.id)])).toEqual([
    ["jump", "gate", ["api", "db"]],
    ["jump", "gate → Deleted host", ["deep"]],
    ["proxy", "127.0.0.1:9050", ["onion"]],
    ["group", "shop", ["gate"]],
    ["direct", "Straight there", ["box"]],
  ]);
  expect(ways[0]?.group?.id, "all of them are in it").toBe("shop");
  expect(new Set(ways.map((w) => w.id)).size).toBe(ways.length);
});

it("a proxy's name and password never reach the map", () => {
  const h = host("a", { proxy: "http://me:secret@proxy.lan:3128" });
  expect(waysOf([h], [h], [])[0]?.label).toBe("proxy.lan:3128");
});

it("only somebody new starts with the map", () => {
  const store = (v: string | null) => ({ getItem: () => v }) as unknown as Storage;
  expect(loadUiPrefs(store(null)).hostsLayout).toBe("map");
  expect(loadUiPrefs(store("{}")).hostsLayout, "saved before there was a choice").toBe("list");
  for (const l of ["list", "grid", "map"])
    expect(loadUiPrefs(store(JSON.stringify({ hostsLayout: l }))).hostsLayout).toBe(l);
});

const stops = [
  { label: "gate", hostname: "gate.lan", port: 22 },
  { label: "inner", hostname: "inner.lan", port: 22 },
  { label: "db", hostname: "db.lan", port: 22 },
];

it("knows which stop asks", () => {
  expect(stopAsking(stops, { hostname: "inner.lan", port: 22, isJumpHost: true })).toBe(1);
  expect(stopAsking(stops, { hostname: "inner.lan", port: 2222, isJumpHost: true })).toBeNull();
  expect(stopAsking(stops, { hostname: "anything", port: 1, isJumpHost: false })).toBe(2);
  expect(stopAsking(stops, { hostname: "db.lan", port: 22 })).toBe(2);
});

it("names the stop that broke only when that is known", () => {
  const names = stops.map((s) => s.label);
  expect(whereItBroke(3, 0, undefined)).toEqual(NOT_KNOWN);
  expect(whyBroken(names, NOT_KNOWN)).toMatch(/can't tell at which stop/);
  expect(whereItBroke(3, 1, undefined)).toEqual({ at: null, answered: 1 });
  expect(whyBroken(names, { at: null, answered: 1 })).toMatch(/^gate answered\..*can't tell/);
  expect(whereItBroke(3, 3, undefined), "the last one asked for a password").toEqual({
    at: 2,
    answered: 2,
  });
  expect(whereItBroke(3, 0, 1)).toEqual({ at: 1, answered: 1 });
  expect(whyBroken(names, { at: 1, answered: 1 })).toBe("gate answered. It stopped at inner.");
  expect(whyBroken(names, { at: 2, answered: 2 })).toBe(
    "gate and inner answered. It stopped at db.",
  );
  expect(whereItBroke(3, 0, 9), "nonsense isn't believed").toEqual(NOT_KNOWN);
  expect(whereItBroke(1, 0, undefined), "there is only one line").toEqual({ at: 0, answered: 0 });
  expect(whyBroken(names, LOST), "nobody says where").toBe("The connection was lost.");
  expect(legsOf(3, { at: 1, answered: 1 })).toEqual(["done", "gap", "beyond"]);
  expect(legsOf(3, { at: null, answered: 1 })).toEqual(["done", "unsure", "unsure"]);
});

it("follows the jump hosts of jump hosts, in the order they are connected", () => {
  // As `collect_jump_hops` in src-tauri: what comes first on the wire comes first here.
  const all = [
    host("outer"),
    host("inner", { jumpHosts: ["outer"] }),
    host("other"),
    host("app", { jumpHosts: ["inner", "other"] }),
  ];
  const byId = new Map(all.map((h) => [h.id, h]));
  expect(jumpsOf(byId.get("app") as HostSummary, byId)).toEqual(["outer", "inner", "other"]);
  expect(jumpsOf(byId.get("outer") as HostSummary, byId)).toEqual([]);
  expect(waysOf(all, all, []).find((w) => w.hosts.some((h) => h.id === "app"))?.stops).toBe(3);
});

it("ends when jump hosts lead in a circle, and keeps deleted ones", () => {
  const all = [host("a", { jumpHosts: ["b", "gone"] }), host("b", { jumpHosts: ["a"] })];
  const byId = new Map(all.map((h) => [h.id, h]));
  expect(jumpsOf(all[0] as HostSummary, byId)).toEqual(["b", "gone"]);
});
