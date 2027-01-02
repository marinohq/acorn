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

it("says that a computer's file is not there, without making it look like a computer", async () => {
  const one = { name: "laptop", wroteAt: 1, isThis: true };
  const gone = { name: null, wroteAt: null, isThis: false, missing: true };
  const client = Object.assign(new MockBackend(), {
    syncComputers: async () => [one, gone],
    syncForgetMissing: vi.fn().mockResolvedValue(undefined),
  });
  render(<SyncComputers client={client} after={null} notify={() => {}} />);
  expect(await screen.findByText(/1 computer synced here before/)).toBeInTheDocument();
  expect(screen.getAllByRole("listitem")).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "I don't use it any more" }));
  expect(client.syncForgetMissing).not.toHaveBeenCalled();
  fireEvent.click(await screen.findByRole("button", { name: "Forget" }));
  await waitFor(() => expect(screen.queryByText(/synced here before/)).toBeNull());
  expect(client.syncForgetMissing).toHaveBeenCalledExactlyOnceWith(1);
});

it("asks again when another one went missing meanwhile", async () => {
  const gone = { name: null, wroteAt: null, isThis: false, missing: true };
  let all = [{ name: "a\u202eb", wroteAt: 1, isThis: true }, gone];
  const notify = vi.fn();
  const client = Object.assign(new MockBackend(), {
    syncComputers: async () => all,
    syncForgetMissing: vi.fn().mockRejectedValue("Another sync has just finished."),
  });
  render(<SyncComputers client={client} after={null} notify={notify} />);
  expect(await screen.findByText(/a\uFFFDb/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "I don't use it any more" }));
  all = [...all, gone];
  fireEvent.click(await screen.findByRole("button", { name: "Forget" }));
  expect(await screen.findByText(/2 computers synced here before/)).toBeInTheDocument();
  expect(notify).toHaveBeenCalledWith("Another sync has just finished.", "error");
});
