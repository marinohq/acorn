import { render, screen, within } from "@testing-library/react";
import { expect, it } from "vitest";
import { SyncComputers } from "./components/SyncComputers";
import { MockBackend } from "./test/mockBackend";

it("lists the computers of the last sync, and again after the next", async () => {
  let all = [{ name: "laptop", wroteAt: Date.now(), isThis: true }] as {
    name: string | null;
    wroteAt: number | null;
    isThis: boolean;
  }[];
  const client = Object.assign(new MockBackend(), { syncComputers: async () => all });
  const { rerender } = render(<SyncComputers client={client} after={1} />);
  const list = await screen.findByRole("list", { name: "Computers" });
  expect(list).toHaveTextContent("laptop (this one)Last change sent: just now");
  all = [...all, { name: null, wroteAt: null, isThis: false }];
  rerender(<SyncComputers client={client} after={2} />);
  expect(await within(list).findByText("Without a name")).toBeInTheDocument();
  expect(list).toHaveTextContent("Last change unknown");
});

it("shows nothing before the first sync", async () => {
  const client = Object.assign(new MockBackend(), { syncComputers: async () => [] });
  const { container } = render(<SyncComputers client={client} after={null} />);
  await Promise.resolve();
  expect(container).toBeEmptyDOMElement();
});

it("says that a computer's file is not there, without making it look like a computer", async () => {
  const one = { name: "laptop", wroteAt: 1, isThis: true };
  const gone = { name: null, wroteAt: null, isThis: false, missing: true };
  const client = Object.assign(new MockBackend(), { syncComputers: async () => [one, gone] });
  render(<SyncComputers client={client} after={null} />);
  expect(await screen.findByText(/1 computer synced here before/)).toBeInTheDocument();
  expect(screen.getAllByRole("listitem")).toHaveLength(1);
});
