#!/usr/bin/env python3
"""Do one thing over and over in the real desktop app, and see whether memory keeps growing.

    python3 tools/e2e/leaks.py --app <binary> --image <harness image> [--gpu]

WebKitGTK can keep what was removed from the page (animations, forms, a picture of the sidebar),
a quarter of a megabyte at a time. That only shows when the same thing is done hundreds of times.
LEAKS_ONLY=pages LEAKS_ROUNDS=36 repeats one of them for longer: a leak goes on growing, a cache stops.
Fails when the median of the last rounds is more than --limit MB (20) above that of the first ones,
and still is after three times as many rounds: WebKit gives memory back late, in steps of up to 60 MB.
"""

import os
import statistics
import time

import run as e2e
from bench import memory_mb
from run import DIALOG, ENTER, PASSWORD, button, field
from smooth import key, press
from switches import CLICK, PAGES, TABS

ROUNDS = int(os.environ.get("LEAKS_ROUNDS", 12))
ONLY = os.environ.get("LEAKS_ONLY", "").split()
ESCAPE = key("Escape", "Escape")


def leaks(args, work, cleanup):
    j = e2e.start(args, work, cleanup)
    a, app = j.app, os.path.basename(args.app)
    j.onboarding_and_import()
    a.req("POST", f"{a.path}/window/rect", {"x": 0, "y": 0, "width": 1920, "height": 1080})
    a.nav("Hosts")
    a.click("//button[@aria-label='Connect to e2e-pw']")
    a.click(button("Trust and connect"))
    a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
    a.click(f"{DIALOG}//input[@type='checkbox']")
    a.find(f"{DIALOG}{field('Password')}")
    a.keys(ENTER)
    a.find("//*[@role='tab'][contains(., 'e2e-pw')]", 60)
    time.sleep(2)

    def there_and_back(there, back, seen, wait=0.25):
        """`seen` counts something on the page, and must change, or nothing was tested."""
        before = a.js(f"return {seen}")
        a.js(there)
        time.sleep(wait)
        assert a.js(f"return {seen}") != before, f"nothing happened: {there}"
        a.js(back)
        time.sleep(0.25)

    def pages():
        for scope, names in ((".rail button", PAGES), ("[role=tab]", TABS)) * 3:
            if names is TABS:
                a.find("//*[@role='tab'][normalize-space()='Theme']")
            for name in names:
                assert a.js_async(CLICK, scope, name), f"no button {name}"

    def times(n, *what):
        return lambda: [there_and_back(*what) for _ in range(n)]

    def themes():
        """A light look and a dark one. Each opens in a circle that has to be gone afterwards."""
        a.nav("Appearance")
        a.click("//*[@role='tab'][normalize-space()='Looks']")
        a.find("//*[contains(@class, 'look-card')]")
        card = "document.querySelectorAll('.look-card')[%d].click()"
        ground = "getComputedStyle(document.documentElement).getPropertyValue('--bg-canvas')"
        before, circles = a.js(f"return {ground}"), 0
        for n in (1, 0) * 8:
            a.js(card % n)
            circles += a.js("return document.querySelectorAll('.theme-sheet').length")
            a.gone("//*[@class='theme-sheet' or @class='theme-glow']")
            e2e.wait_for("the colours", lambda: (a.js(f"return {ground}") != before) == (n == 1))
        # A very slow computer stops moving things.
        assert circles > 0 or "ACORN_WEAK" in os.environ, "no theme opened in a circle"

    side = key("B", "KeyB", ctrlKey=1, shiftKey=1)
    count = "document.querySelectorAll('%s').length"
    # `pages` ends in Appearance, so what needs the terminal comes first.
    todo = {
        "sidebar": times(16, side, side, count % ".sidebar"),
        "split": times(
            6, press("Split right"), key("W", "KeyW", ctrlKey=1, shiftKey=1), count % ".slot .xterm", 1.0
        ),
        "palette": times(16, key("P", "KeyP", ctrlKey=1, shiftKey=1), ESCAPE, count % "[role=dialog]"),
        "pages": pages,
        "themes": themes,
    }
    grew = {}
    limit = args.limit or 20
    for name, act in todo.items():
        if ONLY and name not in ONLY:
            continue
        seen = []
        for more in (ROUNDS, 2 * ROUNDS):
            for _ in range(more):
                act()
                time.sleep(2)
                seen.append(memory_mb(j.home, app))
            # The first rounds fill caches.
            grew[name] = statistics.median(seen[-4:]) - statistics.median(seen[2:6])
            print(f"{name:10} {grew[name]:+5.0f} MB   {' '.join(f'{m:.0f}' for m in seen)}", flush=True)
            if grew[name] <= limit:
                break
    over = [n for n, mb in grew.items() if mb > limit]
    if over:
        print(f"memory keeps growing: {', '.join(over)}")
    return 1 if over else 0


if __name__ == "__main__":
    e2e.main(leaks, __doc__.splitlines()[0], runs=1)
