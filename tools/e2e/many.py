#!/usr/bin/env python3
"""The desktop app with 300 servers: every layout, its memory, and how fast a search answers.

    python3 tools/e2e/many.py --app <binary> --image <harness image> [--gpu] [--limit 50]

Fails when a letter in a search takes longer than --limit (ms, the median), if given.
"""

import os
import statistics
import time

import run as e2e
from bench import memory_mb
from run import DIALOG, ENTER, PASSWORD, button, field

SERVERS = 300
LAYOUTS = "Servers,Focus,Den,Route,Watch".split(",")
WORDS = ["srv-217", "berlin", "zzz"]

# One letter after the other. Each is over when the frame after it has been painted.
TYPE = """
const [selector, word, done] = arguments;
const box = [...document.querySelectorAll(selector)].find((b) => b.getClientRects().length);
if (!box) { done(null); return; }
const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
const took = [];
const next = (n) => {
  if (n > word.length) { set.call(box, ''); box.dispatchEvent(new Event('input', {bubbles: true})); done(took); return; }
  const start = performance.now();
  set.call(box, word.slice(0, n));
  box.dispatchEvent(new Event('input', {bubbles: true}));
  requestAnimationFrame(() => setTimeout(() => { took.push(performance.now() - start); setTimeout(next, 40, n + 1); }));
};
next(1);
"""


def measure(args, work, cleanup):
    app, out = os.path.basename(args.app), {}
    j = e2e.start(args, work, cleanup)
    a, see = j.app, j.app.see
    with open(os.path.join(j.home, ".ssh", "config"), "a") as f:
        for n in range(SERVERS):
            town = ("berlin", "tripoli", "osaka", "lima")[n % 4]
            jump = "  ProxyJump e2e-bastion\n" if n % 3 == 0 else ""
            f.write(f"Host {town}-srv-{n}\n  HostName 10.9.{n // 250}.{n % 250 + 1}\n  User ops\n{jump}")
    a.see = lambda text, *more: see(text.replace("Imported 4 ", f"Imported {SERVERS + 4} "), *more)
    find = a.find
    # Not in sight among so many: it is searched for below.
    a.find = lambda path, *more: None if "Connect to e2e-pw" in path else find(path, *more)
    j.onboarding_and_import()
    a.see, a.find = see, find
    a.req("POST", f"{a.path}/window/rect", {"x": 0, "y": 0, "width": 1920, "height": 1080})

    def typed(name, selector):
        took = []
        for word in WORDS:
            got = a.js_async(TYPE, selector, word)
            assert got, f"no field: {name}"
            took += got
        out[name] = took

    a.nav("Hosts")
    a.find("//*[contains(@class, 'view-main')]//input[@type='search']")
    typed("search on Hosts", ".view-main input[type=search]")
    a.fill("//*[contains(@class, 'view-main')]//input[@type='search']", "e2e-pw")
    a.click("//button[@aria-label='Connect to e2e-pw']")
    a.click(button("Trust and connect"))
    a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
    a.keys(ENTER)
    a.find("//*[@role='tab'][contains(., 'e2e-pw')]", 60)
    memory = {}
    for layout in LAYOUTS:
        if not a.js("return !!document.querySelector('nav[aria-label=Main]')"):
            a.click("//button[@aria-label='All pages']")
            a.click("//*[@role='menuitem'][contains(., 'Appearance')]")
        else:
            a.nav("Appearance")
        a.click("//button[@role='tab'][normalize-space()='Interface']")
        a.click(f"//button[@role='radio'][contains(., '{layout}')]")
        a.click("//nav[@aria-label='Main']//button[@aria-label='Start']" if layout in ("Den", "Watch") else "//*[@role='tab'][contains(., 'e2e-pw')]")
        time.sleep(3)
        memory[layout] = memory_mb(j.home, app)
        if layout in ("Servers", "Den", "Watch"):
            typed(f"search beside the page: {layout}", "input[aria-label='Filter servers']")
    return {"ms": out, "memory": memory}


def many(args, work, cleanup):
    seen = e2e.repeat(measure, args, work, cleanup)
    print(f"{SERVERS} servers, one session. Memory in MB after choosing each layout in turn:")
    for layout in LAYOUTS:
        print(f"  {layout:10} {statistics.median(m[layout] for m in seen['memory']):5.0f}")
    print("one letter to screen in ms           median   worst")
    slow = []
    for name in seen["ms"][0]:
        took = [t for run in seen["ms"] for t in run[name]]
        middle = statistics.median(took)
        print(f"  {name:34} {middle:5.0f}   {max(took):5.0f}")
        if args.limit and middle > args.limit:
            slow.append(name)
    if slow:
        print(f"slower than {args.limit} ms: {', '.join(slow)}")
    return bool(slow)


if __name__ == "__main__":
    e2e.main(many, __doc__.splitlines()[0], runs=1)
