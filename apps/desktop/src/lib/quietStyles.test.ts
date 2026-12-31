import { expect, it, vi } from "vitest";
import { quietStyles } from "./quietStyles";

it("writes a stylesheet only when its text is another one", () => {
  const write = vi.spyOn(Node.prototype, "textContent", "set");
  const style = quietStyles(() => document.createElement("style"));
  for (const text of ["a{}", "a{}", "b{}", "b{}", "a{}"]) style.textContent = text;
  expect(write.mock.calls.flat()).toEqual(["a{}", "b{}", "a{}"]);
  expect(style.textContent).toBe("a{}");
  write.mockRestore();
});

it("leaves everything else alone, also after a mistake", () => {
  const own = document.createElement;
  expect(quietStyles(() => document.createElement("div")).tagName).toBe("DIV");
  expect(() =>
    quietStyles(() => {
      throw new Error("no");
    }),
  ).toThrow("no");
  expect(document.createElement).toBe(own);
});
