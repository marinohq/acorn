import { act, render } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import type { BackendClient } from "./api/client";
import { type SessionTabState, TerminalTab } from "./components/TerminalTab";
import { drawsWithChip, findGraphicsChip } from "./lib/graphics";
import { DEFAULT_SETTINGS, sanitizeSettings } from "./lib/settings";

const made = vi.hoisted(() => ({
  on: 0,
  ever: 0,
  atOpen: [] as number[],
  last: {} as { _renderer?: unknown },
}));
vi.mock("@xterm/addon-webgl", () => ({
  WebglAddon: class {
    constructor() {
      made.on++;
      made.ever++;
      made.last = this as { _renderer?: unknown };
    }
    onContextLoss() {}
    activate() {}
    dispose() {
      made.on--;
    }
  },
}));

const handleResize = () => {};
const setAtlas = () => {};
const chipRenderer = () => ({
  _canvas: document.createElement("canvas"),
  _gl: { viewport() {} },
  _glyphRenderer: { value: { setAtlas } },
  handleResize,
  renderRows() {},
});

// jsdom has no canvas, so opening a real terminal fails there.
vi.mock("@xterm/xterm", async (original) => {
  const real = await original<typeof import("@xterm/xterm")>();
  return {
    ...real,
    Terminal: class extends real.Terminal {
      open() {
        made.atOpen.push(made.on);
        // The real one makes its renderer only now.
        made.last._renderer = chipRenderer();
      }
    },
  };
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

// jsdom has no WebGL either; the terminal asks for it once.
HTMLCanvasElement.prototype.getContext = (() => ({ getExtension: () => null })) as never;

beforeEach(() => {
  made.ever = 0;
  made.atOpen = [];
});

// The same one each time, or every render would make a new terminal.
const subscribe = () => () => {};
const terminal = (gpuDrawing: boolean, visible = true, id = "t") => (
  <TerminalTab
    key={id}
    tab={{ ...tab, id }}
    visible={visible}
    focused
    settings={{ ...DEFAULT_SETTINGS, gpuDrawing }}
    onWrite={vi.fn(async () => {})}
    onResize={vi.fn()}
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
const settle = () => act(() => new Promise((r) => setTimeout(r, 700)));

it("draws with the graphics chip only when the setting says so, and changes at once", async () => {
  const ui = terminal;
  const { rerender } = render(ui(false));
  await settle();
  expect(made.on).toBe(0);
  rerender(ui(true));
  await settle();
  expect(made.on).toBe(1);
  rerender(ui(false));
  expect(made.on).toBe(0);
});

it("has the chip before the terminal opens, so it is never drawn the slow way first", () => {
  render(terminal(true));
  expect(made.atOpen).toEqual([1]);
});

it("keeps the chip while a panel is hidden for a moment", async () => {
  const { rerender } = render(terminal(true));
  for (const visible of [false, true, false, true]) {
    rerender(terminal(true, visible));
    await settle();
  }
  expect(made.ever).toBe(1);
  rerender(terminal(true, false));
  rerender(terminal(false, false));
  expect(made.on).toBe(0);
});

it("lets only three hidden terminals keep the chip, those seen last", async () => {
  const ids = ["a", "b", "c", "d", "e", "f"];
  const show = (shown: string) => <>{ids.map((id) => terminal(true, id === shown, id))}</>;
  const { rerender, unmount } = render(show("a"));
  for (const id of ids) {
    rerender(show(id));
    await settle();
  }
  expect(made.on).toBe(4);
  made.ever = 0;
  rerender(show("d"));
  await settle();
  expect(made.ever).toBe(0);
  rerender(show("a"));
  await settle();
  expect(made.ever).toBe(1);
  expect(made.on).toBe(4);
  unmount();
  expect(made.on).toBe(0);
});

it("follows the computer until the user decides", async () => {
  const has = (chip: boolean) =>
    findGraphicsChip({ graphicsChip: async () => chip } as unknown as BackendClient);
  await has(false);
  expect(drawsWithChip(sanitizeSettings({}))).toBe(false);
  expect(drawsWithChip(sanitizeSettings({ gpuDrawing: true }))).toBe(true);
  await has(true);
  expect(drawsWithChip(sanitizeSettings({ gpuDrawing: "no" }))).toBe(true);
  expect(drawsWithChip(sanitizeSettings({ gpuDrawing: false }))).toBe(false);
});

it("keeps the letters and the surface of a new terminal when its size changes", () => {
  made.last = {};
  render(terminal(true, true, "kept"));
  const renderer = made.last._renderer as ReturnType<typeof chipRenderer>;
  expect(renderer.handleResize).not.toBe(handleResize);
  expect(renderer._glyphRenderer.value.setAtlas).not.toBe(setAtlas);
  expect(Object.keys(Object.getOwnPropertyDescriptors(renderer._canvas))).toContain("width");
});
