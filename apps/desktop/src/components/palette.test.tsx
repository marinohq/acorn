import { describe, expect, it, vi } from "vitest";

describe("CommandPalette host filtering", () => {
  it("only lists hosts that match the query", async () => {
    const { render, screen } = await import("@testing-library/react");
    const userEvent = (await import("@testing-library/user-event")).default;
    const { CommandPalette } = await import("./CommandPalette");
    const mk = (id: string, label: string, hostname: string, tags: string[]) => ({
      id,
      label,
      hostname,
      port: 22,
      username: "root",
      groupId: null,
      tags,
      environment: "none" as const,
      credentialId: null,
      notes: "",
    });
    const hosts = [
      mk("a", "dev-rust-box", "dev.lan", ["fedora"]),
      mk("b", "prod-pg-primary", "10.24.1.8", ["postgres"]),
      mk("c", "staging-cache", "10.40.3.7", ["redis"]),
    ];
    render(
      <CommandPalette
        open
        hosts={hosts as never}
        recentHostIds={[]}
        commands={[]}
        onClose={() => {}}
        onConnectHost={() => {}}
        onQuickConnect={() => {}}
      />,
    );
    await userEvent.type(screen.getByRole("combobox"), "dev-rust");
    const options = screen.getAllByRole("option").map((o) => o.textContent ?? "");
    expect(options).toHaveLength(1);
    expect(options[0]).toContain("dev-rust-box");
  });

  it("puts a command that says what you typed above a server that only has its letters", async () => {
    // Regression: "snip" and Enter connected to a production server.
    const { render, screen } = await import("@testing-library/react");
    const userEvent = (await import("@testing-library/user-event")).default;
    const { CommandPalette } = await import("./CommandPalette");
    const host = {
      id: "b",
      label: "bastion-edge",
      hostname: "bastion.acorn.internal",
      port: 22,
      username: "ops",
      tags: ["jump"],
      environment: "prod",
    };
    const run = vi.fn();
    const connect = vi.fn();
    render(
      <CommandPalette
        open
        hosts={[host] as never}
        recentHostIds={["b"]}
        commands={[{ id: "n", group: "Navigate", label: "Go to Snippets", icon: null, run }]}
        onClose={() => {}}
        onConnectHost={connect}
        onQuickConnect={() => {}}
      />,
    );
    await userEvent.type(screen.getByRole("combobox"), "snip{Enter}");
    expect(connect).not.toHaveBeenCalled();
    expect(run).toHaveBeenCalled();
  });
});
