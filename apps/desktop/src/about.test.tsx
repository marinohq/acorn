import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import pkg from "../package.json";
import desktopCargo from "../src-tauri/Cargo.toml?raw";
import tauri from "../src-tauri/tauri.conf.json";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

const line = "=".repeat(78);
const file = [
  "Acorn contains the work of many others. Thank you.",
  "",
  "react 19.2.0  MIT  https://react.dev",
  "russh 0.66.1  Apache-2.0  https://example.org",
  "",
  line,
  "react 19.2.0",
  line,
  "",
  "Copyright Meta",
  "",
  line,
  "russh 0.66.1",
  line,
  "",
  "Copyright russh people",
  "",
].join("\n");

afterEach(() => vi.unstubAllGlobals());

it("shows the version, and the licences of the software inside", async () => {
  const user = userEvent.setup();
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(file)),
  );
  const client = new MockBackend();
  await client.createVault("Personal", "master-password");
  render(<App client={client} />);
  await user.click(await screen.findByRole("button", { name: /^Appearance/ }));
  await user.click(await screen.findByRole("tab", { name: "About" }));
  expect(screen.getByRole("heading", { name: `Acorn ${pkg.version}` })).toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Copy details" }));
  await waitFor(async () =>
    expect(await navigator.clipboard.readText()).toContain(`Acorn ${pkg.version}`),
  );

  await user.click(screen.getByRole("button", { name: "Show licences" }));
  await user.type(await screen.findByPlaceholderText("Find one of 2 packages"), "russh");
  await waitFor(() => expect(screen.queryByText("react 19.2.0")).toBeNull());
  expect(screen.getByText("Copyright russh people")).toBeInTheDocument();
});

// acorn-tui is compared by scripts/build-cli.mjs.
it("has one version number everywhere", () => {
  const version = /^version = "(.+)"/m;
  expect(version.exec(desktopCargo)?.[1]).toBe(pkg.version);
  expect(tauri.version).toBe("../package.json");
});
