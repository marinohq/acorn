#!/usr/bin/env python3
"""Time every page and tab of the real desktop app, from the click to the new page on screen.

    python3 tools/e2e/switches.py --app <binary> --image <harness image> [--gpu] [--runs 1]

Also prints the memory before and after hundreds of switches. BENCH_LOOK=<file of a look> wears it.
Fails when a switch takes longer than --limit (ms, the median after the first visit), if given.
"""

import os
import statistics
import time

import run as e2e
from bench import memory_mb, wear
from run import DIALOG, ENTER, PASSWORD, button, field

PAGES = "Hosts,Files,Port forwarding,Snippets,Keychain,Vault,Extensions,Appearance".split(",")
TABS = "Theme,Terminal,Interface,Integrations,About,Looks".split(",")
SECTIONS = ["Files", "Details", "Terminal"]
ROUNDS = 4

# React draws a click at once, so the script is over when `click()` returns. The first timeout
# after the next frame comes when that frame has been painted.
CLICK = """
const [scope, name, done] = arguments;
const el = [...document.querySelectorAll(scope)].find((b) => b.getClientRects().length
  && (b.getAttribute('aria-label') || b.innerText).trim().startsWith(name));
if (!el) { done(null); return; }
const start = performance.now();
el.click();
const script = performance.now() - start;
// A spinner or an empty page is not the page: React's Suspense once hid a wait of 300 ms here.
const there = () => !document.querySelector('.page .boot-screen, .page:empty, .page [role=tabpanel]:empty');
const look = () => requestAnimationFrame(() => there()
  ? setTimeout(() => done([performance.now() - start, script])) : look());
look();
"""


def measure(args, work, cleanup):
    app, out = os.path.basename(args.app), {}
    j = e2e.start(args, work, cleanup)
    a = j.app
    wear(a)
    j.onboarding_and_import()
    a.req("POST", f"{a.path}/window/rect", {"x": 0, "y": 0, "width": 1920, "height": 1080})

    def go(scope, group, names, rounds=ROUNDS):
        for i in range(rounds):
            for name in names:
                took = a.js_async(CLICK, scope, name)
                assert took, f"nothing to click: {group} {name}"
                out.setdefault(f"{group}{name}", []).append((i, *took))
                time.sleep(0.3)

    # Connected, because an open terminal is behind every page.
    a.nav("Hosts")
    a.click("//button[@aria-label='Connect to e2e-pw']")
    a.click(button("Trust and connect"))
    a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
    a.keys(ENTER)
    a.find("//*[@role='tab'][contains(., 'e2e-pw')]", 60)
    time.sleep(2)
    out["memory"] = [memory_mb(j.home, app)]
    go(".server-sections button", "server: ", SECTIONS)
    go(".rail button", "", PAGES)
    go("[role=tab]", "Appearance: ", TABS)
    time.sleep(3)
    out["memory"].append(memory_mb(j.home, app))
    for _ in range(8):
        for scope, names in ((".rail button", PAGES), ("[role=tab]", TABS)):
            for name in names:
                a.js_async(CLICK, scope, name)
    time.sleep(5)
    out["memory"].append(memory_mb(j.home, app))
    return out


def switches(args, work, cleanup):
    seen = e2e.repeat(measure, args, work, cleanup)
    memory = [round(statistics.median(m)) for m in zip(*seen.pop("memory"))]
    print(f"memory in MB: {memory[0]}, after some switches {memory[1]}, after 112 more {memory[2]}")
    print("click to screen in ms    first   then   worst   of that script")
    slow = []
    for name, runs in seen.items():
        every = [visit for run in runs for visit in run]
        first = statistics.median(t for i, t, _ in every if i == 0)
        later = [(t, s) for i, t, s in every if i]
        then = statistics.median(t for t, _ in later)
        script = statistics.median(s for _, s in later)
        print(f"{name:24} {first:5.0f}  {then:5.0f}   {max(t for t, _ in later):5.0f}   {script:5.0f}")
        if args.limit and then > args.limit:
            slow.append(name)
    if slow:
        print(f"slower than {args.limit} ms: {', '.join(slow)}")
    return bool(slow)


if __name__ == "__main__":
    e2e.main(switches, __doc__.splitlines()[0], runs=1)
