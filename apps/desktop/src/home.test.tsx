// The start page with more sessions than it shows at first.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it } from "vitest";
import { Home } from "./components/Home";
import type { SessionTabState } from "./components/TerminalTab";
import { Commands } from "./lib/standing";

it("puts no other session under the pointer when a hidden one fails", async () => {
  const tabs = Array.from(
    { length: 8 },
    (_, n) => ({ id: `s${n}`, title: `s${n}`, disconnectedReason: null }) as SessionTabState,
  );
  const commands = new Commands();
  const nothing = () => {};
  const { container } = render(
    <Home
      hosts={[]}
      tabs={tabs}
      activity={new Map()}
      commands={commands}
      recentIds={[]}
      lastConnected={() => ""}
      onSession={nothing}
      onOpen={nothing}
      onBrowse={nothing}
      onAdd={nothing}
    />,
  );
  const list = container.querySelector(".home-list") as HTMLElement;
  const shown = () =>
    [...container.querySelectorAll<HTMLElement>("[data-tab-id]")].map((r) => r.dataset.tabId);
  const before = shown();
  expect(before.length).toBeLessThan(8);
  fireEvent.pointerMove(list);
  act(() => commands.done("s7", { ms: 9_000, exitCode: 1 }, false));
  await screen.findByRole("heading", { name: "1 session needs you" });
  expect(shown()).toEqual(before);
  fireEvent.pointerLeave(list);
  await waitFor(() => expect(shown()[0]).toBe("s7"));
});
