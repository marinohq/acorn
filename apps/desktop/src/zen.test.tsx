import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

const user = userEvent.setup();
const zenKey = () => fireEvent.keyDown(window, { key: "Z", ctrlKey: true, shiftKey: true });
const shell = () => document.querySelector(".shell");
const leave = () => screen.queryAllByRole("button", { name: "Leave zen mode" });

async function open(sessions = 1) {
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  await backend.importOpenSshDefaults();
  render(<App client={backend} />);
  const nav = await screen.findByRole("navigation", { name: "Main" });
  for (let n = 1; n <= sessions; n++) {
    await user.click(within(nav).getByRole("button", { name: /^Hosts/ }));
    await user.click(
      (await screen.findAllByRole("button", { name: /^Connect to / }))[0] as Element,
    );
    await waitFor(() => expect(document.querySelectorAll("section.pane")).toHaveLength(n));
  }
}

describe("zen mode", () => {
  beforeEach(() => localStorage.clear());

  // It floated over the bar's own buttons, so neither could be read.
  it("has its way out inside the terminal's bar, beside the other buttons", async () => {
    await open();
    zenKey();
    expect(shell()).toHaveClass("is-zen");
    expect(leave()).toHaveLength(1);
    const bar = leave()[0]?.closest(".pane-bar") as HTMLElement;
    expect(within(bar).getByRole("button", { name: "Find in terminal" })).toBeInTheDocument();
    await user.click(leave()[0] as Element);
    expect(shell()).not.toHaveClass("is-zen");
    expect(leave()).toHaveLength(0);
  });

  it("has one way out with several panels, in the bar at the top right", async () => {
    await open(2);
    await user.click(screen.getByRole("button", { name: "Split right" }));
    zenKey();
    const bars = [...document.querySelectorAll<HTMLElement>(".slot:not([hidden]) > .pane-bar")];
    expect(bars).toHaveLength(2);
    expect(leave()).toHaveLength(1);
    const slot = leave()[0]?.closest<HTMLElement>(".slot");
    expect(slot?.style.left).toBe("50%");
  });

  it("is for terminals only: other pages keep their navigation", async () => {
    await open();
    zenKey();
    fireEvent.keyDown(window, { key: "P", ctrlKey: true, shiftKey: true });
    await user.type(await screen.findByRole("combobox"), "Snippets");
    await user.keyboard("{Enter}");
    await screen.findByRole("navigation", { name: "Main" });
    expect(shell()).not.toHaveClass("is-zen");
    // From there the key goes to zen, not out of a zen nobody sees.
    zenKey();
    expect(shell()).toHaveClass("is-zen");
  });
});
