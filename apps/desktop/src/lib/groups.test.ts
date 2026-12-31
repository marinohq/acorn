// The same cases as in crates/core-store/src/inherit.rs, which decides how hosts connect.
import { expect, it } from "vitest";
import type { CredentialSummary, GroupSummary, HostSummary } from "../types";
import { completeHosts } from "./groups";

const host = (id: string, over: Partial<HostSummary> = {}): HostSummary => ({
  id,
  revision: 1,
  label: id,
  hostname: id,
  port: 22,
  username: null,
  groupId: "g",
  tags: [],
  environment: "none",
  credentialId: null,
  notes: null,
  ...over,
});
const group = (id: string, over: Partial<GroupSummary> = {}): GroupSummary => ({
  id,
  revision: 1,
  label: id,
  parentId: null,
  username: null,
  credentialId: null,
  jumpHosts: [],
  ...over,
});
const KEYS: CredentialSummary[] = [
  { revision: 1, id: "key", label: "key", username: null, method: "password" },
  { revision: 1, id: "named", label: "named", username: "key-user", method: "password" },
];
const of = (id: string, hosts: HostSummary[], groups: GroupSummary[]) => {
  const h = completeHosts(hosts, groups, KEYS).find((x) => x.id === id);
  return [h?.username, h?.credentialId, h?.jumpHosts ?? []];
};

it("gives a host what it does not say itself", () => {
  const groups = [group("g", { username: "deploy", credentialId: "key", jumpHosts: ["jump"] })];
  expect(of("a", [host("a")], groups)).toEqual(["deploy", "key", ["jump"]]);
  const own = host("a", { username: "ada", credentialId: "own", jumpHosts: ["mine"] });
  expect(of("a", [own], groups)).toEqual(["ada", "own", ["mine"]]);
  const outside = host("a", { groupId: null });
  expect(completeHosts([outside], groups, KEYS)[0]).toBe(outside);
});

it("takes the nearest group first, and ends when groups go in a circle", () => {
  const groups = [
    group("g", { parentId: "outer", username: "deploy" }),
    group("outer", { parentId: "g", username: "root", credentialId: "key" }),
  ];
  expect(of("a", [host("a")], groups)).toEqual(["deploy", "key", []]);
});

it("does not let the credential of a group overrule the username of the host", () => {
  const groups = [group("g", { username: "deploy", credentialId: "named" })];
  expect(of("a", [host("a", { username: "ada" })], groups)[0]).toBe("ada");
  expect(of("a", [host("a")], groups)[0]).toBe("key-user");
  expect(of("a", [host("a", { username: "ada", credentialId: "named" })], [group("g")])[0]).toBe(
    "key-user",
  );
});

it("does not lead into a group through itself", () => {
  const groups = [group("g", { jumpHosts: ["inner"] })];
  const hosts = [host("web"), host("inner", { jumpHosts: ["outer"] }), host("outer")];
  expect(of("web", hosts, groups)[2]).toEqual(["inner"]);
  expect(of("inner", hosts, groups)[2]).toEqual(["outer"]);
  expect(of("outer", hosts, groups)[2]).toEqual([]);
});
