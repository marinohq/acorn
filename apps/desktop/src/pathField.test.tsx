import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import type { BackendClient, WantedPath } from "./api/client";
import { PathField } from "./components/PathField";

function field(choosePath?: (what: WantedPath) => Promise<string | null>) {
  function Page() {
    const [path, setPath] = useState("/typed");
    return (
      <PathField
        client={{ choosePath } as unknown as BackendClient}
        what="backup"
        label="Backup file"
        value={path}
        onChange={setPath}
      />
    );
  }
  render(<Page />);
  return userEvent.setup();
}

test("a path can be chosen in the system's window", async () => {
  const choosePath = vi.fn(async () => "/home/me/b.age");
  const user = field(choosePath);
  await user.click(screen.getByRole("button", { name: "Choose… Backup file" }));
  expect(choosePath).toHaveBeenCalledWith("backup");
  expect(screen.getByLabelText("Backup file", { selector: "input" })).toHaveValue("/home/me/b.age");
});

test("closing that window keeps what was typed", async () => {
  const user = field(async () => null);
  await user.click(screen.getByRole("button", { name: "Choose… Backup file" }));
  expect(screen.getByLabelText("Backup file", { selector: "input" })).toHaveValue("/typed");
});

test("what goes wrong there is said, and a path can still be typed", async () => {
  const user = field(async () => {
    throw new Error("no window");
  });
  await user.click(screen.getByRole("button", { name: "Choose… Backup file" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("no window");
  expect(screen.getByLabelText("Backup file", { selector: "input" })).toHaveAccessibleDescription(
    "no window",
  );
  await user.type(screen.getByLabelText("Backup file", { selector: "input" }), "/more");
  expect(screen.getByLabelText("Backup file", { selector: "input" })).toHaveValue("/typed/more");
});
