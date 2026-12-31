import { afterEach, expect, it, vi } from "vitest";
import { play } from "./play";

afterEach(() => {
  delete (Element.prototype as Partial<Element>).animate;
});

it("lets go of an animation that has ended, or WebKitGTK keeps it and its element for good", async () => {
  let end = () => {};
  const cancel = vi.fn();
  const finished = new Promise<void>((done) => {
    end = done;
  });
  Element.prototype.animate = vi.fn(() => ({ finished, cancel }) as unknown as Animation);
  play(document.body, [{ opacity: 0 }, { opacity: 1 }], { duration: 10 });
  await Promise.resolve();
  expect(cancel, "still running").not.toHaveBeenCalled();
  end();
  await finished;
  await Promise.resolve();
  expect(cancel).toHaveBeenCalledTimes(1);
});

it("is the only place that animates by script", () => {
  const sources = import.meta.glob<string>(["../**/*.{ts,tsx}", "!../**/*.test.*", "!./play.ts"], {
    query: "?raw",
    import: "default",
    eager: true,
  });
  expect(Object.keys(sources).length).toBeGreaterThan(50);
  for (const [file, text] of Object.entries(sources))
    expect(/\.animate\(/.test(text), `${file}: use play()`).toBe(false);
});
