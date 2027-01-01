import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { FilePane } from "./components/FilePane";
import { shownName } from "./lib/shownName";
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
  expect(await screen.findByText("invoice?fdp.exe")).toBeInTheDocument();
  expect(container.innerHTML).not.toContain("\u202e");
});

it("leaves honest names alone", () => {
  for (const name of [
    "a b.txt",
    "résumé.pdf",
    "日本語",
    "مرحبا.txt",
    "می\u200cخواهم",
    "👩\u200d💻.png",
  ])
    expect(shownName(name)).toBe(name);
});
