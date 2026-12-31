#!/usr/bin/env python3
"""Measure the real desktop app: typing latency, bulk output, unlock time and memory.

    python3 tools/e2e/bench.py --app <binary> --image <harness image> [--gpu] [--runs 3]

Compare runs on the same machine only. The app runs under Xvfb with software
rendering, so use the numbers to compare two builds, not as absolute figures.
"""

import json
import os
import statistics
import time

import run as e2e
from run import DIALOG, ENTER, MASTER, PASSWORD, button, field

KEYS = 120
OUTPUT_MB = 16

# The remote side answers every byte with a new window title, which the app shows in
# the pane bar. So this times key -> SSH -> server -> SSH -> IPC -> xterm -> DOM.
ECHO = (
    "stty raw -echo; i=0; while [ $i -lt %d ]; do dd bs=1 count=1 >/dev/null 2>&1; "
    "i=$((i+1)); printf '\\033]0;n%%s\\007' $i; done; stty sane"
)

TYPE = """
const [count, done] = arguments;
const input = [...document.querySelectorAll('.xterm-helper-textarea')].find(e => e.closest('section:not([hidden])'));
const title = document.querySelector('.server-id .mono, section.pane:not([hidden]) .pane-sub');
const times = [];
let sent = 0, start = 0;
const press = () => {
  const clipboardData = new DataTransfer();
  clipboardData.setData('text/plain', 'x');
  start = performance.now();
  sent += 1;
  input.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
};
new MutationObserver((_, self) => {
  if (title.textContent !== 'n' + sent) return;
  times.push(performance.now() - start);
  if (times.length === count) { self.disconnect(); done(times); }
  else setTimeout(press, 25);
}).observe(title, { characterData: true, childList: true, subtree: true });
press();
"""

# The flood's last title says when it began, on the clock the container shares with us.
# Watching for a "started" title instead would miss time: a busy app shows it late.
FLOOD = """
const [bootMs, done] = arguments;
const title = document.querySelector('.server-id .mono, section.pane:not([hidden]) .pane-sub');
let last = performance.now(), worst = 0, frames = 0, running = true;
const began = last;
const frame = (now) => { worst = Math.max(worst, now - last); last = now; frames++; if (running) requestAnimationFrame(frame); };
requestAnimationFrame(frame);
new MutationObserver((_, self) => {
  const [word, uptime] = title.textContent.split(' ');
  if (word !== 'done') return;
  running = false;
  self.disconnect();
  done([Date.now() - (bootMs + Number(uptime) * 1000), worst, frames / ((performance.now() - began) / 1000)]);
}).observe(title, { characterData: true, childList: true, subtree: true });
"""


def memory_mb(home, app):
    """PSS of the app and its WebKit helpers, found by their throwaway HOME."""
    total, wanted = 0, f"HOME={home}".encode()
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/environ", "rb") as f:
                if wanted not in f.read().split(b"\0"):
                    continue
            # Only the app: the test also starts a display, portals and a stand-in for systemd,
            # which came to 27 MB when they were counted.
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                program = os.path.basename(f.read().split(b"\0")[0]).decode()
            if not program.startswith((app, "WebKitWebProcess", "WebKitNetworkProcess")):
                continue
            with open(f"/proc/{pid}/smaps_rollup") as f:
                total += next(int(x.split()[1]) for x in f if x.startswith("Pss:"))
        except (OSError, StopIteration):
            continue
    return round(total / 1024)


def wear(a):
    """Put on the look in BENCH_LOOK (a file of community/looks), to compare looks."""
    if path := os.environ.get("BENCH_LOOK"):
        with open(path) as f:
            look = json.load(f)
        parts = {"theme": look["mode"], "terminalTheme": look["terminal"], "uiTheme": look["ui"]}
        settings = json.dumps(parts | {"style": look["style"]})
        a.js("localStorage.setItem('acorn.settings.v1', arguments[0]); location.reload()", settings)
        time.sleep(1)
        want, got = look["style"]["panels"], a.js("return document.documentElement.dataset.panels")
        assert got == want, f"the look isn't on: {got}"


def measure(args, work, cleanup):
    app = os.path.basename(args.app)
    j = e2e.start(args, work, cleanup)
    a, out = j.app, {"launch_ms": j.app.launch_ms}
    a.req("POST", f"{a.path}/timeouts", {"script": 90_000})
    if os.environ.get("BENCH_GPU_DRAWING") == "off":
        a.js("localStorage.setItem('acorn.settings.v1', '{\"gpuDrawing\":false}'); location.reload()")
        time.sleep(1)
    wear(a)
    j.onboarding_and_import()
    time.sleep(3)
    out["idle_mb"] = memory_mb(j.home, app)

    a.click("//button[contains(@aria-label, 'Lock vault') or contains(., 'Lock')]")
    a.fill("//input[@type='password']", MASTER)
    start = time.monotonic()
    a.keys(ENTER)
    a.find("//button[@aria-label='Connect to e2e-pw']", 60)
    out["unlock_ms"] = round((time.monotonic() - start) * 1000)

    a.click("//button[@aria-label='Connect to e2e-pw']")
    a.click(button("Trust and connect"))
    a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
    a.click(f"{DIALOG}//input[@type='checkbox']")  # save it, for the extra sessions below
    a.find(f"{DIALOG}{field('Password')}")
    start = time.monotonic()
    a.keys(ENTER)
    a.find("//*[@role='tab'][contains(., 'e2e-pw')]", 60)
    out["login_ms"] = round((time.monotonic() - start) * 1000)
    time.sleep(1)

    j.pw.sh(f"cat > /tmp/echo.sh <<'X'\n{ECHO % (KEYS + 1)}\nX")
    a.keys("sh /tmp/echo.sh" + ENTER)
    time.sleep(1)
    a.keys("x")  # puts the title in place before timing starts
    title = "return document.querySelector('.server-id .mono, section.pane:not([hidden]) .pane-sub')?.textContent"
    e2e.wait_for("the first title", lambda: a.js(title) == "n1")
    script = TYPE.replace("'n' + sent", "'n' + (sent + 1)")
    times = sorted(a.js_async(script, KEYS))
    out["key_ms_median"] = round(statistics.median(times), 1)
    out["key_ms_p95"] = round(times[int(len(times) * 0.95)], 1)
    time.sleep(0.5)

    line = "\\033[32mINFO\\033[0m request handled path=/api/v1/items status=200 bytes=5120 took=12ms"
    j.pw.sh(
        "cat > /tmp/flood.sh <<'X'\nsleep 1\nread began _ </proc/uptime\n"
        f"yes \"$(printf '{line}')\" | head -c {OUTPUT_MB << 20} | tee /tmp/flood.out\n"
        "printf '\\033]0;done %s\\007' $began\nX"
    )
    a.keys("sh /tmp/flood.sh" + ENTER)
    with open("/proc/uptime") as f:
        boot_ms = time.time() * 1000 - float(f.read().split()[0]) * 1000
    total, worst, fps = a.js_async(FLOOD, boot_ms)
    size = int(j.pw.sh("wc -c < /tmp/flood.out"))
    assert size == OUTPUT_MB << 20, f"the flood was {size} bytes"
    out["output_mb_per_s"] = round(OUTPUT_MB / (total / 1000), 1)
    out["worst_frame_ms"] = round(worst)
    out["frames_per_s"] = round(fps)
    time.sleep(1)
    out["after_output_mb"] = memory_mb(j.home, app)
    for sessions in range(2, 11):
        a.nav("Hosts")
        a.click("//button[@aria-label='Connect to e2e-pw']")
        a.find(f"(//*[@role='tab'][contains(., 'e2e-pw')])[{sessions}]", 60)
        if sessions in (5, 10):
            time.sleep(1)
            out[f"sessions_{sessions}_mb"] = memory_mb(j.home, app)
    return out


def webkit_programs():
    """How many pages other programs have open in WebKit."""
    count = 0
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                count += os.path.basename(f.read().split(b"\0")[0]) == b"WebKitWebProcess"
        except OSError:
            continue
    return count


def bench(args, work, cleanup):
    others = webkit_programs()
    if others:
        # A second Acorn turned 268 MB into 206: what programs share is divided among them.
        print(f"other WebKit pages open: {others}. Memory will look smaller than it is.")
    seen = e2e.repeat(measure, args, work, cleanup)
    for name, values in seen.items():
        print(f"{name:18} {e2e.spread(values)}")
    print(json.dumps(seen), flush=True)
    return 0


if __name__ == "__main__":
    e2e.main(bench, __doc__.splitlines()[0], runs=3)
