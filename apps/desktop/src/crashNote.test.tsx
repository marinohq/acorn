import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { AboutPanel, aboutThisApp } from "./components/AboutPanel";

const note = "Acorn 0.1.0 (desktop)\nSystem: linux x86_64\n2027-01-01 14:02 UTC  apps/a.rs:1\n";

it("shows the note of the last crash, to copy or delete, and sends it nowhere", async () => {
  const client = {
    crashNote: vi.fn().mockResolvedValue(note),
    crashNoteForget: vi.fn().mockResolvedValue(undefined),
  };
  const user = userEvent.setup();
  render(<AboutPanel notify={vi.fn()} client={client} />);
  expect(await screen.findByText(/apps\/a\.rs:1/)).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Copy note" }));
  expect(await navigator.clipboard.readText()).toBe(note);
  // Only who copies the note itself sends it.
  expect(aboutThisApp()).not.toContain("UTC");
  await user.click(screen.getByRole("button", { name: "Delete note" }));
  await waitFor(() => expect(screen.queryByText("Acorn crashed")).toBeNull());
  expect(client.crashNoteForget).toHaveBeenCalledOnce();
});

it("says nothing about crashes when there was none", async () => {
  const client = { crashNote: vi.fn().mockResolvedValue(null) };
  render(<AboutPanel notify={vi.fn()} client={client} />);
  await waitFor(() => expect(client.crashNote).toHaveBeenCalled());
  expect(screen.queryByText("Acorn crashed")).toBeNull();
});
