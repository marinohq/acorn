import { expect, it } from "vitest";
import type { SessionTabState } from "../components/TerminalTab";
import { fullName, nextNumber } from "./sessions";

const tab = (id: string, number?: number, more = {}) =>
  ({ id, title: "web", hostId: "h", number, ...more }) as SessionTabState;

it("keeps a session's number while others close, and gives a free one to the next", () => {
  expect(nextNumber([], tab("a"))).toBe(1);
  expect(nextNumber([tab("a", 1), tab("b", 2)], tab("c"))).toBe(3);
  expect(nextNumber([tab("b", 2)], tab("c"))).toBe(1);
  expect(nextNumber([tab("x", 1, { hostId: "other" })], tab("c"))).toBe(1);
});

it("tells the sessions of one server apart", () => {
  const [a, b] = [tab("a", 1), tab("b", 2)];
  expect(fullName(a, [a])).toBe("web");
  expect(fullName(b, [a, b])).toBe("web, Session 2");
  expect(fullName(tab("c", 3, { customTitle: "logs" }), [a, b])).toBe("web, logs");
});
