"""Ten sessions while other programs take the memory away: the app gets less and less of it, then
all of it back. Fails when a session is lost, something is killed, or typing no longer arrives.

    python3 tools/e2e/squeeze.py --app <bin> --image <sshd image> --gpu

Only the app and its WebKit helpers are limited (needs systemd and cgroup v2). A limit counts
files and shared memory too, so it is larger than the PSS that bench.py reports.

systemd-oomd watches all programs of the user together and ends one of them, not always this test,
when they wait for memory more than 80 % of the time for 20 s. So a limit is lifted long before
that, and the round counts as "too tight".
"""

import os
import statistics
import subprocess
import sys
import threading
import time

import run as e2e
from bench import memory_mb
from run import DIALOG, ENTER, PASSWORD, button, field

SESSIONS = 10
LIMITS_MB = (300, 250, 200)
INSIDE = "ACORN_SQUEEZE"
LIFT_AT_PERCENT = 40
KEYS = """
const done = arguments[arguments.length - 1], times = [];
const i = document.querySelector('.pane.is-focused .xterm-helper-textarea');
i.focus();
const one = (n) => {
  if (!n) return done(times);
  const t = performance.now();
  i.dispatchEvent(new KeyboardEvent('keydown', {key: 'x', code: 'KeyX', keyCode: 88, bubbles: true}));
  i.value = 'x';
  i.dispatchEvent(new InputEvent('input', {data: 'x', inputType: 'insertText', bubbles: true}));
  requestAnimationFrame(() => requestAnimationFrame(() => {
    times.push(performance.now() - t);
    setTimeout(() => one(n - 1), 60);
  }));
};
one(40);
"""
SWITCH = """
const row = document.querySelectorAll('.tree-session')[arguments[0]];
(row.querySelector('button') || row).click();
"""
DRAWN = """
const done = arguments[arguments.length - 1];
requestAnimationFrame(() => requestAnimationFrame(() => done(1)));
"""


def group():
    with open("/proc/self/cgroup") as f:
        return "/sys/fs/cgroup" + f.read().strip().split("::")[1].removesuffix("/rest")


def put(path, text):
    with open(path, "w") as f:
        f.write(str(text))


def fence(app, work):
    """A stand-in for the app that starts it in a group of its own. Moving it there later would
    not do: memory counts where it was first used."""
    here = group()
    for name in ("rest", "app"):
        os.makedirs(f"{here}/{name}", exist_ok=True)
    with open(f"{here}/cgroup.procs") as f:
        for pid in f.read().split():
            put(f"{here}/rest/cgroup.procs", pid)
    put(f"{here}/cgroup.subtree_control", "+memory")
    os.makedirs(f"{work}/fenced", exist_ok=True)
    start = f"{work}/fenced/{os.path.basename(app)}"
    put(start, f'#!/bin/sh\necho $$ > {here}/app/cgroup.procs\nexec {app} "$@"\n')
    os.chmod(start, 0o755)
    return start, f"{here}/app"


def waiting_percent():
    """How much of the last 10 s all programs of the user waited for memory at the same time."""
    worst, here = 0.0, group()
    while "/user@" in here:
        with open(f"{here}/memory.pressure") as f:
            full = next(x for x in f if x.startswith("full"))
        worst = max(worst, float(full.split("avg10=")[1].split()[0]))
        here = os.path.dirname(here)
    return worst


class Limit:
    """Takes memory from the app, and gives it back by itself before others are in danger."""

    def __init__(self, limited):
        self.limited, self.lifted, self.over = limited, False, threading.Event()
        threading.Thread(target=self.watch, daemon=True).start()

    def watch(self):
        while not self.over.wait(0.5):
            if waiting_percent() > LIFT_AT_PERCENT:
                put(f"{self.limited}/memory.high", "max")
                self.lifted = True

    def set(self, mb):
        # Taken away by this program first, so the app doesn't have to wait for all of it.
        with open(f"{self.limited}/memory.current") as f:
            extra = int(f.read()) - (mb << 20)
        try:
            if extra > 0:
                put(f"{self.limited}/memory.reclaim", extra)
        except OSError:
            pass  # Not all of it could be had.
        self.lifted = False
        put(f"{self.limited}/memory.high", mb << 20)

    def lift(self):
        put(f"{self.limited}/memory.high", "max")
        while waiting_percent() > 5:
            time.sleep(1)


def go(args, work, cleanup):
    args.app, limited = fence(os.path.abspath(args.app), work)
    j = e2e.start(args, work, cleanup)
    a = j.app
    j.onboarding_and_import()
    for n in range(1, SESSIONS + 1):
        a.nav("Hosts")
        a.click("//button[@aria-label='Connect to e2e-pw']")
        if n == 1:
            a.click(button("Trust and connect"))
            a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
            a.click(f"{DIALOG}//input[@type='checkbox']")
            a.find(f"{DIALOG}{field('Password')}")
            a.keys(ENTER)
        e2e.wait_for(f"session {n}", lambda n=n: terminals(a) >= n, 30)
        time.sleep(1.5)

    def read(name):
        with open(f"{limited}/{name}") as f:
            return f.read().strip()

    def look(what):
        keys, switches = a.js_async(KEYS), []
        for n in (2, 5, 9, 1):
            at = time.time()
            a.js(SWITCH, n - 1)
            a.js_async(DRAWN)
            switches.append((time.time() - at) * 1000)
        killed = dict(x.split() for x in read("memory.events").splitlines())["oom_kill"]
        print(
            f"{what:16} app {memory_mb(j.home, os.path.basename(args.app)):4} MB"
            f"  swapped {int(read('memory.swap.current')) >> 20:4} MB"
            f"  key {statistics.median(keys):4.0f} ms, worst {max(keys):5.0f}"
            f"  session switch {statistics.median(switches):4.0f} ms, worst {max(switches):5.0f}",
            flush=True,
        )
        return killed == "0" and terminals(a) == SESSIONS

    time.sleep(5)
    fine = [look("no limit")]
    squeeze = Limit(limited)
    cleanup.append(squeeze.over.set)
    for limit in LIMITS_MB:
        squeeze.set(limit)
        time.sleep(10)
        fine.append(look(f"at most {limit} MB"))
        if squeeze.lifted:
            print(f"{limit} MB is too tight, lifted to keep other programs safe")
        squeeze.lift()
        if squeeze.lifted:
            break
    time.sleep(20)
    fine.append(look("no limit again"))
    a.keys(ENTER)  # Ends the line of x that the measuring typed.
    time.sleep(1)
    j.run_in_shell(j.pw, "echo alive", "/tmp/after-squeeze")
    print("PASS" if all(fine) else "FAIL: a session is gone or something was killed")
    return 0 if all(fine) else 1


def terminals(a):
    return a.js("return document.querySelectorAll('.xterm').length")


if __name__ == "__main__":
    if INSIDE not in os.environ:
        scope = ["systemd-run", "--user", "--scope", "--quiet", "-p", "Delegate=yes"]
        env = {**os.environ, INSIDE: "1"}
        again = [*scope, sys.executable, *sys.argv]
        sys.exit(subprocess.run(again, env=env, check=False).returncode)
    e2e.main(go, "squeeze", runs=1)
