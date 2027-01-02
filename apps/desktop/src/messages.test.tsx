import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { ToastRegion, useToasts } from "./components/Toasts";
import css from "./styles/app.css?raw";

afterEach(() => vi.restoreAllMocks());

function Page() {
  const { toasts, notify, dismiss } = useToasts();
  return (
    <>
      <button type="button" onClick={() => notify("Saved web", "success")}>
        Short
      </button>
      <button type="button" onClick={() => notify("Refused", "error")}>
        Short error
      </button>
      <button type="button" onClick={() => notify(`Refused: ${"why ".repeat(30)}`, "error")}>
        Long error
      </button>
      <button
        type="button"
        onClick={() => notify("Your version is in", "keep", { path: "/data/edits/1/q4.txt" })}
      >
        Long
      </button>
      <ToastRegion toasts={toasts} onDismiss={dismiss} />
    </>
  );
}
const strip = () => document.documentElement.style.getPropertyValue("--strip");

it("a message that takes room reserves it, and gives it back", () => {
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(44);
  render(<Page />);
  fireEvent.click(screen.getByText("Short"));
  expect(screen.getByRole("status")).toHaveTextContent("Saved web");
  expect(strip()).toBe("");
  fireEvent.click(screen.getByText("Long"));
  expect(strip()).toBe("44px");
  // The whole path can be read and copied, however little of it fits.
  expect(screen.getByRole("alert")).toHaveTextContent("Your version is in /data/edits/1/q4.txt");
  expect(screen.getByRole("button", { name: "Copy path" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Dismiss notification" }));
  expect(strip()).toBe("");
});

it("a message that leaves by itself reserves nothing; one that needs reading stays", () => {
  vi.useFakeTimers();
  render(<Page />);
  fireEvent.click(screen.getByText("Short error"));
  expect(screen.getByRole("alert")).toHaveTextContent("Refused");
  expect(strip()).toBe("");
  act(() => vi.advanceTimersByTime(60_000));
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(screen.getByText("Long error"));
  act(() => vi.advanceTimersByTime(60_000));
  expect(screen.getByRole("alert")).toHaveTextContent("why");
  vi.useRealTimers();
});

it("everything that fills the window ends above the messages", () => {
  for (const part of [
    ".sidebar > .tree",
    '[data-panels="glass"] .tree',
    ".overlay",
    ".auth",
    ".blocking-pane",
  ]) {
    const at = part.replace(/[.[\]]/g, "\\$&");
    const rule = new RegExp(`\\n${at} \\{[^}]*\\}`).exec(css)?.[0];
    expect(rule, part).toContain("var(--strip, 0px)");
  }
});

// A message right after unlocking moved the icons by its height: a click on one opened the next.
it("the icons at the side stay where they are", () => {
  expect(/\n\.shell \{[^}]*\}/.exec(css)?.[0]).toMatch(/height: 100vh;/);
  expect(/\n\.rail \{[^}]*\}/.exec(css)?.[0]).not.toContain("--strip");
});

it("messages cover the icons too when a dialog or a warning does", () => {
  const beside = /\nbody(\S.*) \.toasts \{\n {2}left/.exec(css)?.[1] ?? "";
  const show = (html: string) => {
    document.body.innerHTML = html;
    return document.body.matches(`body${beside}`);
  };
  const icons = '<div class="sidebar"><nav class="rail"></nav></div>';
  expect(show(icons)).toBe(true);
  for (const over of ["overlay", "blocking-pane"])
    expect(show(`${icons}<div class="${over}"></div>`), over).toBe(false);
  for (const not of ["is-peek", "is-leaving"])
    expect(show(icons.replace("sidebar", `sidebar ${not}`)), not).toBe(false);
  document.body.innerHTML = "";
});
