import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { Modal } from "./components/ui";

it("a dialog starts at what there is to fill in, not at the cross that closes it", () => {
  render(
    <Modal title="Import" onClose={() => {}}>
      <input aria-label="File" />
    </Modal>,
  );
  expect(screen.getByLabelText("File")).toHaveFocus();
});
