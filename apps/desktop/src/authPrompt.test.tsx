import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "./App";
import type { BackendClient } from "./api/client";
import { MockBackend } from "./test/mockBackend";
import type { AuthPrompt } from "./types";

const PROMPT: AuthPrompt = {
  promptId: "p1",
  hostname: "10.0.1.5",
  port: 22,
  username: "deploy",
  isJumpHost: false,
  kind: "password",
  title: "",
  instructions: "",
  fields: [{ label: "Password", echo: false }],
  attempt: 1,
  canSave: true,
};
const CODE: AuthPrompt = {
  ...PROMPT,
  promptId: "p2",
  kind: "keyboard_interactive",
  fields: [{ label: "Verification code: ", echo: false }],
  canSave: false,
};

async function unlocked(): Promise<MockBackend> {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  return backend;
}

beforeEach(() => localStorage.clear());

describe("Interactive sign-in", () => {
  it("asks for the password, then the code, and connects", async () => {
    const user = userEvent.setup();
    const backend = await unlocked();
    const original = backend.connectHost.bind(backend);
    backend.connectHost = async (...args: Parameters<BackendClient["connectHost"]>) => {
      expect(await backend.askAuth(args[3], PROMPT)).toEqual(["hunter2-secret"]);
      expect(await backend.askAuth(args[3], CODE)).toEqual(["123456"]);
      return { ...(await original(...args)), credentialSaved: true } as never;
    };
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));

    const dialog = await screen.findByRole("dialog", { name: "Sign in" });
    expect(within(dialog).getByText("deploy@10.0.1.5")).toBeInTheDocument();
    expect(screen.getByText("Waiting for you to sign in")).toBeInTheDocument();
    const field = within(dialog).getByLabelText("Password");
    expect(field).toHaveFocus();
    expect(field).toHaveAttribute("type", "password");
    expect((await axe.run(dialog)).violations).toEqual([]);
    await user.type(field, "hunter2-secret");
    await user.click(within(dialog).getByRole("checkbox", { name: /Save the password/ }));
    await user.click(within(dialog).getByRole("button", { name: "Sign in" }));

    const code = await screen.findByLabelText("Verification code");
    expect(code).toHaveValue("");
    expect(screen.queryByRole("checkbox", { name: /Save the password/ })).toBeNull();
    await user.type(code, "123456{Enter}");

    await screen.findByRole("tab", { name: /prod-web/ });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(backend.authResponses).toEqual([
      { promptId: "p1", answers: ["hunter2-secret"], save: true },
      { promptId: "p2", answers: ["123456"], save: false },
    ]);
    expect(await screen.findByText("Password saved in your vault")).toBeInTheDocument();
    expect(document.body.innerHTML).not.toContain("hunter2-secret");
    expect(JSON.stringify({ ...localStorage })).not.toContain("hunter2-secret");
  });

  it("works for quick connect to a password-only server and says when a try was rejected", async () => {
    const user = userEvent.setup();
    const backend = await unlocked();
    backend.quickConnect = async (_t, _c, _r, onEvent) => {
      await backend.askAuth(onEvent, { ...PROMPT, canSave: false });
      await backend.askAuth(onEvent, { ...PROMPT, promptId: "p3", canSave: false, attempt: 2 });
      return { status: "connected", sessionId: "q", hostFingerprint: "SHA256:Q" };
    };
    render(<App client={backend} />);
    await screen.findByRole("heading", { name: "Hosts" });
    await user.keyboard("{Control>}{Shift>}P{/Shift}{/Control}");
    await user.type(await screen.findByRole("combobox"), "deploy@10.0.1.5{Enter}");
    await user.type(await screen.findByLabelText("Password"), "typo{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("didn't accept that");
    expect(screen.getByLabelText("Password")).toHaveValue("");
    await user.type(screen.getByLabelText("Password"), "right{Enter}");
    await screen.findByRole("tab", { name: /deploy@10.0.1.5/ });
  });

  it("goes back quietly when the prompt is cancelled", async () => {
    const user = userEvent.setup();
    const backend = await unlocked();
    backend.connectHost = async (_h, _c, _r, onEvent) => {
      expect(await backend.askAuth(onEvent, PROMPT)).toBeNull();
      return { status: "cancelled" };
    };
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    await screen.findByRole("dialog", { name: "Sign in" });
    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(screen.queryByRole("region", { name: "Connecting to prod-web" })).toBeNull(),
    );
    expect(screen.queryByText(/Couldn't connect/)).toBeNull();
  });

  it("closes a prompt the server gave up on and shows why", async () => {
    const user = userEvent.setup();
    const backend = await unlocked();
    let hangUp: () => void = () => {};
    backend.connectHost = (_h, _c, _r, onEvent) => {
      void backend.askAuth(onEvent, { ...PROMPT, isJumpHost: true });
      return new Promise((resolve) => {
        hangUp = () => resolve({ status: "error", message: "Connection reset by peer" });
      });
    };
    render(<App client={backend} />);
    await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
    expect(await screen.findByRole("dialog")).toHaveTextContent("Jump host deploy@10.0.1.5");
    hangUp();
    expect(await screen.findByText("Connection reset by peer")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
