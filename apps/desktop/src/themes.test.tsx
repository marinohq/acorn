import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { expect, it, vi } from "vitest";
import type { BackendClient } from "./api/client";
import { readAudited, readPresets, themeForRust } from "./api/themes";
import { AppearanceView } from "./components/AppearanceView";
import { Fallback } from "./components/Fallback";
import { DEFAULT_SETTINGS, sanitizeSettings } from "./lib/settings";
import { MockBackend } from "./test/mockBackend";
// Written by Rust, in the test `the_page_is_tested_with_themes_as_they_are_sent`.
import sent from "./test/themes.sent.json";
import type { TerminalSettings } from "./types";

type Audited = Parameters<typeof readAudited>[0];

function Page({ start = DEFAULT_SETTINGS }: { start?: TerminalSettings }) {
  const [settings, setSettings] = useState(start);
  const client = Object.assign(new MockBackend(), {
    listThemes: async () => readPresets(sent.presets),
    importTheme: async () => readAudited(sent.imported as unknown as Audited),
    autoFixThemeContrast: async () => readAudited(sent.fixed as unknown as Audited),
  }) as BackendClient;
  const [same] = useState(client);
  return (
    <AppearanceView client={same} settings={settings} onUpdate={setSettings} notify={vi.fn()} />
  );
}

it("shows every theme in its colours, and each can be worn", async () => {
  const user = userEvent.setup();
  render(<Page />);
  await user.click(screen.getByRole("tab", { name: "Theme" }));
  for (const { name, terminal } of sent.presets) {
    const card = await screen.findByRole("button", { name });
    const preview = card.querySelector<HTMLElement>(".theme-preview");
    const probe = document.createElement("i");
    probe.style.background = terminal.background;
    expect(preview?.style.background, name).toBe(probe.style.background);
    expect(preview?.style.background, name).not.toBe("");
    await user.click(card);
    expect(card).toHaveAttribute("aria-pressed", "true");
  }
  // This is where the window went blank.
  await user.click(screen.getByRole("tab", { name: "Looks" }));
  expect(screen.getAllByRole("listitem").length).toBeGreaterThan(5);
});

it("imports a theme that is hard to read, says so and repairs it", async () => {
  const user = userEvent.setup();
  render(<Page />);
  await user.click(screen.getByRole("tab", { name: "Theme" }));
  await user.type(screen.getByLabelText("Theme file content"), "x");
  await user.click(screen.getByRole("button", { name: /Import/ }));
  expect(await screen.findByText(/1\.28:1 · below/)).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Fix contrast" }));
  expect(await screen.findByText(/4\.52:1 · passes/)).toBeInTheDocument();
});

it("gives Rust a theme the way it wrote it", () => {
  const read = readPresets(sent.presets);
  expect(read.map((p) => themeForRust(p.terminal))).toEqual(sent.presets.map((p) => p.terminal));
});

it("repairs a theme that an earlier version saved wrongly, and drops a broken one", () => {
  const [preset] = sent.presets;
  const worn = sanitizeSettings({ terminalTheme: preset?.terminal, uiTheme: preset?.ui });
  expect(worn.terminalTheme).toEqual(readPresets(sent.presets)[0]?.terminal);
  expect(worn.uiTheme?.accent.r).toBeTypeOf("number");
  const broken = sanitizeSettings({ terminalTheme: { name: "x", ansi: [] }, uiTheme: { text: 3 } });
  expect([broken.terminalTheme, broken.uiTheme]).toEqual([null, null]);
});

it("a page that fails leaves the rest of the window alone", async () => {
  const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
  let fails = true;
  const Broken = () => {
    if (fails) throw new Error("no colour");
    return <p>Fine again</p>;
  };
  render(
    <>
      <p>Terminal</p>
      <Fallback what="This page">
        <Broken />
      </Fallback>
    </>,
  );
  expect(screen.getByText("Terminal")).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("This page ran into a problem");
  fails = false;
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(screen.getByText("Fine again")).toBeInTheDocument();
  quiet.mockRestore();
});
