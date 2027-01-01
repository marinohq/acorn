import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { BackendClient } from "../api/client";
import type { ActiveTunnel, HostSummary, TunnelSummary } from "../types";
import { useTunnels } from "./useTunnels";

afterEach(() => vi.useRealTimers());

const tunnel: TunnelSummary = {
  id: "t",
  revision: 1,
  label: "Database",
  hostId: "h",
  summary: "-L 127.0.0.1:5432 -> 127.0.0.1:5432",
  autoStart: false,
};
const host = { id: "h", label: "web" } as HostSummary;

function setup({ session = null as string | null, opened = "new" as string | null } = {}) {
  let active: ActiveTunnel[] = [];
  const client = {
    listTunnels: vi.fn(async () => [tunnel]),
    activeTunnels: vi.fn(async () => active),
    startTunnel: vi.fn(async (tunnelId: string) => {
      active = [{ tunnelId, bytesTx: 0 } as ActiveTunnel];
    }),
    stopTunnel: vi.fn(async () => {
      active = [];
    }),
  };
  const connectForTunnel = vi.fn(async () => opened);
  const notify = vi.fn();
  const hosts = [host];
  const { result } = renderHook(() =>
    useTunnels({
      client: client as unknown as BackendClient,
      hosts,
      sessionForHost: () => session,
      connectForTunnel,
      notify,
    }),
  );
  return { client, connectForTunnel, notify, result };
}

it("says when a list on screen couldn't be read again", async () => {
  const { client, notify, result } = setup();
  expect(result.current.loaded).toBe(false);
  await waitFor(() => expect(result.current.loaded).toBe(true));
  client.listTunnels.mockRejectedValueOnce(new Error("no luck"));
  await act(() => result.current.load());
  expect(result.current.tunnels).toEqual([tunnel]);
  expect(notify).toHaveBeenCalledWith("no luck", "error");
});

it("starts through a session that is open, and stops again", async () => {
  const { client, connectForTunnel, notify, result } = setup({ session: "s" });
  await waitFor(() => expect(result.current.tunnels).toEqual([tunnel]));
  await act(() => result.current.start(tunnel));
  expect(connectForTunnel).not.toHaveBeenCalled();
  expect(client.startTunnel).toHaveBeenCalledWith("t", "s");
  expect(result.current.runOf(tunnel)?.tunnelId).toBe("t");
  expect(notify).toHaveBeenLastCalledWith("Database is up", "success");
  await act(() => result.current.stop(tunnel));
  expect(result.current.runOf(tunnel)).toBeUndefined();
  expect(result.current.busyId).toBeNull();
});

it("connects first when no session is open, and gives up quietly if that is cancelled", async () => {
  const first = setup();
  await act(() => first.result.current.start(tunnel));
  expect(first.connectForTunnel).toHaveBeenCalledWith(host);
  expect(first.client.startTunnel).toHaveBeenCalledWith("t", "new");

  const cancelled = setup({ opened: null });
  await act(() => cancelled.result.current.start(tunnel));
  expect(cancelled.client.startTunnel).not.toHaveBeenCalled();
  expect(cancelled.notify).not.toHaveBeenCalled();
  expect(cancelled.result.current.busyId).toBeNull();
});

it("says why a tunnel did not start, also when its host is gone", async () => {
  const { client, notify, result } = setup({ session: "s" });
  client.startTunnel.mockRejectedValueOnce(new Error("port in use"));
  await act(() => result.current.start(tunnel));
  expect(notify).toHaveBeenLastCalledWith("port in use", "error");
  expect(result.current.busyId).toBeNull();
  await act(() => result.current.start({ ...tunnel, hostId: "gone" }));
  expect(notify).toHaveBeenLastCalledWith("The host for this tunnel no longer exists.", "error");
});

it("counts along only while something runs", async () => {
  vi.useFakeTimers();
  const { client, result } = setup({ session: "s" });
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(client.activeTunnels).toHaveBeenCalledTimes(1);
  await act(() => result.current.start(tunnel));
  const before = client.activeTunnels.mock.calls.length;
  await act(() => vi.advanceTimersByTimeAsync(4000));
  expect(client.activeTunnels).toHaveBeenCalledTimes(before + 2);
  await act(() => result.current.stop(tunnel));
  const after = client.activeTunnels.mock.calls.length;
  await act(() => vi.advanceTimersByTimeAsync(4000));
  expect(client.activeTunnels).toHaveBeenCalledTimes(after);
});
