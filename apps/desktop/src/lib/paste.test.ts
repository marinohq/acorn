import { expect, it } from "vitest";
import { danger, holdBack } from "./danger";
import { cleanPaste } from "./paste";

it("takes out what a page can hide in copied text to end the paste early", () => {
  expect(cleanPaste("ls\x1b[201~; reboot\n")).toBe("ls[201~; reboot\n");
  expect(cleanPaste("ls\x9b201~\x00\x07\x7f\x03")).toBe("ls201~");
});

it("leaves ordinary text as it is", () => {
  const text = "if true; then\r\n\techo 'größer → 日本語 🐌'\nfi\n";
  expect(cleanPaste(text)).toBe(text);
});

it("looks for dangerous commands behind a paste that ends early", () => {
  const [from, to] = ["\x1b[200~", "\x1b[201~"];
  expect(danger("reboot")).not.toBeNull();
  expect(holdBack(`${from}reboot\r${to}`, "", "")).toBeNull();
  expect(holdBack(`${from}ls${to}\rreboot\r${to}`, "", "")).not.toBeNull();
});
