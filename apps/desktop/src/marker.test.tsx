import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Segmented } from "./components/ui";

const cancel = vi.fn();
const animate = vi.fn(() => ({ cancel }) as unknown as Animation);
const measure = vi.fn();
beforeEach(() => {
  animate.mockClear();
  cancel.mockClear();
  document.documentElement.setAttribute("data-motion", "full");
  Element.prototype.animate = animate;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    measure();
    const n = this.closest("button")?.textContent === "Two" ? 1 : 0;
    return new DOMRect(n * 60, 0, 50 + n * 50, 20);
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  measure.mockReset();
  document.documentElement.removeAttribute("data-motion");
  delete (Element.prototype as Partial<Element>).animate;
});

function Choice() {
  const [value, setValue] = useState("1");
  const options = [
    { value: "1", label: "One" },
    { value: "2", label: "Two" },
  ];
  return <Segmented label="Pick" value={value} options={options} onChange={setValue} />;
}

it("a marker glides from the last choice, and measures nothing when a page opens", async () => {
  const { rerender } = render(<Choice />);
  rerender(<Choice />);
  // Measuring lays the whole page out again. With ten of these on a page, that was most of the wait.
  expect(measure).not.toHaveBeenCalled();

  await userEvent.click(screen.getByRole("radio", { name: "Two" }));
  expect(animate).toHaveBeenCalledOnce();
  expect((animate.mock.calls as unknown[][])[0]?.[0]).toEqual([
    { transform: "translate(-60px, 0px) scale(0.5, 1)" },
    { transform: "none" },
  ]);
});

// WebKitGTK keeps an animation that was cut off by removing its element, and the page with it.
it("a marker that goes away while it glides ends its animation", async () => {
  const { unmount } = render(<Choice />);
  await userEvent.click(screen.getByRole("radio", { name: "Two" }));
  expect(cancel).not.toHaveBeenCalled();
  unmount();
  expect(cancel).toHaveBeenCalledOnce();
});

// It glides across the other entries, and is a part of the new one: a click on Hosts right after
// a session opened went to Terminals.
it("a marker never takes a click meant for what it glides across", () => {
  const { container } = render(<Choice />);
  expect(container.querySelector("[aria-hidden=true]")).toHaveStyle({ pointerEvents: "none" });
});

it("stays still when motion is off", async () => {
  document.documentElement.setAttribute("data-motion", "off");
  render(<Choice />);
  await userEvent.click(screen.getByRole("radio", { name: "Two" }));
  expect(measure).not.toHaveBeenCalled();
  expect(animate).not.toHaveBeenCalled();
});

it("nothing in the app makes the animation library measure the page", () => {
  const sources = import.meta.glob<string>("./**/*.tsx", {
    query: "?raw",
    import: "default",
    eager: true,
  });
  for (const [path, text] of Object.entries(sources))
    if (!path.includes(".test.")) expect(text, path).not.toMatch(/layoutId|layout: "position"/);
});
