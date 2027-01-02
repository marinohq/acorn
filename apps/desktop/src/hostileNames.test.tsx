import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { FilePane, sortEntries } from "./components/FilePane";
import { honestName, shownName } from "./lib/shownName";
import type { RemoteEntry } from "./types";

const LIAR = "invoice\u202efdp.exe";

const file = (name: string) =>
  ({ name, path: `/srv/${name}`, is_dir: false, size: 1 }) as RemoteEntry;
function pane(entries: RemoteEntry[]) {
  const nothing = () => {};
  const listing = { path: "/srv", parent: "/", entries };
  const list = async () => listing;
  return render(
    <FilePane
      side="remote"
      title="Server"
      list={list}
      refresh={0}
      onListing={nothing}
      onCopy={nothing}
      onDropFromOther={nothing}
      onDragEntries={nothing}
      onRename={nothing}
      onDelete={nothing}
    />,
  );
}

it("shows a file name that turns its ending around as what it is", async () => {
  const { container } = pane([file(LIAR)]);
  expect(await screen.findByText("invoice\uFFFDfdp.exe")).toBeInTheDocument();
  expect(container.innerHTML).not.toContain("\u202e");
});

it("finds a name by what one can type", async () => {
  pane([file("author\u200bized_keys_of_backup.pub"), file("other.txt")]);
  await screen.findByText("other.txt");
  const find = screen.getByRole("searchbox");
  fireEvent.change(find, { target: { value: "authorized_keys_of_backup.pub" } });
  expect(screen.queryByText("other.txt")).toBeNull();
  expect(screen.getByText(/1 item/)).toBeInTheDocument();
});

it("draws a huge folder in parts, and finds all of it", async () => {
  const names = Array.from({ length: 1200 }, (_, i) => `f${String(i).padStart(4, "0")}`);
  const { container } = pane(names.map(file));
  await screen.findByText("f0000");
  const rows = () => container.querySelectorAll(".file-row").length;
  expect(rows()).toBe(500);
  fireEvent.click(screen.getByRole("button", { name: /^Show 500 more of/ }));
  expect(rows()).toBe(1000);
  await waitFor(() => expect(document.activeElement).toHaveTextContent("f0500"));
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "f1199" } });
  expect(rows()).toBe(1);
});

it("finds it by what is shown", async () => {
  expect(shownName(LIAR)).toBe("invoice\uFFFDfdp.exe");
  expect(honestName(LIAR)).toBe("invoicefdp.exe");
  // Two that look the same in the question before deleting.
  for (const hidden of [
    "\u00ad",
    "\u200e",
    "\u200f",
    "\u061c",
    "\u3164",
    "\u{e0041}",
    "\ufe00",
    "\u206a",
    "\u{e0100}",
  ])
    expect(shownName(`authorized_keys${hidden}`)).not.toBe(`authorized_keys${hidden}`);
});

it("leaves honest names alone", () => {
  for (const name of [
    "a b.txt",
    "résumé.pdf",
    "日本語",
    "مرحبا.txt",
    "می\u200cخواهم",
    "👩\u200d💻.png",
    "❤\ufe0f.png",
  ])
    expect(shownName(name)).toBe(name);
});

it("sorts a huge folder without the comparison that takes seconds in WebKit", () => {
  const slow = vi.spyOn(String.prototype, "localeCompare");
  const entry = (name: string) => ({ name, path: `/${name}`, is_dir: false, size: 1 });
  const names = ["file10", "file9", "b", "a"].map(entry);
  const sorted = sortEntries(names as never, { by: "name", down: false });
  const calls = slow.mock.calls.length;
  slow.mockRestore();
  expect(sorted.map((e) => e.name)).toEqual(["a", "b", "file9", "file10"]);
  expect(calls).toBe(0);
});
