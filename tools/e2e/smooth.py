#!/usr/bin/env python3
"""Count dropped frames while the real desktop app opens, closes and rearranges things.

    python3 tools/e2e/smooth.py --app <binary> --image <harness image> [--gpu] [--runs 3]

Without `--gpu` it runs under Xvfb without a graphics card: compare two builds then, and don't
read the numbers as what a person sees. A frame here is "late" after 25 ms: a 60 Hz screen has then shown the old picture twice.
"""

import statistics
import time

import run as e2e
from bench import wear
from run import DIALOG, ENTER, PASSWORD, button, field

WATCH = """
const [ms, done] = arguments;
const act = () => { ACT };
const gaps = [];
let last = performance.now();
const end = last + ms;
const frame = (now) => {
  gaps.push(now - last); last = now;
  if (now < end) requestAnimationFrame(frame); else done(gaps);
};
requestAnimationFrame((now) => { last = now; act(); requestAnimationFrame(frame); });
"""


TYPING = """
const box = document.querySelector('.pane.is-focused .xterm-helper-textarea');
[...'echo the quick brown fox'].forEach((k, i) => setTimeout(() => {
  const c = k.toUpperCase().charCodeAt(0);
  box.dispatchEvent(new KeyboardEvent('keydown', {key: k, keyCode: c, bubbles: true, cancelable: true}));
}, i * 100))"""


def key(k, code, **mods):
    flags = ", ".join(f"{m}: true" for m in mods)
    return (
        f"(document.activeElement || document.body).dispatchEvent(new KeyboardEvent('keydown', "
        f"{{ key: '{k}', code: '{code}', bubbles: true, cancelable: true, {flags} }}))"
    )


def press(name):
    return (
        "[...document.querySelectorAll('button,[role=menuitem]')].find(b => b.getClientRects().length && "
        f"(b.getAttribute('aria-label') || b.innerText).trim().startsWith('{name}')).click()"
    )


def measure(args, work, cleanup):
    out = {}
    j = e2e.start(args, work, cleanup)
    a = j.app
    wear(a)
    j.onboarding_and_import()
    # As large as the screen: the cost of drawing grows with the window.
    a.req("POST", f"{a.path}/window/rect", {"x": 0, "y": 0, "width": 1920, "height": 1080})

    def watch(name, act, ms=450):
        worst, late, frames = [], [], []
        undo = None
        if isinstance(act, tuple):
            act, undo = act
        for _ in range(3 if undo else 1):
            gaps = a.js_async(WATCH.replace("ACT", act), ms)
            worst.append(max(gaps))
            late.append(sum(g > 25 for g in gaps))
            frames.append(len(gaps))
            if undo:
                a.js(undo)
                time.sleep(0.35)
                a.gone("//*[@class='theme-sheet']")  # Or the next theme gets no circle of its own.
        out[name] = tuple(statistics.median(v) for v in (worst, late, frames))

    escape = key("Escape", "Escape")
    a.nav("Hosts")
    watch("command palette", (key("P", "KeyP", ctrlKey=1, shiftKey=1), escape))
    watch("host editor", (press("Edit e2e-pw"), escape))
    for page in ("Snippets", "Appearance", "Hosts"):
        watch(f"page: {page}", press(page))
    a.nav("Appearance")
    a.click("//*[@role='tab'][normalize-space()='Looks']")
    a.find("//*[contains(@class, 'look-card')]")
    time.sleep(1)
    card = "document.querySelectorAll('.look-card')[%d].click()"
    # Counted while it opens: a change without movement would give good numbers for nothing.
    count = "; setTimeout(() => (window.sheets = (window.sheets ?? 0) + document.querySelectorAll('.theme-sheet').length), 60)"
    watch("another theme", (card % 1 + count, card % 0), 700)
    sheets = a.js("return window.sheets")
    assert sheets == 3, f"{sheets} of 3 themes opened with movement"
    a.nav("Hosts")
    a.click("//button[@aria-label='Connect to e2e-pw']")
    a.click(button("Trust and connect"))
    a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
    a.click(f"{DIALOG}//input[@type='checkbox']")
    a.find(f"{DIALOG}{field('Password')}")
    a.keys(ENTER)
    a.find("//*[@role='tab'][contains(., 'e2e-pw')]")
    time.sleep(1)
    # What this display can do at best with a terminal on screen: nothing, then one moving dot.
    watch("still, with a terminal", "")
    dot = "document.querySelector('.statusbar').animate([{opacity: 1}, {opacity: 0.9}], 400)"
    watch("a small fade", dot)
    watch("palette over a terminal", (key("P", "KeyP", ctrlKey=1, shiftKey=1), escape))
    watch("split right", press("Split right"), 900)
    watch("split down", press("Split down"), 900)
    watch("page and back: Hosts", press("Hosts"))
    watch("page and back: terminal", press("Terminals"))
    watch("hide the sidebar", key("B", "KeyB", ctrlKey=1, shiftKey=1), 600)
    watch("show the sidebar", key("B", "KeyB", ctrlKey=1, shiftKey=1), 600)
    a.terminal_has_keyboard()
    watch("typing", TYPING, 2600)
    # The cursor jumps, and all of the text is new. Three times each, or one lucky run decides.
    enter = """document.querySelector('.pane.is-focused .xterm-helper-textarea').dispatchEvent(
      new KeyboardEvent('keydown', {key: 'Enter', keyCode: 13, bubbles: true, cancelable: true}))"""
    a.keys("\ue003" * 30)
    for name, command in (("a command", "ls -la /usr/bin | tail -60"), ("clear", "clear")):
        worst, late, frames = [], [], []
        for _ in range(3):
            a.keys(command)
            time.sleep(0.4)
            gaps = a.js_async(WATCH.replace("ACT", enter), 450)
            worst.append(max(gaps))
            late.append(sum(g > 25 for g in gaps))
            frames.append(len(gaps))
            time.sleep(0.3)
        out[name] = tuple(statistics.median(v) for v in (worst, late, frames))
    a.click("//button[@aria-label='Panels']")
    watch("zoom", press("Zoom"))
    a.click("//button[@aria-label='Panels']")
    watch("show all", press("Show all"))
    return out


def smooth(args, work, cleanup):
    print("worst frame in ms; late frames and all frames are medians")
    for name, runs in e2e.repeat(measure, args, work, cleanup).items():
        worst, late, frames = zip(*runs)
        print(
            f"{name:24} {e2e.spread([round(w) for w in worst])}"
            f"   late {statistics.median(late):g}   frames {statistics.median(frames):g}",
            flush=True,
        )
    return 0


if __name__ == "__main__":
    e2e.main(smooth, __doc__.splitlines()[0], runs=3)
