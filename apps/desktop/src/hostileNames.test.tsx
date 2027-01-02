import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { FilePane } from "./components/FilePane";
import { honestName, shownName } from "./lib/shownName";
import type { RemoteEntry } from "./types";

const LIAR = "invoice\u202efdp.exe";

it("shows a file name that turns its ending around as what it is", async () => {
  const entry = { name: LIAR, path: `/srv/${LIAR}`, is_dir: false, size: 1 } as RemoteEntry;
  const nothing = () => {};
  const listing = { path: "/srv", parent: "/", entries: [entry] };
  const list = async () => listing;
  const { container } = render(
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
  expect(await screen.findByText("invoice\uFFFDfdp.exe")).toBeInTheDocument();
  expect(container.innerHTML).not.toContain("\u202e");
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
