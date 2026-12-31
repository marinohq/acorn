import { afterEach, describe, expect, it, vi } from "vitest";
import { customEnvironments, envColor, environmentNameProblem, isProtected } from "./environment";
import { applyLook, lookFromSettings, lookToCode, parseLook, readableOn, readLook } from "./look";
import { installNativeFeel } from "./nativeFeel";
import { nextReconnect } from "./reconnect";
import { DEFAULT_SETTINGS, loadUiPrefs, sanitizeSettings, UI_PREFS_STORAGE_KEY } from "./settings";
import { WriteQueue } from "./writeQueue";

const bytes = (s: string) => new TextEncoder().encode(s);

describe("WriteQueue", () => {
  it("keeps keystrokes in order and never has two calls in flight", async () => {
    const sent: string[] = [];
    let inFlight = 0;
    const queue = new WriteQueue(async (data) => {
      expect(++inFlight).toBe(1);
      await new Promise((r) => setTimeout(r, Math.random() * 3));
      sent.push(new TextDecoder().decode(data));
      inFlight--;
    });
    const all = [..."the quick brown fox"].map((c) => queue.push(bytes(c)));
    await Promise.all(all);
    expect(sent.join("")).toBe("the quick brown fox");
    expect(sent.length).toBe(2);
  });

  it("works again after a failed send", async () => {
    const send = vi.fn().mockRejectedValueOnce(new Error("gone")).mockResolvedValue(undefined);
    const queue = new WriteQueue(send);
    await expect(queue.push(bytes("a"))).rejects.toThrow("gone");
    await queue.push(bytes("b"));
    expect(send).toHaveBeenCalledTimes(2);
  });
});

describe("installNativeFeel", () => {
  let remove = () => {};
  afterEach(() => remove());
  const fire = (el: Element, e: Event) => {
    el.dispatchEvent(e);
    return e.defaultPrevented;
  };
  const key = (init: KeyboardEventInit) =>
    new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });

  it("blocks browser actions but leaves editing alone", () => {
    remove = installNativeFeel();
    document.body.innerHTML = "<p>x</p><input />";
    const p = document.querySelector("p") as Element;
    const input = document.querySelector("input") as Element;
    for (const k of ["+", "-", "0", "r", "p"])
      expect(fire(p, key({ key: k, ctrlKey: true }))).toBe(true);
    expect(fire(p, key({ key: "F5" }))).toBe(true);
    expect(fire(input, key({ key: "c", ctrlKey: true }))).toBe(false);
    expect(fire(input, key({ key: "r" }))).toBe(false);
    const wheel = (ctrlKey: boolean) =>
      new WheelEvent("wheel", { bubbles: true, cancelable: true, ctrlKey });
    expect(fire(p, wheel(true))).toBe(true);
    expect(fire(p, wheel(false))).toBe(false);
    const menu = () => new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    expect(fire(p, menu())).toBe(true);
    expect(fire(input, menu())).toBe(false);
  });
});

describe("environments", () => {
  const lab = { name: "homelab", color: "#4fcfc0", protected: false };
  const client = { name: "client-a", color: "#ff8800", protected: true };

  it("guards prod and any custom environment marked as protected", () => {
    expect([lab, client, "prod", "staging", undefined].map((e) => isProtected(e as never))).toEqual(
      [false, true, true, false, false],
    );
  });

  it("collects custom ones from hosts and rejects unusable names and colours", () => {
    const hosts = [lab, "prod", client, lab].map((environment) => ({ environment }));
    expect(customEnvironments(hosts as never)).toEqual([client, lab]);
    expect(environmentNameProblem(" Prod ")).toMatch(/built in/);
    expect(environmentNameProblem("x".repeat(25))).toMatch(/24/);
    expect(environmentNameProblem("homelab")).toBeNull();
    expect(envColor({ ...lab, color: "red;x" })).toBeUndefined();
  });
});

describe("looks", () => {
  const rgb = { r: 10, g: 20, b: 30 };
  const terminal = {
    name: "T",
    foreground: rgb,
    background: rgb,
    cursor: rgb,
    selection_background: rgb,
    ansi: Array(16).fill(rgb),
  };

  it("survive a round trip through a share code", () => {
    const mine = {
      ...DEFAULT_SETTINGS,
      terminalTheme: terminal,
      fontSize: 16,
      style: { ...DEFAULT_SETTINGS.style, accent: "#12ab34", backdrop: "grid" },
    } as typeof DEFAULT_SETTINGS;
    const look = lookFromSettings(mine, "Café ☕", "Ada");
    const back = readLook(lookToCode(look), "monospace");
    expect(back).toEqual(look);
    const applied = applyLook({ ...DEFAULT_SETTINGS, customCss: "a{}", scrollback: 900 }, back);
    expect(applied).toMatchObject({ fontSize: 16, customCss: "a{}", scrollback: 900 });
    expect(sanitizeSettings(applied).style?.accent).toBe("#12ab34");
  });

  it("keeps the font the user chose, unless the look brings one", () => {
    const mine = { ...DEFAULT_SETTINGS, fontFamily: '"Mona", monospace' };
    const look = lookFromSettings(DEFAULT_SETTINGS, "Plain", "me");
    expect(applyLook(mine, look).fontFamily).toBe('"Mona", monospace');
    const hers = lookFromSettings({ ...DEFAULT_SETTINGS, fontFamily: '"Hack"' }, "Hers", "me");
    expect(applyLook(mine, hers).fontFamily).toBe('"Hack"');
  });

  it("drop everything a stranger could abuse", () => {
    const look = parseLook(
      {
        format: "acorn-look/1",
        name: "\u202eevil\n",
        customCss: ".modal{display:none}",
        mascotUrl: "https://evil.example/p.png",
        style: { accent: "red;background:url(//evil)", radius: 1e9, backdrop: "x", panels: "x" },
        font: { family: "a;} body{background:url(//evil)", size: -4 },
      },
      "SAFE",
    );
    expect(JSON.stringify(look)).not.toMatch(/evil\.|url|display/);
    expect(look.name).toBe("evil");
    expect(look.font).toMatchObject({ family: "SAFE", size: 8 });
    expect(look.style).toMatchObject({
      accent: null,
      radius: 16,
      backdrop: "none",
      panels: "solid",
    });
  });

  it("explain what is wrong with a bad one", () => {
    expect(() => readLook("nonsense", "")).toThrow(/Couldn't read/);
    expect(() => readLook("{}", "")).toThrow(/isn't an Acorn look/);
    const bad = { format: "acorn-look/1", terminal: { ...terminal, ansi: [rgb] } };
    expect(() => readLook(JSON.stringify(bad), "")).toThrow(/colours/);
  });

  it("picks readable text for an accent", () => {
    expect(readableOn("#e2a03f")).toBe("#000000");
    expect(readableOn("#3b2fb0")).toBe("#ffffff");
  });
});

it("reconnect waits longer each time and then gives up", () => {
  const waits = Array.from({ length: 11 }, (_, i) => nextReconnect(i + 1, 0)?.at ?? null);
  expect(waits.slice(0, 5)).toEqual([1000, 2000, 4000, 8000, 15000]);
  expect(waits[10]).toBeNull();
});

it("stored workspaces are checked before use", () => {
  const ok = { id: "w", name: "Lab", tabs: [{ hostId: "h" }, {}], split: "row" };
  localStorage.setItem(
    UI_PREFS_STORAGE_KEY,
    JSON.stringify({ workspaces: [ok, null, { id: "x", name: "y", tabs: [{}] }, 4] }),
  );
  const { workspaces } = loadUiPrefs();
  localStorage.removeItem(UI_PREFS_STORAGE_KEY);
  expect(workspaces.map((w) => [w.name, w.tabs.length, w.panes])).toEqual([["Lab", 1, 0]]);
});
