import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";
import type { ConnectResult, TerminalEvent } from "./types";

class Backend extends MockBackend {
  tell: (e: TerminalEvent) => void = () => {};
  taken: string[] = [];
  refuse = false;
  override async connectHost(...a: Parameters<MockBackend["connectHost"]>): Promise<ConnectResult> {
    this.tell = a[3];
    return super.connectHost(...a);
  }
  override async takeAnnouncedKeys(id: string) {
    if (this.refuse) throw new Error("connect to the server again, then answer");
    this.taken.push(id);
  }
}
const key = (fingerprint: string) => ({ algorithm: "ssh-ed25519", fingerprint });
const announced = (id: string, hostname: string, of: "new" | "gone"): TerminalEvent => ({
  type: "host_keys_announced",
  id,
  hostname,
  new: of === "new" ? [key("SHA256:next")] : [],
  gone: of === "gone" ? [key("SHA256:old")] : [],
});

async function connected() {
  const backend = new Backend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  const user = userEvent.setup();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
  await screen.findByRole("tab", { name: /prod-web/ });
  return { backend, user };
}
beforeEach(() => localStorage.clear());

it("a new host key is saved only after a yes, and each server asks for itself", async () => {
  const { backend, user } = await connected();
  act(() => backend.tell(announced("a", "db.example", "new")));
  act(() => backend.tell(announced("b", "web.example", "new")));
  const asked = await screen.findAllByText(/prod-web is getting a new host key.*SHA256:next/);
  expect(asked).toHaveLength(2);
  expect(backend.taken).toEqual([]);
  const [first] = screen.getAllByRole("button", { name: "Remember key" });
  await user.click(first);
  await waitFor(() => expect(backend.taken).toEqual(["a"]));
  await screen.findByText("New host key saved");
  expect(screen.getByText(/prod-web is getting/)).toBeTruthy();

  // The same server again, in a second session: one question, with the newer answer.
  act(() => backend.tell(announced("c", "web.example", "new")));
  await user.click(await screen.findByRole("button", { name: "Remember key" }));
  await waitFor(() => expect(backend.taken).toEqual(["a", "c"]));
});

it("a key that is gone is forgotten only after a yes, and a refusal is shown", async () => {
  const { backend, user } = await connected();
  backend.refuse = true;
  act(() => backend.tell(announced("a", "db.example", "gone")));
  await screen.findByText(/no longer uses a host key that Acorn trusts.*SHA256:old/);
  await user.click(screen.getByRole("button", { name: "Forget old key" }));
  await screen.findByText(/connect to the server again/);
});

it("a revoked key that a server still has is a warning without a button", async () => {
  const { backend } = await connected();
  act(() =>
    backend.tell({ type: "host_key_revoked", hostname: "db.example", fingerprint: "SHA256:bad" }),
  );
  await screen.findByText(/db\.example still has a host key that you revoked: SHA256:bad/);
  expect(screen.queryByRole("button", { name: /Remember|Forget/ })).toBeNull();
});
