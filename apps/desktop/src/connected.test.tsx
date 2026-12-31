import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import type { BackendClient } from "./api/client";
import { CredentialForm } from "./components/CredentialForm";
import { groupAnswers, RunManyDialog } from "./components/RunManyDialog";
import { afterConnect } from "./lib/afterConnect";
import { inferHostVisual } from "./lib/hostIcon";
import { MockBackend } from "./test/mockBackend";
import type { TunnelSummary } from "./types";

const tunnel = (id: string, hostId: string, autoStart: boolean): TunnelSummary => ({
  id,
  revision: 1,
  label: id,
  hostId,
  summary: "",
  autoStart,
});

it("starts a host's own tunnels once it is connected", async () => {
  const startTunnel = vi.fn(async (id: string) => {
    if (id === "taken") throw new Error("port in use");
  });
  const failed = vi.fn();
  const client = {
    listTunnels: async () => [
      tunnel("db", "h1", true),
      tunnel("taken", "h1", true),
      tunnel("running", "h1", true),
      tunnel("manual", "h1", false),
      tunnel("elsewhere", "h2", true),
    ],
    activeTunnels: async () => [{ tunnelId: "running" }],
    startTunnel,
  } as unknown as BackendClient;
  await afterConnect(client, { id: "h1" }, "s1", { failed, os: vi.fn() });
  expect(startTunnel.mock.calls).toEqual([
    ["db", "s1"],
    ["taken", "s1"],
  ]);
  expect(failed).toHaveBeenCalledWith("taken", expect.any(Error));
});

it("asks for the system once, and lets a server refuse", async () => {
  const os = vi.fn();
  const detectOs = vi.fn(async () => "debian");
  const client = { detectOs } as unknown as BackendClient;
  await afterConnect(client, { id: "h", os: "ubuntu" }, "s", { failed: vi.fn(), os });
  expect(detectOs).not.toHaveBeenCalled();
  await afterConnect(client, { id: "h" }, "s", { failed: vi.fn(), os });
  expect(os).toHaveBeenCalledWith("debian");
  detectOs.mockRejectedValueOnce(new Error("no"));
  await afterConnect(client, { id: "h" }, "s", { failed: vi.fn(), os });
  expect(os).toHaveBeenCalledTimes(1);
});

it("a host can be edited after the server named its system", async () => {
  const backend = Object.assign(new MockBackend(), {
    // Remembering the system changes the host, so its revision goes up.
    detectOs: async (_session: string, id: string) => {
      backend.hosts = backend.hosts.map((h) =>
        h.id === id ? { ...h, os: "debian", revision: h.revision + 1 } : h,
      );
      return "debian";
    },
  });
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  render(<App client={backend} />);
  await userEvent.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
  await waitFor(() => expect(backend.hosts[0]?.os).toBe("debian"));
  await userEvent.click(screen.getByRole("button", { name: "Hosts" }));
  await userEvent.click(await screen.findByRole("button", { name: "Edit prod-web" }));
  await userEvent.type(await screen.findByLabelText("Notes"), "x");
  await userEvent.click(screen.getByRole("button", { name: "Save host" }));
  await waitFor(() => expect(backend.hosts[0]?.notes).toBe("x"));
});

it("shows the system the server named, unless a tag says otherwise", () => {
  const host = { tags: [], label: "box", hostname: "10.0.0.1", username: null, os: "debian" };
  expect(inferHostVisual(host).primary.name).toMatch(/debian/i);
  expect(inferHostVisual({ ...host, label: "ubuntu-old" }).primary.name).toMatch(/debian/i);
  expect(inferHostVisual({ ...host, tags: ["arch"] }).primary.name).toMatch(/arch/i);
});

it("runs on the chosen servers and puts equal answers together", async () => {
  const runCommand = vi.fn(async (id: string) => {
    if (id === "c") throw new Error("that session is closed");
    return { output: "ok\n", errors: "", status: 0 };
  });
  const user = userEvent.setup();
  render(
    <RunManyDialog
      client={{ runCommand } as unknown as BackendClient}
      title="Check"
      command="uptime"
      sessions={["a", "b", "c", "d"].map((s) => ({ sessionId: s, title: `srv-${s}` }))}
      onClose={() => {}}
    />,
  );
  expect(screen.getByRole("button", { name: "Run on 0 servers" })).toBeDisabled();
  for (const s of ["a", "b", "c"])
    await user.click(screen.getByRole("checkbox", { name: `srv-${s}` }));
  await user.click(screen.getByRole("button", { name: "Run on 3 servers" }));
  await waitFor(() => expect(screen.getByRole("region", { name: "srv-a, srv-b" })).toBeVisible());
  expect(screen.getByRole("region", { name: "srv-c" })).toHaveTextContent("session is closed");
  expect(runCommand).not.toHaveBeenCalledWith("d", "uptime");
});

it("lists the biggest group first, so the odd one out shows", () => {
  const same = { text: "1", failed: false };
  const groups = groupAnswers([
    ["x", { text: "2", failed: false }],
    ["y", same],
    ["z", same],
  ]);
  expect(groups.map((g) => g.servers)).toEqual([["y", "z"], ["x"]]);
});

it("sends a certificate along with its key, and only then", async () => {
  const onCreate = vi.fn(
    async () => ({ id: "c", label: "k", username: null, method: "" }) as never,
  );
  const user = userEvent.setup();
  render(<CredentialForm onCreate={onCreate} onCreated={() => {}} />);
  const fill = async (cert: string) => {
    await user.type(screen.getByLabelText("Credential label"), "k");
    await user.type(screen.getByLabelText(/^Private key \(/), "PEM");
    if (cert) await user.type(screen.getByLabelText(/^Certificate/), cert);
    await user.click(screen.getByRole("button", { name: "Save credential" }));
  };
  await fill(" cert-text ");
  expect(onCreate).toHaveBeenLastCalledWith(expect.objectContaining({ certificate: "cert-text" }));
  await fill("");
  expect(onCreate).toHaveBeenLastCalledWith(expect.objectContaining({ certificate: null }));
});
