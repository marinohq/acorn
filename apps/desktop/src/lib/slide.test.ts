import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { slideSidebar } from "./motion";

let end: () => void = () => {};
beforeEach(() => {
  document.documentElement.setAttribute("data-motion", "full");
  Element.prototype.animate = vi.fn(() => ({
    finished: new Promise<void>((r) => (end = r)),
    cancel: () => {},
  })) as never;
  document.body.innerHTML = `<div id="shell"><div class="sidebar"><nav class="rail"></nav><aside class="tree"></aside></div></div>`;
});
afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
  delete (Element.prototype as Partial<Element>).animate;
  document.body.innerHTML = "";
});
const shell = () => document.getElementById("shell") as HTMLElement;

it("slides the sidebar itself away, not a copy that has to be built", async () => {
  const bar = shell().querySelector(".sidebar");
  slideSidebar(shell(), () => bar?.remove());
  const picture = shell().querySelector<HTMLElement>(".sidebar-picture");
  expect(picture).toBe(bar);
  expect(picture?.getAttribute("aria-hidden")).toBe("true");
  expect(picture?.inert).toBe(true);
  end();
  await vi.waitFor(() => expect(shell().querySelector(".sidebar-picture")).toBeNull());
});

it("leaves the icons where they are when only the list goes", async () => {
  const bar = shell().querySelector(".sidebar");
  const tree = shell().querySelector(".tree");
  slideSidebar(shell(), () => tree?.remove());
  const picture = shell().querySelector(".sidebar-picture");
  expect(picture).not.toBe(bar);
  expect(picture?.querySelector(".tree")).toBe(tree);
  expect(picture?.querySelector(".rail")).not.toBeNull();
  expect(bar?.querySelector(".rail")).not.toBeNull();
  end();
  await vi.waitFor(() => expect(shell().querySelector(".sidebar-picture")).toBeNull());
  expect(bar?.isConnected).toBe(true);
});
