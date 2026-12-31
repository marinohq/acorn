import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { TopBar } from "./components/Shell";
import { type SessionTabState, TerminalTab } from "./components/TerminalTab";
import { DEFAULT_SETTINGS } from "./lib/settings";

const did = vi.hoisted(() => ({ steps: [] as string[], known: true }));
vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class {
    activate() {}
    dispose() {}
    fit() {
      did.steps.push("fit");
    }
  },
}));
vi.mock("./lib/cells", () => ({
  sizeFor: () => (did.known ? { cols: 100, rows: 30 } : undefined),
  rememberCells: () => did.steps.push("remember"),
}));
vi.mock("@xterm/xterm", async (original) => {
  const real = await original<typeof import("@xterm/xterm")>();
  return {
    ...real,
    Terminal: class extends real.Terminal {
      open() {
        did.steps.push("open");
      }
    },
  };
});
HTMLCanvasElement.prototype.getContext = (() => null) as never;

let frames: FrameRequestCallback[] = [];
const frame = () =>
  act(() => {
    for (const f of frames.splice(0)) f(0);
  });
beforeEach(() => {
  did.steps = [];
  frames = [];
  vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => frames.push(f));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  // jsdom lays nothing out, so every element would count as hidden.
  vi.spyOn(HTMLElement.prototype, "offsetParent", "get").mockReturnValue(document.body);
});
afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const tab: SessionTabState = {
  id: "t",
  sessionId: "s",
  hostId: "h",
  title: "box",
  subtitle: "ada@box",
  isProd: false,
  hostFingerprint: "SHA256:test",
  disconnectedReason: null,
  osc52Clipboard: false,
  confirmMultilinePaste: true,
};
const subscribe = () => () => {};
const terminal = (onResize = vi.fn()) => (
  <TerminalTab
    tab={tab}
    visible
    focused
    settings={{ ...DEFAULT_SETTINGS, gpuDrawing: false }}
    onWrite={vi.fn(async () => {})}
    onResize={onResize}
    activity="connected"
    findSignal={0}
    subscribe={subscribe}
    onFocus={vi.fn()}
    onReconnect={vi.fn()}
    onClose={vi.fn()}
    onBell={vi.fn()}
    onTitle={vi.fn()}
  />
);

it("opens a terminal whose size is known without measuring the page in the same frame", () => {
  did.known = true;
  const onResize = vi.fn();
  render(terminal(onResize));
  expect(did.steps).toEqual(["open"]);
  expect(onResize, "the server hears the size at once").toHaveBeenCalledWith("s", 100, 30);
  for (let n = 0; n < 6; n++) frame();
  expect(did.steps, "checked once, later").toEqual(["open", "fit", "remember"]);
});

it("measures at once when no size is known", () => {
  did.known = false;
  render(terminal());
  expect(did.steps.slice(0, 3)).toEqual(["open", "fit", "remember"]);
});

it("builds the tabs and the rest of the top bar in different frames", () => {
  document.documentElement.setAttribute("data-motion", "full");
  Element.prototype.animate ??= vi.fn() as never;
  render(
    <TopBar
      view="start"
      tabs={<p>the tabs</p>}
      onShowList={vi.fn()}
      onView={vi.fn()}
      onPalette={vi.fn()}
      onLock={vi.fn()}
    />,
  );
  const seen = () =>
    [screen.queryByText("the tabs"), screen.queryByLabelText("Command palette")].map(Boolean);
  const states = [seen()];
  for (let n = 0; n < 8; n++) {
    frame();
    const now = seen();
    if (`${now}` !== `${states.at(-1)}`) states.push(now);
  }
  expect(states).toEqual([
    [false, false],
    [true, false],
    [true, true],
  ]);
});
