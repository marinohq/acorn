#!/usr/bin/env python3
"""Run the built desktop app on a virtual old computer, and say what it used.

    python3 tools/e2e/oldpc.py --app <bin> [--memory 1024] [--speed 20] [--cpu core2duo]

A virtual machine with one processor core, little memory, no swap, no graphics chip and a
1024x768 screen. It sees this computer's programs, read-only, through a folder that forgets every
change, so nothing has to be downloaded or installed. An SSH server runs inside it as well.

--speed is the share of one core of this computer, in percent. 20 on a laptop of 2021 is about a
Pentium 4. --exact has qemu play every instruction of the old processor instead: far slower, and
it stops at instructions that processor doesn't have, which a mere share of a new one never does.

Needs qemu-system-x86_64, busybox, cpio, xz, Xvfb, WebKitWebDriver and sshd.
"""

import argparse
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
MODULES = ("netfs", "9pnet", "9pnet_virtio", "9p", "overlay")
USER, UID = "tester", 4242

# Everything the machine changes lives in its own memory.
INIT = """#!/bin/busybox sh
/bin/busybox mkdir -p /proc /sys /dev /low /mem /root
/bin/busybox mount -t proc proc /proc
/bin/busybox mount -t sysfs sys /sys
/bin/busybox mount -t devtmpfs dev /dev
for m in %s; do /bin/busybox insmod /$m.ko; done
O=trans=virtio,version=9p2000.L,msize=262144
/bin/busybox mount -t 9p -o ro,cache=loose,$O host /low || /bin/busybox poweroff -f
/bin/busybox mount -t tmpfs -o size=40m mem /mem
/bin/busybox mkdir /mem/up /mem/work
/bin/busybox mount -t overlay -o lowerdir=/low,upperdir=/mem/up,workdir=/mem/work all /root
for d in proc sys dev; do /bin/busybox mount --move /$d /root/$d; done
/bin/busybox mount -t tmpfs none /root/home
/bin/busybox mount -t tmpfs none /root/run
/bin/busybox mount -t tmpfs -o size=200m,mode=1777 none /root/tmp
/bin/busybox mkdir -p /root/dev/pts /root/dev/shm /root/run/pc /root/run/sshd
/bin/busybox mount -t devpts -o ptmxmode=666,mode=620,gid=5 none /root/dev/pts
/bin/busybox mount -t tmpfs -o mode=1777 none /root/dev/shm
/bin/busybox mount -t 9p -o rw,$O pc /root/run/pc
exec /bin/busybox switch_root /root /bin/bash /run/pc/start.sh
"""

START = """export PATH=/usr/bin:/usr/sbin LANG=C.UTF-8 HOME=/run
trap 'busybox poweroff -f' EXIT
busybox ip link set lo up; busybox hostname oldpc
ln -sf /proc/self/fd /dev/fd
mkdir -p /home/tester/.ssh /tmp/.X11-unix /etc/oldpc; chmod 1777 /tmp/.X11-unix
grep -v '^tester:' /etc/passwd > /run/passwd; echo 'tester:x:4242:4242::/home/tester:/bin/bash' >> /run/passwd
rm -f /etc/passwd /etc/shadow; cp /run/passwd /etc/passwd; chmod 644 /etc/passwd
echo "tester:$(cat /run/pc/hash):20000:0:99999:7:::" > /etc/shadow; chmod 600 /etc/shadow
ssh-keygen -q -t ed25519 -N '' -f /run/hostkey
ssh-keygen -q -t ed25519 -N '' -f /home/tester/.ssh/id_ed25519
cp /home/tester/.ssh/id_ed25519.pub /home/tester/.ssh/authorized_keys
chown -R 4242:4242 /home/tester; chmod 700 /home/tester /home/tester/.ssh
/usr/sbin/sshd -f /dev/null -h /run/hostkey -p 2222 -o UsePAM=no -o PidFile=none \\
  -o PasswordAuthentication=yes -o Subsystem='sftp internal-sftp' -E /run/pc/out/sshd.log
cat /proc/cpuinfo | grep -m1 'model name'; grep MemTotal /proc/meminfo
cd /tmp
busybox su tester -s /bin/bash -c 'PATH=/usr/bin:/usr/sbin exec /usr/bin/python3 /run/pc/e2e/oldpc.py --inside' 2>&1 | tee /run/pc/out/log.txt
dmesg | grep -iE 'out of memory|oom|invalid opcode|segfault' | tail -5
"""


def meminfo(name):
    with open("/proc/meminfo") as f:
        return int(re.search(rf"^{name}:\s+(\d+)", f.read(), re.M)[1]) // 1024


def inside():
    """The part that runs in the machine."""
    sys.path.insert(0, "/run/pc/e2e")
    import bench
    import run as e2e

    home = f"/home/{USER}"

    class Local:
        name = "sshd"
        port = 2222

        def __init__(self, *_):
            pass

        def sh(self, script):
            script = script.replace("/harness/id_ed25519", f"{home}/.ssh/id_ed25519")
            return subprocess.run(["sh", "-c", script], capture_output=True, text=True).stdout.strip()

        def stop(self):
            pass

    e2e.Server = Local
    e2e.App.patience = 1200
    opened = []
    first = e2e.App.__init__

    def remember(app, *args):
        first(app, *args)
        opened[:] = [app]

    e2e.App.__init__ = remember
    # A slow computer takes longer for everything; that is what is being measured.
    real_wait = e2e.wait_for
    e2e.wait_for = lambda what, check, timeout=15: real_wait(what, check, timeout * SLOWER)
    with open("/run/pc/slower") as f:
        SLOWER = float(f.read())

    with open("/run/pc/settings.json") as f:
        settings = json.load(f)
    args = argparse.Namespace(
        app="/run/pc/app/acorn",
        engine="",
        image="",
        gpu=False,
        screen="1024x768",
        artifacts="/run/pc/out",
        until=None,
    )
    lowest = [meminfo("MemAvailable")]
    before, done = lowest[0], threading.Event()

    def watch():
        while not done.wait(0.5):
            lowest[0] = min(lowest[0], meminfo("MemAvailable"))

    threading.Thread(target=watch, daemon=True).start()
    work, cleanup, out = tempfile.mkdtemp(), [], {}
    code = 1
    try:
        measure(e2e, bench, args, work, cleanup, settings, out)
        code = 0
    except Exception:
        for app in opened:
            app.shot("/run/pc/out/failed.png")
        raise
    finally:
        done.set()
        out |= {"free_before_mb": before, "least_free_mb": lowest[0]}
        for name, value in out.items():
            print(f"{name:22} {value}", flush=True)
        for fn in reversed(cleanup):
            fn()
        print(f"RESULT {code} {json.dumps(out)}", flush=True)


# As in bench.py, but in one program: starting two for every key would be most of the time here.
ECHO = """import os, sys, termios, tty
old = termios.tcgetattr(0)
tty.setraw(0)
for i in range(1, %d):
    os.read(0, 1)
    os.write(1, b"\\033]0;n%%d\\007" %% i)
termios.tcsetattr(0, termios.TCSANOW, old)
"""


def phases(a):
    """How long the program took to open its page, and the page to draw something. In ms."""
    with open("/proc/stat") as f:
        boot = int(re.search(r"^btime (\d+)", f.read(), re.M)[1])
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/stat") as f:
                stat = f.read()
        except OSError:
            continue
        if "(acorn)" in stat:
            began = boot * 1000 + int(stat.rsplit(")", 1)[1].split()[19]) * 10
            page, paint, loaded = a.js(
                "const n = performance.getEntriesByType('navigation')[0];"
                "return [performance.timeOrigin, performance.getEntriesByType('paint')[0]?.startTime, n.domContentLoadedEventEnd]"
            )
            return {"page_opens": round(page - began), "drawn": round(paint or 0), "loaded": round(loaded)}
    return {}


def measure(e2e, bench, args, work, cleanup, settings, out):
    from run import DIALOG, ENTER, PASSWORD, button, field

    j = e2e.start(args, work, cleanup)
    a = j.app
    out["launch_ms"], out["launch"] = a.launch_ms, phases(a)
    a.req("POST", f"{a.path}/window/rect", {"x": 0, "y": 0, "width": 1024, "height": 768})
    a.req("POST", f"{a.path}/timeouts", {"script": 1_200_000})
    if settings:
        a.js("localStorage.setItem('acorn.settings.v1', arguments[0]); location.reload()", json.dumps(settings))
        time.sleep(3)
    j.onboarding_and_import()
    time.sleep(3)
    app = "acorn"
    out["idle_mb"] = bench.memory_mb(j.home, app)
    a.click("//button[@aria-label='Connect to e2e-pw']")
    a.click(button("Trust and connect"))
    a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
    a.click(f"{DIALOG}//input[@type='checkbox']")
    start = time.monotonic()
    a.keys(ENTER)
    a.find("//*[@role='tab'][contains(., 'e2e-pw')]", 60)
    out["login_ms"] = round((time.monotonic() - start) * 1000)
    time.sleep(2)
    out["one_session_mb"] = bench.memory_mb(j.home, app)
    a.shot(f"{args.artifacts}/session.png")

    def ticks():
        total = 0
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                with open(f"/proc/{pid}/environ", "rb") as f:
                    if f"HOME={j.home}".encode() not in f.read().split(b"\0"):
                        continue
                with open(f"/proc/{pid}/stat") as f:
                    total += sum(map(int, f.read().rsplit(")", 1)[1].split()[11:13]))
            except OSError:
                continue
        return total

    before = ticks()
    time.sleep(10)
    out["cpu_at_rest_percent"] = (ticks() - before) / 10

    with open("/tmp/echo.sh", "w") as f:
        f.write(ECHO % (bench.KEYS + 2))
    a.keys("python3 /tmp/echo.sh; read done" + ENTER)
    time.sleep(5)
    a.keys("x")
    title = "return document.querySelector('.server-id .mono, section.pane:not([hidden]) .pane-sub')?.textContent"
    e2e.wait_for("the first title", lambda: a.js(title) == "n1")
    times = sorted(a.js_async(bench.TYPE.replace("'n' + sent", "'n' + (sent + 1)"), bench.KEYS))
    out["key_ms_median"] = round(statistics.median(times), 1)
    out["key_ms_p95"] = round(times[int(len(times) * 0.95)], 1)
    a.keys(ENTER)
    time.sleep(1)

    size = 4  # MB: a big log, on a slow machine
    with open("/tmp/flood.sh", "w") as f:
        f.write(
            "sleep 1\nread began _ </proc/uptime\n"
            "yes \"$(printf '\\033[32mINFO\\033[0m request handled path=/api/v1/items status=200 took=12ms')\""
            f" | head -c {size << 20}\nprintf '\\033]0;done %s\\007' $began\nread done\n"  # or the next prompt's title replaces it
        )
    a.keys("sh /tmp/flood.sh" + ENTER)
    with open("/proc/uptime") as f:
        boot_ms = time.time() * 1000 - float(f.read().split()[0]) * 1000
    total, worst, fps = a.js_async(bench.FLOOD, boot_ms)
    a.keys(ENTER)
    out |= {
        "output_mb_per_s": round(size / (total / 1000), 1),
        "worst_frame_ms": round(worst),
        "frames_per_s": round(fps),
    }
    pages = []
    import switches

    a.nav("Appearance")
    a.find("//button[@role='tab'][normalize-space()='About']")
    for _ in range(2):
        for scope, names in ((".rail button", switches.PAGES), ("[role=tab]", switches.TABS)):
            for name in names:
                pages.append((round(a.js_async(switches.CLICK, scope, name)[0]), name))
    pages.sort()
    out["page_ms_median"], out["page_ms_worst"] = pages[len(pages) // 2][0], pages[-1]
    for n in range(2, 6):
        a.nav("Hosts")
        a.click("//button[@aria-label='Connect to e2e-pw']")
        a.find(f"(//*[@role='tab'][contains(., 'e2e-pw')])[{n}]", 60)
        a.keys("seq 1 20000" + ENTER)
        time.sleep(3)
    out["five_sessions_mb"] = bench.memory_mb(j.home, app)
    a.shot(f"{args.artifacts}/five.png")
    a.quit()
    time.sleep(2)
    a = j.app = j.reopen()
    out["second_launch_ms"], out["second_launch"] = a.launch_ms, phases(a)
    a.fill("//input[@type='password']", e2e.MASTER)
    start = time.monotonic()
    a.keys(ENTER)
    a.find("//nav[@aria-label='Main']", 60)
    out["unlock_ms"] = round((time.monotonic() - start) * 1000)


def build(work, app):
    """The kernel's first file system, and the folder shared with the machine."""
    release = platform.release()
    root, pc = os.path.join(work, "init"), os.path.join(work, "pc")
    os.makedirs(os.path.join(root, "bin"))
    for d in ("app", "out", "e2e"):
        os.makedirs(os.path.join(pc, d))
    os.chmod(os.path.join(pc, "out"), 0o777)
    os.chmod(pc, 0o755)
    shutil.copy(shutil.which("busybox"), os.path.join(root, "bin", "busybox"))
    for name in MODULES:
        found = subprocess.run(
            ["find", f"/lib/modules/{release}/kernel", "-name", f"{name}.ko*"],
            capture_output=True, text=True, check=True,
        ).stdout.split()
        assert found, f"this kernel has no {name} module"
        with open(os.path.join(root, f"{name}.ko"), "wb") as f:
            tool = {"xz": ["xz", "-dc"], "zst": ["zstd", "-dc"]}.get(found[0].rsplit(".", 1)[1], ["cat"])
            subprocess.run([*tool, found[0]], stdout=f, check=True)
    with open(os.path.join(root, "init"), "w") as f:
        f.write(INIT % " ".join(MODULES))
    os.chmod(os.path.join(root, "init"), 0o755)
    image = os.path.join(work, "init.cpio")
    names = subprocess.run(["find", "."], cwd=root, capture_output=True, check=True).stdout
    with open(image, "wb") as f:
        subprocess.run(["cpio", "-o", "-H", "newc", "--quiet"], cwd=root, input=names, stdout=f, check=True)
    shutil.copy(app, os.path.join(pc, "app", "acorn"))
    for name in os.listdir(HERE):
        if name.endswith(".py"):
            shutil.copy(os.path.join(HERE, name), os.path.join(pc, "e2e", name))
    with open(os.path.join(pc, "start.sh"), "w") as f:
        f.write(START)
    sys.path.insert(0, HERE)
    from run import PASSWORD

    hashed = subprocess.run(["openssl", "passwd", "-6", PASSWORD], capture_output=True, text=True, check=True)
    with open(os.path.join(pc, "hash"), "w") as f:
        f.write(hashed.stdout.strip())
    return f"/lib/modules/{release}/vmlinuz", image, pc


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--app", required=True, help="built desktop binary")
    p.add_argument("--memory", type=int, default=1024, help="MB in the whole computer")
    p.add_argument("--speed", type=int, default=20, help="percent of one core of this computer")
    p.add_argument("--cpu", default="core2duo", help="see qemu-system-x86_64 -cpu help")
    p.add_argument("--exact", action="store_true", help="play every instruction, very slowly")
    p.add_argument("--settings", default="{}", help="the app's settings, as JSON")
    p.add_argument("--artifacts", help="where the pictures and logs go")
    p.add_argument("--timeout", type=int, default=900, help="seconds")
    args = p.parse_args()
    work, neighbour = tempfile.mkdtemp(prefix="acorn-oldpc-"), None
    try:
        kernel, image, pc = build(work, os.path.abspath(args.app))
        with open(os.path.join(pc, "settings.json"), "w") as f:
            json.dump(json.loads(args.settings), f)
        with open(os.path.join(pc, "slower"), "w") as f:
            f.write("40" if args.exact else "6")
        share = "local,security_model=none,multidevs=remap"
        qemu = [
            "qemu-system-x86_64", "-nodefaults", "-no-user-config", "-display", "none", "-no-reboot",
            "-m", str(args.memory), "-smp", "1", "-cpu", args.cpu,
            "-accel", "tcg" if args.exact else "kvm",
            "-kernel", kernel, "-initrd", image,
            "-append", "console=ttyS0 quiet selinux=0 audit=0 panic=1", "-serial", "stdio",
            "-fsdev", f"{share},id=host,path=/,readonly=on", "-device", "virtio-9p-pci,fsdev=host,mount_tag=host",
            "-fsdev", f"{share},id=pc,path={pc}", "-device", "virtio-9p-pci,fsdev=pc,mount_tag=pc",
        ]
        if not args.exact and args.speed < 100:
            # A busy neighbour on the same core takes the rest. A plain limit (CPUQuota) made this
            # laptop lower its clock as well: 20 % came out as 7.
            def share(weight, name):
                own = ["systemd-run", "--user", "--scope", "--quiet", f"--unit={name}-{os.getpid()}"]
                return [*own, "-p", f"CPUWeight={weight}", "taskset", "-c", str(os.cpu_count() - 1)]

            loop = ["sh", "-c", "while :; do :; done"]
            limited = ["timeout", str(args.timeout + 30), *loop]
            neighbour = subprocess.Popen([*share(100 - args.speed, "acorn-neighbour"), *limited])
            qemu = [*share(args.speed, "acorn-oldpc"), *qemu]
        out = subprocess.run(qemu, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, text=True, timeout=args.timeout, errors="replace").stdout
        print(out)
        if args.artifacts:
            shutil.copytree(os.path.join(pc, "out"), args.artifacts, dirs_exist_ok=True)
        sys.exit(0 if "RESULT 0" in out else 1)
    finally:
        if neighbour:
            neighbour.terminate()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    inside() if "--inside" in sys.argv else main()
