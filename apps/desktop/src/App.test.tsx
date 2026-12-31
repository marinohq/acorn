import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "./App";
import type { BackendClient } from "./api/client";
import { MockBackend } from "./test/mockBackend";

beforeEach(() => localStorage.clear());

describe("Desktop App journeys and a11y", () => {
  it("onboarding -> recovery key -> import -> first-seen confirm -> connect", async () => {
    const user = userEvent.setup();
    const backend = new MockBackend();
    backend.connectBehavior = "unknown";
    const { container } = render(<App client={backend} />);

    await screen.findByText("Create your local vault");
    expect((await axe.run(container)).violations).toHaveLength(0);

    await user.type(screen.getByLabelText("Master password"), "correct horse battery");
    await user.type(screen.getByLabelText("Confirm master password"), "correct horse battery");
    await user.click(screen.getByRole("button", { name: "Create vault" }));

    await screen.findByTestId("recovery-key");
    await user.click(screen.getByLabelText(/saved this recovery key/i));
    await user.click(screen.getByRole("button", { name: "Continue" }));

    await screen.findByText("Import from OpenSSH");
    await user.click(screen.getByRole("button", { name: /Import ~\/\.ssh\/config/i }));
    await screen.findByText(/Imported 1 hosts/i);
    await user.click(screen.getByRole("button", { name: "Open workspace" }));

    await screen.findByRole("button", { name: "Connect to prod-web" });
    expect((await axe.run(container)).violations).toHaveLength(0);

    // Connect triggers first-seen dialog
    await user.click(screen.getByRole("button", { name: "Connect to prod-web" }));
    await screen.findByText("Verify host key");
    await screen.findByText(/SHA256:FIRSTSEENFINGERPRINT/);

    await user.click(screen.getByRole("button", { name: "Trust and connect" }));
    await screen.findByRole("tab", { name: /prod-web/i });
  });

  it("blocks on host-key mismatch with no connect-anyway button", async () => {
    const user = userEvent.setup();
    const backend = new MockBackend();
    await backend.createVault("Work", "supersecretpass");
    await backend.importOpenSshDefaults();
    backend.connectBehavior = "mismatch";

    const { container } = render(<App client={backend} />);
    await screen.findByRole("button", { name: "Connect to prod-web" });

    await user.click(screen.getByRole("button", { name: "Connect to prod-web" }));
    await screen.findByRole("alertdialog");
    expect(screen.getByText(/Host key verification failed/i)).toBeInTheDocument();
    expect(screen.getByText(/SHA256:OLDFINGERPRINT/)).toBeInTheDocument();
    expect(screen.getByText(/SHA256:NEWFINGERPRINT/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /connect anyway/i })).not.toBeInTheDocument();
    expect((await axe.run(container)).violations).toHaveLength(0);

    await user.click(screen.getByRole("button", { name: /Remove old key from vault/i }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
  });

  it("locks and unlocks vault, and supports command palette quick connect", async () => {
    const user = userEvent.setup();
    const backend = new MockBackend();
    await backend.createVault("Lab", "my-passphrase-123");

    render(<App client={backend} />);
    await screen.findByRole("heading", { name: "Hosts" });

    await user.click(screen.getByRole("button", { name: "Lock vault" }));
    await screen.findByText("Unlock Lab");

    await user.type(screen.getByLabelText("Master password"), "wrong-password");
    await user.click(screen.getByRole("button", { name: "Unlock" }));
    await screen.findByRole("alert");

    await user.type(screen.getByLabelText("Master password"), "my-passphrase-123");
    await user.click(screen.getByRole("button", { name: "Unlock" }));
    await screen.findByRole("heading", { name: "Hosts" });

    // Open command palette and quick connect
    await user.click(screen.getByRole("button", { name: "Command palette" }));
    const paletteInput = await screen.findByRole("combobox", {
      name: /Search hosts and commands/i,
    });
    await user.type(paletteInput, "tester@10.0.0.9:2222");
    await user.click(screen.getByRole("option", { name: /Quick connect tester@10.0.0.9:2222/i }));
    await screen.findByRole("tab", { name: /tester@10.0.0.9:2222/i });
  });

  it("supports M2-M5 workspace tools (snippets, themes, ops/security) with 0 axe violations", async () => {
    const user = userEvent.setup();
    const backend = new MockBackend();
    await backend.createVault("Ops", "my-passphrase-123");

    const savedSnippets: Array<{
      id: string;
      revision: number;
      label: string;
      command: string;
      description: string | null;
      tags: string[];
      autoExecute: boolean;
      placeholders: string[];
    }> = [];
    let agentRunning = false;

    const fullClient: BackendClient = Object.assign(backend, {
      listSnippets: async () => [...savedSnippets],
      saveSnippet: async (input: {
        label: string;
        command: string;
        description: string | null;
        tags: string[];
        autoExecute: boolean;
      }) => {
        const id = `snip-${savedSnippets.length + 1}`;
        const s = { id, revision: 1, ...input, placeholders: [] };
        savedSnippets.push(s);
        return s;
      },
      listThemes: async () => [
        {
          id: "catppuccin-mocha",
          name: "Catppuccin Mocha",
          is_dark: true,
          terminal: {
            name: "Catppuccin Mocha",
            foreground: { r: 205, g: 214, b: 244 },
            background: { r: 30, g: 30, b: 46 },
            cursor: { r: 245, g: 224, b: 220 },
            selection_background: { r: 88, g: 91, b: 112 },
            ansi: [],
          },
        },
      ],
      auditVaultHealth: async () => ({
        findings: [{ severity: "warning" as const, message: "Sample weak password finding" }],
      }),
      agentStatus: async () => ({
        running: agentRunning,
        socketPath: agentRunning ? "/run/user/1000/acorn/ssh-agent.sock" : null,
        loadedKeys: agentRunning ? 2 : 0,
      }),
      agentStart: async () => {
        agentRunning = true;
        return {
          running: true,
          socketPath: "/run/user/1000/acorn/ssh-agent.sock",
          loadedKeys: 2,
        };
      },
      detectTerminals: async () => [
        { id: "kitty", label: "Kitty", note: "New tabs in one Kitty window", available: true },
        { id: "ghostty", label: "ghostty", note: "New window each time", available: false },
      ],
      exportSshConfig: async () => "Host prod-api\n    HostName 10.0.0.5\n",
    });

    const { container } = render(<App client={fullClient} />);
    await screen.findByRole("heading", { name: "Hosts" });

    // 1. Snippets
    await user.click(screen.getByRole("button", { name: "Snippets" }));
    await user.click(
      (await screen.findAllByRole("button", { name: "New snippet" }))[0] as HTMLElement,
    );
    await user.type(screen.getByLabelText("Snippet label"), "Check disk");
    await user.type(screen.getByLabelText("Snippet command"), "df -h");
    await user.click(screen.getByRole("button", { name: "Save snippet" }));
    await screen.findByRole("region", { name: "Check disk" });

    // 2. Appearance: themes, interface, extensions
    await user.click(screen.getByRole("button", { name: "Appearance" }));
    // By text: a search by role goes over the whole page again for every card that is drawn.
    const look = (await screen.findByText("Phosphor")).closest("button") as HTMLButtonElement;
    await user.click(look);
    expect(look).toHaveAttribute("aria-pressed", "true");
    expect(document.documentElement).toHaveAttribute("data-backdrop", "grid");
    expect((await axe.run(container)).violations).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Undo" }));
    expect(look).toHaveAttribute("aria-pressed", "false");
    await user.click(screen.getByRole("tab", { name: "Theme" }));
    await user.click(await screen.findByRole("button", { name: "Catppuccin Mocha" }));
    expect(screen.getByRole("button", { name: "Catppuccin Mocha" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await user.click(screen.getByRole("tab", { name: "Interface" }));
    await screen.findByLabelText("Custom CSS editor");
    await user.click(screen.getByRole("button", { name: "Extensions" }));
    await screen.findByRole("heading", { name: "Extensions" });

    // 3. Vault & sync: health, built-in SSH agent, OpenSSH export
    await user.click(screen.getByRole("button", { name: "Vault & sync" }));
    await screen.findByText(/Sample weak password finding/i);
    await user.click(screen.getByRole("button", { name: "Start agent" }));
    await screen.findByText(/Running with 2 keys/i);
    await user.click(screen.getByRole("button", { name: "Generate ssh_config" }));
    await screen.findByText(/Host prod-api/i);

    expect((await axe.run(container)).violations).toHaveLength(0);
  });
});
