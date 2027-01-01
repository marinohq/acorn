import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";
import type { AuthPrompt, TerminalEvent, ToKeyResult } from "./types";

beforeEach(() => localStorage.clear());

const prompt: AuthPrompt = {
  promptId: "p1",
  hostname: "gate.lan",
  port: 22,
  username: "root",
  isJumpHost: true,
  kind: "keyboard_interactive",
  title: "",
  instructions: "",
  fields: [{ label: "Code", echo: false }],
  attempt: 1,
  canSave: false,
};

async function start(hostToKey: (id: string, on: (e: TerminalEvent) => void) => unknown) {
  const backend = new MockBackend();
  await backend.createVault("Home", "supersecretpass");
  const make = (label: string) =>
    backend.saveHost({
      label,
      hostname: `${label}.lan`,
      port: 22,
      username: "root",
      tags: [],
      credentialId: "pw",
    } as never);
  const web = await make("web");
  await make("db");
  const auditVaultHealth = vi.fn().mockResolvedValue({
    findings: [
      {
        severity: "info",
        kind: "signs_in_with_password",
        item_id: web.id,
        item_label: "web",
        message: "Signs in with a saved password.",
      },
    ],
  });
  const respondAuthPrompt = vi.fn().mockResolvedValue(undefined);
  render(
    <App
      client={Object.assign(backend, { auditVaultHealth, hostToKey, respondAuthPrompt } as never)}
    />,
  );
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Vault & sync" }));
  await user.click(await screen.findByRole("button", { name: "Switch web to a key" }));
  return {
    user,
    auditVaultHealth,
    respondAuthPrompt,
    dialog: await screen.findByRole("dialog", { name: "Switch web to a key" }),
  };
}

it("switches a server to a key step by step, and passes on what a jump host asks", async () => {
  let finish: (r: ToKeyResult) => void = () => {};
  const hostToKey = vi.fn((_: string, on: (e: TerminalEvent) => void) => {
    on({ type: "auth_prompt", prompt });
    on({ type: "step", step: "installed" });
    return new Promise<ToKeyResult>((r) => {
      finish = r;
    });
  });
  const { user, dialog, auditVaultHealth, respondAuthPrompt } = await start(hostToKey);
  // A password in use is no fault.
  expect(screen.getByText("No issues found.")).toBeInTheDocument();
  expect(dialog).toHaveTextContent("1 other server uses the same password");
  expect((await axe.run(dialog)).violations).toEqual([]);
  await user.click(within(dialog).getByRole("button", { name: "Switch to a key" }));
  expect(hostToKey).toHaveBeenCalledTimes(1);
  const steps = within(dialog).getAllByRole("listitem");
  await waitFor(() => expect(steps[0]).toHaveTextContent("(done)"));
  expect(steps[1]).not.toHaveTextContent("(done)");

  await user.type(await screen.findByLabelText("Code"), "123456{Enter}");
  expect(respondAuthPrompt).toHaveBeenCalledWith("p1", ["123456"], false);
  const checks = auditVaultHealth.mock.calls.length;
  finish({ status: "switched" });
  await user.click(await screen.findByRole("button", { name: "Done" }));
  await waitFor(() => expect(auditVaultHealth.mock.calls.length).toBeGreaterThan(checks));
});

it("says why the server keeps its password, and how to help", async () => {
  const { user, dialog } = await start(
    vi.fn().mockResolvedValue({ status: "not_proven", writableByOthers: true }),
  );
  await user.click(within(dialog).getByRole("button", { name: "Switch to a key" }));
  const alert = await within(dialog).findByRole("alert");
  expect(alert).toHaveTextContent("chmod go-w ~ ~/.ssh ~/.ssh/authorized_keys");
  expect(alert).toHaveTextContent("web still signs in with its password.");
  expect(within(dialog).getByRole("button", { name: "Try again" })).toBeInTheDocument();
});
