import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { type BackendClient, normalizeRemoteEntry } from "./api/client";
import { SftpView } from "./components/SftpView";
import { type SessionTabState, TerminalTab } from "./components/TerminalTab";
import { DEFAULT_SETTINGS } from "./lib/settings";
import { MockBackend } from "./test/mockBackend";
import type { RemoteEntry } from "./types";

describe("B6: SFTP RemoteEntry IPC contract", () => {
  it("normalizes raw core-sftp JSON with kind='directory' into is_dir=true", () => {
    const rawFromCoreSftp = {
      name: "etc",
      path: "/etc",
      kind: "directory",
      size: 4096,
      permissions: 0o40755,
      modified_at: 1700000000,
    };
    const normalized = normalizeRemoteEntry(rawFromCoreSftp as unknown as RemoteEntry);
    expect(normalized.is_dir).toBe(true);
    expect(normalized.kind).toBe("directory");
  });

  it("renders directories from backend JSON as folders that navigate on click", async () => {
    const client: BackendClient = new MockBackend();
    const rawEntries = [
      {
        name: "logs",
        path: "/var/logs",
        kind: "directory",
        size: 4096,
        permissions: 0o40755,
      },
      {
        name: "app.conf",
        path: "/var/app.conf",
        kind: "file",
        size: 512,
        permissions: 0o100644,
      },
    ];
    const listSpy = vi.fn().mockResolvedValue(["/var", rawEntries as unknown as RemoteEntry[]]);
    client.sftpListDir = listSpy;

    render(
      <SftpView
        client={client}
        sessions={[{ sessionId: "sess-1", title: "prod-web" }]}
        sessionId="sess-1"
        onSessionChange={vi.fn()}
        hosts={[]}
        onConnect={vi.fn()}
        onGoHosts={vi.fn()}
        onAddHost={() => {}}
        notify={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTitle("Open logs")).toBeInTheDocument();
    });
    expect(screen.getAllByTitle(/^app\.conf: .* to download$/).length).toBeGreaterThanOrEqual(1);
    expect(listSpy).toHaveBeenCalledWith("sess-1", ".");
  });
});

describe("B5, A1, A4 & I1: TerminalTab initial PTY size, perf defaults & prod watermark", () => {
  it("pushes initial PTY dimensions on mount and renders PROD watermark for prod hosts", async () => {
    expect(DEFAULT_SETTINGS.screenReaderMode).toBe(false);
    expect(DEFAULT_SETTINGS.scrollback).toBe(5000);

    const onResize = vi.fn();
    const tab: SessionTabState = {
      id: "tab-1",
      sessionId: "sess-1",
      hostId: "host-1",
      title: "web-01",
      subtitle: "deploy@10.0.1.5",
      isProd: true,
      hostFingerprint: "SHA256:test",
      disconnectedReason: null,
      osc52Clipboard: false,
      confirmMultilinePaste: true,
    };

    const { container } = render(
      <TerminalTab
        tab={tab}
        visible={true}
        focused={true}
        activity="connected"
        settings={DEFAULT_SETTINGS}
        findSignal={0}
        subscribe={() => () => {}}
        onWrite={vi.fn(async () => {})}
        onResize={onResize}
        onFocus={vi.fn()}
        onReconnect={vi.fn()}
        onClose={vi.fn()}
        onBell={vi.fn()}
        onTitle={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(onResize).toHaveBeenCalledWith("sess-1", expect.any(Number), expect.any(Number));
    });
    const [, cols, rows] = onResize.mock.calls[0];
    expect(cols).toBeGreaterThan(0);
    expect(rows).toBeGreaterThan(0);
    expect(container.querySelector(".prod-watermark")?.textContent).toContain("PROD web-01");
  });
});
