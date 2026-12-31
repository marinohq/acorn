import { render, screen } from "@testing-library/react";
import { StrictMode } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { Form } from "./components/Form";
import { Modal } from "./components/ui";
import { leave } from "./lib/motion";

afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
  delete (Element.prototype as Partial<Element>).animate;
});

const Page = ({ alone = false }) =>
  alone ? (
    <Form aria-label="Go" />
  ) : (
    <main>
      <p>A page</p>
      <Form aria-label="Go">
        <input aria-label="Name" />
      </Form>
    </main>
  );

// WebKitGTK never frees a form that was removed together with its page, nor the page.
it("a form leaves its page before the page is removed", () => {
  const { unmount } = render(<Page />);
  const page = screen.getByRole("main");
  const remove = vi.spyOn(Node.prototype, "removeChild");
  let withForm: boolean | undefined;
  remove.mockImplementation(function (this: Node, child: Node) {
    if (child === page) withForm = page.querySelector("form") !== null;
    child.parentNode === this && (child as Element).remove();
    return child as never;
  });
  unmount();
  remove.mockRestore();
  expect(withForm).toBe(false);
});

it("a form can be all that is removed, and survives being mounted twice", () => {
  const alone = render(<Page alone />);
  alone.unmount();
  render(
    <StrictMode>
      <Page />
    </StrictMode>,
  );
  expect(screen.getByRole("form", { name: "Go" })).toContainElement(screen.getByLabelText("Name"));
});

it("a closing dialog still shows what was in its form while it fades", async () => {
  document.documentElement.setAttribute("data-motion", "full");
  Element.prototype.animate = () => ({ finished: new Promise(() => {}) }) as unknown as Animation;
  const { unmount } = render(
    <Modal title="Rename" onClose={() => {}}>
      <Form className="form-stack">
        <p>New name</p>
      </Form>
    </Modal>,
  );
  unmount();
  await vi.waitFor(() => expect(document.querySelector(".is-leaving")).not.toBeNull());
  const picture = document.querySelector(".is-leaving");
  expect(picture?.querySelector(".form-stack")).toHaveTextContent("New name");
  picture?.remove();
});

it("the picture of a dialog that leaves lets go of its form, too", async () => {
  document.documentElement.setAttribute("data-motion", "full");
  Element.prototype.animate = () => ({ finished: Promise.resolve() }) as unknown as Animation;
  const dialog = document.createElement("div");
  dialog.innerHTML = '<div class="modal"><form></form></div>';
  leave(dialog);
  const picture = document.querySelector(".is-leaving");
  expect(picture?.querySelector("form")).not.toBeNull();
  await vi.waitFor(() => expect(picture?.isConnected).toBe(false));
  expect(picture?.querySelector("form")).toBeNull();
});

it("no page uses a bare form", () => {
  const sources = import.meta.glob<string>("./**/*.tsx", {
    query: "?raw",
    import: "default",
    eager: true,
  });
  for (const [path, text] of Object.entries(sources))
    if (!path.includes(".test.") && !path.endsWith("/Form.tsx"))
      expect(text, `${path}: use Form`).not.toMatch(/<form[\s>]/);
});
