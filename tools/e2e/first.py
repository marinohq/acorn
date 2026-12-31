#!/usr/bin/env python3
"""Find the slow frames the first time something is used after a start.

    python3 tools/e2e/first.py --app <binary> --image <harness image> --gpu [--runs 8] [--limit 25]

Every run starts the app afresh. Prints the longest frame of each action, and where it was:
"33@4" is 33 ms, four frames after the click. "moving" counts only the first 160 ms, in which
things slide: a skipped frame shows there, and hardly afterwards. In "nothing at all" nobody
clicks: what is late there comes from the computer or the test, not from the app.
FIRST_CSS=<rules> adds styles and FIRST_JS=<script> runs a script, to try things out without a
build. FIRST_TRACE=<action> prints what happened in each frame of it.
"""

import os
import statistics
import time

import run as e2e
from bench import wear
from run import DIALOG, ENTER, PASSWORD, button, field
from smooth import key, press

# What a frame did is only known to the page itself: notes from the places that take time.
NOTES = """
window.__notes = null;
const note = (what, ms = 0) => window.__notes?.push([performance.now(), what, ms]);
const timed = (o, k, min) => { const old = o[k]; o[k] = function (...a) {
  const t = performance.now(), r = old.apply(this, a), d = performance.now() - t;
  if (d >= min) note(k, d); return r; }; };
const raf = window.requestAnimationFrame.bind(window);
window.requestAnimationFrame = (f) => raf((n) => { const t = performance.now(); f(n);
  const d = performance.now() - t; if (d > 1.5) note('script ' + String(f).slice(0, 40), d); });
timed(Element.prototype, 'getBoundingClientRect', 0.8);
timed(HTMLCanvasElement.prototype, 'getContext', 0.8);
for (const k of ['linkProgram', 'texImage2D', 'getProgramParameter']) timed(WebGL2RenderingContext.prototype, k, 0.8);
timed(window, 'getComputedStyle', 0.5);
for (const [o, k] of [[HTMLCanvasElement, 'width'], [HTMLCanvasElement, 'height'], [HTMLElement, 'offsetWidth'],
  [HTMLElement, 'offsetHeight'], [HTMLElement, 'offsetParent'], [Element, 'clientWidth'], [Element, 'scrollHeight'],
  [Element, 'scrollTop'], [CSSStyleDeclaration, 'width']]) {
  const d = Object.getOwnPropertyDescriptor(o.prototype, k); if (!d) continue;
  const time = (f, what) => f && function (...a) { const t = performance.now(), r = f.apply(this, a),
    ms = performance.now() - t; if (ms > 0.5) note(what + ' ' + (this.className || this.tagName || ''), ms); return r; };
  Object.defineProperty(o.prototype, k, { ...d, get: time(d.get, 'read ' + k), set: time(d.set, 'set ' + k) });
}
for (const k of ['viewport', 'clear', 'drawElementsInstanced', 'bufferData', 'useProgram', 'uniform2f'])
  timed(WebGL2RenderingContext.prototype, k, 0.5);
timed(CanvasRenderingContext2D.prototype, 'clearRect', 0.5);
timed(CanvasRenderingContext2D.prototype, 'measureText', 0.5);
timed(CanvasRenderingContext2D.prototype, 'getImageData', 0.5);
new MutationObserver((all) => { let n = 0; const names = new Set();
  for (const m of all) for (const e of m.addedNodes) if (e.nodeType === 1) {
    n += 1 + e.querySelectorAll('*').length; names.add(e.tagName + '.' + (e.getAttribute('class') || '')); }
  if (n) note('new: ' + n + ' ' + [...names].slice(0, 4).join(' ')); }).observe(document, {subtree: true, childList: true});
"""
WATCH = """
const [ms, done] = arguments;
const act = () => { ACT };
const gaps = [];
let last, start;
const frame = (now) => {
  gaps.push(now - last); window.__notes?.push([now, 'frame', now - last]); last = now;
  if (now < start + ms) { requestAnimationFrame(frame); return; }
  const notes = window.__notes || []; if (window.__notes) window.__notes = null;
  done([gaps, notes.map(([at, ...n]) => [at - start, ...n])]);
};
requestAnimationFrame((now) => { last = start = now; if (window.__notes === null) window.__notes = [];
  act(); requestAnimationFrame(frame); });
"""


def measure(args, work, cleanup):
    j = e2e.start(args, work, cleanup)
    a = j.app
    wear(a)
    j.onboarding_and_import()
    a.req("POST", f"{a.path}/window/rect", {"x": 0, "y": 0, "width": 1920, "height": 1080})
    a.nav("Hosts")
    a.click("//button[@aria-label='Connect to e2e-pw']")
    a.click(button("Trust and connect"))
    a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
    a.click(f"{DIALOG}//input[@type='checkbox']")
    a.find(f"{DIALOG}{field('Password')}")
    a.keys(ENTER)
    a.find("//*[@role='tab'][contains(., 'e2e-pw')]")
    time.sleep(2)
    css, trace = os.environ.get("FIRST_CSS"), os.environ.get("FIRST_TRACE")
    if css:
        a.js(
            "const s = document.createElement('style'); s.textContent = arguments[0];"
            "document.head.append(s)",
            css,
        )
    if os.environ.get("FIRST_JS"):
        a.js(os.environ["FIRST_JS"])
    if trace:
        a.js(NOTES)
    side = key("B", "KeyB", ctrlKey=1, shiftKey=1)
    out = {}
    for name, act, ms in (
        ("nothing at all", "", 1200),
        ("open Appearance", press("Appearance"), 1000),
        ("back to the terminal", press("Terminals"), 450),
        ("Appearance again", press("Appearance"), 1000),
        ("back again", press("Terminals"), 450),
        ("hide the sidebar", side, 600),
        ("show the sidebar", side, 600),
        ("split right", press("Split right"), 1200),
        ("split down", press("Split down"), 1200),
    ):
        gaps, notes = a.js_async(WATCH.replace("ACT", act), ms)
        out[name] = gaps
        if name == trace:
            for at, what, took in notes:
                late = "  <<<<" if what == "frame" and took > 25 else ""
                print(f"  {at:6.0f}  {took:5.1f}  {what}{late}")
        time.sleep(0.5)
    return out


def first(args, work, cleanup):
    slow = []
    for name, runs in e2e.repeat(measure, args, work, cleanup).items():
        worst = [max(g) for g in runs]
        late = sum(w > (args.limit or 25) for w in worst)
        at = "  ".join(f"{max(g):.0f}@{g.index(max(g))}" for g in runs)
        moving = [max(x for i, x in enumerate(g) if sum(g[:i]) < 160) for g in runs]
        print(
            f"{name:22} {statistics.median(worst):3.0f} ms   late in {late} of {len(runs)}"
            f"   moving {statistics.median(moving):.0f}, at most {max(moving):.0f}   {at}"
        )
        if args.limit and statistics.median(worst) > args.limit:
            slow.append(name)
    return bool(slow)


if __name__ == "__main__":
    e2e.main(first, __doc__.splitlines()[0], runs=8)
