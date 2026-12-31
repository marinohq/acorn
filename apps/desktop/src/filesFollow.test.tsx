// The files beside a terminal go where its shell goes.
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import type { SessionTabState } from "./components/TerminalTab";
import { MockBackend } from "./test/mockBackend";
import type { RemoteEntry } from "./types";

const shell = vi.hoisted(() => ({ cd: (_path: string) => {} }));
vi.mock("./components/TerminalTab", async (real) => ({
  ...(await real<typeof import("./components/TerminalTab")>()),
  TerminalTab: (p: { tab: SessionTabState; onFolder: (id: string, path: string) => void }) => {
    shell.cd = (path) => p.onFolder(p.tab.id, path);
    return <p>shell</p>;
  },
}));

class Backend extends MockBackend {
  async sftpListDir(_id: string, path: string): Promise<[string, RemoteEntry[]]> {
    if (path.startsWith("/root")) throw new Error("permission denied");
    return [path === "." ? "/home/me" : path, []];
  }
  async localListDir(): Promise<[string, string | null, RemoteEntry[]]> {
    return ["/home/here", null, []];
  }
}

beforeEach(() => localStorage.clear());

it("goes along, stays where it is on an error, and can be told to stay", async () => {
  const user = userEvent.setup();
  const backend = new Backend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  render(<App client={backend} />);
  await user.click(await screen.findByRole("button", { name: "Connect to prod-web" }));
  await screen.findByText("shell");
  const main = () => screen.getByRole("navigation", { name: "Main" });
  const cd = (path: string) => act(async () => shell.cd(path));

  await cd("/srv/app");
  await user.click(
    within(screen.getByRole("navigation", { name: "Pages of prod-web" })).getByRole("button", {
      name: "Files",
    }),
  );
  const at = async (path: string) =>
    waitFor(() => expect(screen.getByLabelText("Remote path")).toHaveValue(path));
  await at("/srv/app");
  await cd("/var/log");
  await at("/var/log");

  // Nobody asked for this folder here, so there is nothing to complain about.
  await cd("/root/secret");
  await act(() => new Promise((r) => setTimeout(r, 50)));
  await at("/var/log");
  expect(screen.queryByRole("alert")).toBeNull();

  const follow = screen.getByRole("button", { name: "Follow the terminal" });
  expect(follow).toHaveAttribute("aria-pressed", "true");
  await user.click(follow);
  await cd("/etc");
  await act(() => new Promise((r) => setTimeout(r, 50)));
  await at("/var/log");
  // Turned on again, it catches up.
  await user.click(screen.getByRole("button", { name: "Follow the terminal" }));
  await at("/etc");
  expect(within(document.body).queryByRole("alert")).toBeNull();

  // The page where files are copied between servers starts at home: a copy must not land in a
  // folder that some shell happened to be in.
  await user.click(within(main()).getByRole("button", { name: "Files" }));
  await at("/home/me");
});
