import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { expect, it, vi } from "vitest";
import type { BackendClient } from "./api/client";
import { LooksPanel } from "./components/LooksPanel";
import type { Look } from "./lib/look";
import { DEFAULT_SETTINGS } from "./lib/settings";

/** Every card asks once for its colours each time it is drawn. */
const colours = vi.hoisted(() => vi.fn());
vi.mock("./components/TerminalTab", async (original) => {
  const real = await original<typeof import("./components/TerminalTab")>();
  colours.mockImplementation(real.toXtermTheme);
  return { ...real, toXtermTheme: colours };
});

function Panel() {
  const [settings, setSettings] = useState(DEFAULT_SETTINGS);
  const [saved, setSaved] = useState<Look[]>([]);
  return (
    <LooksPanel
      client={{} as BackendClient}
      settings={settings}
      onUpdate={setSettings}
      notify={vi.fn()}
      saved={saved}
      onSavedChange={setSaved}
    />
  );
}
const cards = () => within(screen.getAllByRole("list")[0] as HTMLElement).getAllByRole("listitem");

it("shows only dark or light looks, and all of them together", async () => {
  render(<Panel />);
  const all = cards().length;
  await userEvent.click(screen.getByRole("radio", { name: "Light" }));
  const light = cards().length;
  // Cards are drawn one after the other.
  expect(await screen.findByRole("button", { name: /Daylight/ })).toBeVisible();
  expect(screen.queryByRole("button", { name: /Blackout/ })).toBeNull();
  await userEvent.click(screen.getByRole("radio", { name: "Dark" }));
  expect(screen.queryByRole("button", { name: /Daylight/ })).toBeNull();
  expect(cards().length + light).toBe(all);
});

it("a look kept while filtered shows up, and removing it removes that one", async () => {
  render(<Panel />);
  await userEvent.click(await screen.findByRole("button", { name: /Daylight/ }));
  await userEvent.click(screen.getByRole("button", { name: "Share mine" }));
  await userEvent.click(screen.getByRole("button", { name: "Keep in my looks" }));
  await userEvent.click(screen.getByRole("radio", { name: "Dark" }));
  expect(screen.queryByRole("button", { name: "Remove My look" })).toBeNull();
  await userEvent.click(screen.getByRole("radio", { name: "Light" }));
  await userEvent.click(screen.getByRole("button", { name: "Remove My look" }));
  expect(screen.queryByText("My look")).toBeNull();
  expect(screen.getByRole("button", { name: /Daylight/ })).toBeVisible();
});

it("glass can be put on any look", async () => {
  render(<Panel />);
  const panels = within(screen.getByRole("radiogroup", { name: "Panels" }));
  expect(panels.getByRole("radio", { name: "Solid" })).toBeChecked();
  await userEvent.click(panels.getByRole("radio", { name: "Glass" }));
  expect(panels.getByRole("radio", { name: "Glass" })).toBeChecked();
  await userEvent.click(await screen.findByRole("button", { name: /Liquid glass/ }));
  expect(panels.getByRole("radio", { name: "Glass" })).toBeChecked();
  await userEvent.click(await screen.findByRole("button", { name: /Daylight/ }));
  expect(panels.getByRole("radio", { name: "Solid" })).toBeChecked();
});

it("draws the cards over several frames, with room kept for all of them", async () => {
  render(<Panel />);
  const drawn = () => cards().filter((c) => within(c).queryByRole("button")).length;
  const all = cards().length;
  expect(drawn()).toBeLessThan(all);
  await waitFor(() => expect(drawn()).toBe(all), { timeout: 20_000 });
});

it("draws a card once, not again for every pair that follows, nor when another is chosen", async () => {
  render(<Panel />);
  const all = cards().length;
  colours.mockClear();
  await waitFor(
    () =>
      expect(screen.getAllByRole("button", { pressed: false }).length).toBeGreaterThanOrEqual(
        all - 1,
      ),
    { timeout: 20_000 },
  );
  expect(colours.mock.calls.length).toBeLessThanOrEqual(all);
  colours.mockClear();
  await userEvent.click(screen.getByRole("button", { name: /Daylight/ }));
  expect(screen.getByRole("button", { name: /Daylight/ })).toHaveAttribute("aria-pressed", "true");
  expect(colours.mock.calls.length, "the one left and the one chosen").toBeLessThanOrEqual(2);
});
