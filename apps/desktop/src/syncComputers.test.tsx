import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { SyncComputers } from "./components/SyncComputers";
import { MockBackend } from "./test/mockBackend";

it("lists the computers of the last sync, and again after the next", async () => {
  let all = [{ name: "laptop", wroteAt: Date.now(), isThis: true }] as {
    name: string | null;
    wroteAt: number | null;
    isThis: boolean;
  }[];
  const client = Object.assign(new MockBackend(), { syncComputers: async () => all });
  const { rerender } = render(<SyncComputers client={client} after={1} notify={() => {}} />);
  const list = await screen.findByRole("list", { name: "Computers" });
  expect(list).toHaveTextContent("laptop (this one)Last change sent: just now");
  all = [...all, { name: null, wroteAt: null, isThis: false }];
  rerender(<SyncComputers client={client} after={2} notify={() => {}} />);
  expect(await within(list).findByText("Without a name")).toBeInTheDocument();
  expect(list).toHaveTextContent("Last change unknown");
});

it("shows nothing before the first sync", async () => {
  const client = Object.assign(new MockBackend(), { syncComputers: async () => [] });
  const { container } = render(<SyncComputers client={client} after={null} notify={() => {}} />);
  await Promise.resolve();
  expect(container).toBeEmptyDOMElement();
});

const gone = (id: string) => ({ name: null, wroteAt: null, isThis: false, missing: true, id });

it("says that a computer's file is not there, and gives up only what it asked about", async () => {
  let all: object[] = [{ name: "a\u202eb", wroteAt: 1, isThis: true }, gone("aa")];
  const client = Object.assign(new MockBackend(), {
    syncComputers: async () => all,
    syncForgetMissing: vi.fn(async (ids: string[]) => {
      all = all.filter((c) => !("id" in c && ids.includes(String(c.id))));
    }),
  });
  render(<SyncComputers client={client as never} after={null} notify={() => {}} />);
  expect(await screen.findByText(/1 computer synced here before/)).toBeInTheDocument();
  expect(screen.getAllByRole("listitem")).toHaveLength(1);
  expect(screen.getByText(/a\uFFFDb/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "I don't use it any more" }));
  expect(client.syncForgetMissing).not.toHaveBeenCalled();
  // A sync meanwhile: the first is back, and another one is missing. Nobody was asked about it.
  all = [all[0] as object, gone("bb")];
  fireEvent.click(await screen.findByRole("button", { name: "Forget" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(client.syncForgetMissing).toHaveBeenCalledExactlyOnceWith(["aa"]);
  expect(screen.getByText(/1 computer synced here before/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "I don't use it any more" }));
  fireEvent.click(await screen.findByRole("button", { name: "Forget" }));
  await waitFor(() => expect(screen.queryByText(/synced here before/)).toBeNull());
});
