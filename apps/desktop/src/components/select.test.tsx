import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { Select } from "./Select";
import { Modal } from "./ui";

const FRUIT = [
  { value: "", label: "None" },
  { value: "apple", label: "Apple" },
  { value: "banana", label: "Banana", note: "yellow" },
  { value: "blueberry", label: "Blueberry" },
];

function Fruit({
  options = FRUIT,
  onPick = () => {},
}: {
  options?: typeof FRUIT;
  onPick?: (v: string) => void;
}) {
  const [value, setValue] = useState("");
  return (
    <Select
      label="Fruit"
      value={value}
      options={options}
      onChange={(v) => {
        setValue(v);
        onPick(v);
      }}
    />
  );
}
const box = () => screen.getByRole("combobox", { name: "Fruit" });

describe("Select", () => {
  it("is picked from with the mouse and says what it is", async () => {
    const user = userEvent.setup();
    const { container } = render(<Fruit />);
    expect(box()).toHaveTextContent("None");
    await user.click(box());
    expect(
      (await axe.run(document.body, { rules: { region: { enabled: false } } })).violations,
    ).toEqual([]);
    await user.click(screen.getByRole("option", { name: /Banana/ }));
    expect(box()).toHaveTextContent("Banana");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect((await axe.run(container)).violations).toEqual([]);
  });

  it("works by keyboard: arrows, Home, End, typing, Enter", async () => {
    const user = userEvent.setup();
    render(<Fruit />);
    await user.tab();
    await user.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    expect(box()).toHaveTextContent("Apple");
    await user.keyboard("{Enter}{End}{Enter}");
    expect(box()).toHaveTextContent("Blueberry");
    await user.keyboard("{Enter}{Home}{Enter}");
    expect(box()).toHaveTextContent("None");
    await user.keyboard("bl{Enter}");
    expect(box()).toHaveTextContent("Blueberry");
  });

  it("filters a long list, by note too", async () => {
    const user = userEvent.setup();
    const many = Array.from({ length: 30 }, (_, i) => ({
      value: `v${i}`,
      label: `Host ${i}`,
      note: `10.0.0.${i}`,
    }));
    render(<Fruit options={many} />);
    await user.click(box());
    await user.keyboard("0.17");
    expect(screen.getAllByRole("option")).toHaveLength(1);
    await user.keyboard("{Enter}");
    expect(box()).toHaveTextContent("Host 17");
    await user.click(box());
    await user.keyboard("zzz");
    expect(screen.getByText("Nothing matches.")).toBeInTheDocument();
  });

  it("closes on Escape without closing the dialog around it", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    const onPick = vi.fn();
    render(
      <Modal title="Edit" onClose={onClose}>
        <Fruit onPick={onPick} />
      </Modal>,
    );
    await user.click(box());
    await user.keyboard("{ArrowDown}{Escape}");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
    expect(onPick).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(within(screen.getByRole("dialog")).getByRole("combobox")).toBeInTheDocument();
  });
});
