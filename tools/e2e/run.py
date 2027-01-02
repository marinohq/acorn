#!/usr/bin/env python3
"""End-to-end journeys: the real desktop app against real OpenSSH servers.

Run through `./dev e2e`. Needs Linux with Xvfb, WebKitWebDriver (webkit2gtk) and
podman or docker. Nothing touches the user's own ~/.ssh, agent, vault or display:
the app gets a throwaway HOME, and the servers are private containers on random
loopback ports. Results are checked on the server or on disk where possible, not
only in the UI.
"""

import glob
import argparse
import base64
import ctypes
import fcntl
import hmac
import json
import os
import queue
import shutil
import signal
import socket
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import zlib
import urllib.error
import urllib.request

ELEM = "element-6066-11e4-a52e-4f735466cecf"
ENTER, CTRL, SHIFT, PAGE_UP = "\ue007", "\ue009", "\ue008", "\ue00e"
MASTER = "e2e-master-passphrase"
OTHER_MASTER = "another good password for work"
PASSWORD = "e2e-server-password"
FONT = ("..", "..", "apps", "desktop", "node_modules", "@fontsource", "ibm-plex-sans", "files")
FONT += ("ibm-plex-sans-latin-400-normal.woff2",)
TOTP_SECRET = "JBSWY3DPEHPK3PXP"


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_for(what, check, timeout=15):
    end = time.monotonic() + timeout
    while True:
        value = check()
        if value:
            return value
        if time.monotonic() > end:
            raise AssertionError(f"timed out after {timeout}s waiting for {what}")
        time.sleep(0.1)


def port_open(port):
    with socket.socket() as s:
        s.settimeout(0.5)
        return s.connect_ex(("127.0.0.1", port)) == 0


def ssh_banner(port):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=2) as s:
            s.settimeout(2)
            return s.recv(64).startswith(b"SSH-2.0-")
    except OSError:
        return False


def totp():
    digest = hmac.digest(
        base64.b32decode(TOTP_SECRET), struct.pack(">Q", int(time.time()) // 30), "sha1"
    )
    at = digest[19] & 15
    code = struct.unpack(">I", digest[at : at + 4])[0] & 0x7FFFFFFF
    return f"{code % 1_000_000:06}"


def wait_for_mosh_port():
    """Mosh answers on one fixed port. Two runs at once would share it, and one of them fails."""
    path = os.path.join(tempfile.gettempdir(), f"acorn-e2e-mosh-{os.getuid()}.lock")
    lock = open(path, "w")  # Held until this process ends, however it ends.
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        print("waiting for another run to end: both need UDP port 60001", flush=True)
        fcntl.flock(lock, fcntl.LOCK_EX)
    return lock


class Server:
    """One throwaway sshd container."""

    def __init__(self, engine, image, auth):
        self.engine, self.name = engine, f"proj-e2e-{auth}-{os.getpid()}"
        self.port = free_port()
        env = {"AUTH": auth, "TEST_PASSWORD": PASSWORD, "TEST_TOTP_SECRET": TOTP_SECRET}
        subprocess.run(
            [engine, "run", "-d", "--rm", "--name", self.name, "--memory=128m", "--pids-limit=64"]
            + ["-p", f"127.0.0.1:{self.port}:22"]
            + (["-p", "127.0.0.1:60001:60001/udp"] if auth == "password" else [])  # Mosh
            + [a for k, v in env.items() for a in ("-e", f"{k}={v}")]
            + ["-v", "proj-harness-keys:/harness:ro", image],
            check=True,
            stdout=subprocess.DEVNULL,
        )

    def sh(self, script):
        out = subprocess.run(
            [self.engine, "exec", self.name, "sh", "-c", script], capture_output=True, text=True
        )
        return out.stdout.strip()

    def stop(self):
        subprocess.run([self.engine, "rm", "-f", self.name], capture_output=True)


class SlowLink:
    """A port in front of a server where every byte arrives late, as on bad Wi-Fi."""

    def __init__(self, port, delay):
        self.delay, self.to = delay, port
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            try:
                here = self.listener.accept()[0]
            except OSError:
                return
            there = socket.create_connection(("127.0.0.1", self.to))
            for source, sink in ((here, there), (there, here)):
                sink.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                waiting = queue.Queue()
                threading.Thread(target=self.read, args=(source, waiting), daemon=True).start()
                threading.Thread(target=self.write, args=(waiting, sink), daemon=True).start()

    def read(self, source, waiting):
        data = b"-"
        while data:
            try:
                data = source.recv(65536)
            except OSError:
                data = b""
            waiting.put((time.monotonic() + self.delay, data))

    def write(self, waiting, sink):
        while True:
            due, data = waiting.get()
            time.sleep(max(0, due - time.monotonic()))
            try:
                if not data:
                    return sink.shutdown(socket.SHUT_RDWR)
                sink.sendall(data)
            except OSError:
                return

    def stop(self):
        self.listener.close()


# The password in the message that becomes a host.
IN_MESSAGE = "Xk9#mQ2v-from-chat"


class App:
    """Minimal W3C WebDriver client for the app under WebKitWebDriver."""

    patience = 60  # seconds for one answer

    def __init__(self, base, binary, args=()):
        self.base = base
        caps = {"webkitgtk:browserOptions": {"binary": binary, "args": list(args)}}
        began = time.monotonic()
        session = self.req("POST", "/session", {"capabilities": {"alwaysMatch": caps}})
        self.launch_ms = round((time.monotonic() - began) * 1000)
        self.path = f"/session/{session['sessionId']}"

    def req(self, method, path, body=None):
        data = None if body is None else json.dumps(body).encode()
        headers = {"Content-Type": "application/json"}
        r = urllib.request.Request(self.base + path, data, headers, method=method)
        try:
            with urllib.request.urlopen(r, timeout=self.patience) as resp:
                return json.loads(resp.read() or b"{}").get("value")
        except urllib.error.HTTPError as e:
            # Or a mistake in a script would only be "Internal Server Error".
            body = e.read()
            e.read = lambda *_: body
            e.msg = f"{e.msg}: {body.decode(errors='replace')[:300]}"
            raise

    def js(self, script, *args):
        body = {"script": script, "args": list(args)}
        return self.req("POST", f"{self.path}/execute/sync", body)

    def js_async(self, script, *args):
        """Run a script that calls its last argument when it is done."""
        body = {"script": script, "args": list(args)}
        return self.req("POST", f"{self.path}/execute/async", body)

    def text(self):
        return self.js("return document.body.innerText")

    def find(self, xpath, timeout=15):
        def look():
            try:
                body = {"using": "xpath", "value": xpath}
                found = self.req("POST", f"{self.path}/element", body)[ELEM]
                shown = self.js(
                    "return arguments[0].getClientRects().length > 0", {ELEM: found}
                )
                return found if shown else None
            except urllib.error.HTTPError:
                return None

        return wait_for(xpath, look, timeout)

    def click(self, xpath):
        # Views animate and re-render, so a found element can go stale: try again.
        why = ["never found"]

        def attempt():
            try:
                found = self.find(xpath)
                # A dialog slides in. A click before it stands still misses, which nobody could
                # do by hand: press and release would have to fit in a few milliseconds.
                place = "const r = arguments[0].getBoundingClientRect(); return [r.x, r.y, r.width]"
                before = self.js(place, {ELEM: found})
                time.sleep(0.02)
                after = self.js(place, {ELEM: found})
                if after != before:
                    why[0] = f"it moves, from {before} to {after}"
                    return False
                self.req("POST", f"{self.path}/element/{found}/click", {})
                return True
            except urllib.error.HTTPError as e:
                why[0] = e.read().decode(errors="replace")[:300]
                if "not interactable" in why[0]:
                    # Messages make the page shorter, and half a button can end up below its
                    # edge. The driver calls that visible; a person would scroll.
                    self.js("arguments[0].scrollIntoView({block: 'center'})", {ELEM: found})
                    print(f"     scrolled to {xpath}", flush=True)
                return False

        try:
            wait_for(f"a click on {xpath}", attempt)
        except AssertionError as e:
            raise AssertionError(f"{e}. Last try: {why[0]}") from None

    def fill(self, xpath, value):
        def attempt():
            try:
                el = f"{self.path}/element/{self.find(xpath)}"
                if value:
                    self.req("POST", f"{el}/clear", {})
                    self.req("POST", f"{el}/value", {"text": value})
                else:
                    # "clear" alone empties the box without the page noticing: Ctrl+A, Backspace.
                    self.req("POST", f"{el}/value", {"text": "\ue009a\ue000\ue003"})
                # On a busy machine the page can put the old text back between the two.
                return self.js("return arguments[0].value", {ELEM: el.rsplit("/", 1)[1]}) == value
            except urllib.error.HTTPError:
                return False

        wait_for(f"typing into {xpath}", attempt)

    def choose(self, label, option):
        """Pick an option of the dropdown with this label."""
        self.click(f"//button[@role='combobox'][../label[normalize-space()='{label}']]")
        self.click(f"//*[@role='option'][contains(., '{option}')]")

    def keys(self, text):
        actions = [{"type": t, "value": c} for c in text for t in ("keyDown", "keyUp")]
        source = {"type": "key", "id": "kb", "actions": actions}
        self.req("POST", f"{self.path}/actions", {"actions": [source]})

    def chord(self, *keys):
        """Hold keys down one after the other, then let them go."""
        actions = [{"type": "keyDown", "value": k} for k in keys]
        actions += [{"type": "keyUp", "value": k} for k in reversed(keys)]
        source = {"type": "key", "id": "kb", "actions": actions}
        self.req("POST", f"{self.path}/actions", {"actions": [source]})

    def ctrl_click_cell(self, column, row):
        """Ctrl+click a character of the focused terminal, both counted from 0."""
        x, y = self.js(
            "const t = document.querySelector('.pane.is-focused .xterm');"
            "const s = t.querySelector('.xterm-screen').getBoundingClientRect();"
            "const line = t.querySelector('.xterm-helper-textarea').style.lineHeight;"
            "const cell = parseFloat(line), wide = parseFloat("
            "  t.querySelector('.xterm-helper-textarea').style.width);"
            f"return [s.x + ({column} + 0.5) * wide, s.y + ({row} + 0.5) * cell]"
        )
        move = {"type": "pointerMove", "duration": 100, "origin": "viewport"}
        still = {"type": "pause", "duration": 400}
        mouse = [
            {**move, "x": int(x) + 8, "y": int(y)},
            {**move, "x": int(x), "y": int(y)},
            still,
            {"type": "pointerDown", "button": 0},
            {"type": "pointerUp", "button": 0},
        ]
        ctrl = [still, still, {"type": "keyDown", "value": "\ue009"}]
        ctrl += [{"type": "pause", "duration": 100}] * 2 + [{"type": "keyUp", "value": "\ue009"}]
        self.req(
            "POST",
            f"{self.path}/actions",
            {
                "actions": [
                    {"type": "key", "id": "kb", "actions": ctrl},
                    {"type": "pointer", "id": "m", "parameters": {"pointerType": "mouse"}, "actions": mouse},
                ]
            },
        )

    def terminal_has_keyboard(self):
        """Typing must work right after connecting, without a click."""
        ready = (
            "const el = document.activeElement;"
            "return el.className.includes('xterm-helper-textarea')"
            " ? '' : `${el.tagName} ${el.className} ${el.getAttribute('aria-label')}`"
        )
        try:
            wait_for("the terminal to take the keyboard", lambda: self.js(ready) == "")
        except AssertionError:
            raise AssertionError(f"the keyboard is on: {self.js(ready)}") from None

    def see(self, text, timeout=15):
        wait_for(f"text {text!r}", lambda: text in self.text(), timeout)

    def gone(self, xpath, timeout=15):
        def absent():
            body = {"using": "xpath", "value": xpath}
            try:
                return not self.req("POST", f"{self.path}/elements", body)
            except urllib.error.HTTPError:
                return False  # the page changed during the lookup: ask again

        wait_for(f"{xpath} to go away", absent, timeout)

    def nav(self, label):
        self.click(f"//nav[@aria-label='Main']//button[contains(., '{label}')]")

    def shot(self, path):
        with open(path, "wb") as f:
            f.write(base64.b64decode(self.req("GET", f"{self.path}/screenshot")))

    def quit(self):
        try:
            self.req("DELETE", self.path)
        except (urllib.error.URLError, OSError):
            pass


def button(text):
    return f"//button[normalize-space()='{text}']"


def field(label):
    return f"//label[contains(span, '{label}')]//input"


def path_field(label):
    return f"//*[contains(@class, 'path-field')][label[.='{label}']]//input"


class WindowAttributes(ctypes.Structure):
    """XWindowAttributes of Xlib."""
    _fields_ = [
        *((n, ctypes.c_int) for n in ("x", "y", "width", "height", "border_width", "depth")),
        ("visual", ctypes.c_void_p), ("root", ctypes.c_ulong),
        *((n, ctypes.c_int) for n in ("c_class", "bit_gravity", "win_gravity", "backing_store")),
        ("backing_planes", ctypes.c_ulong), ("backing_pixel", ctypes.c_ulong),
        ("save_under", ctypes.c_int), ("colormap", ctypes.c_ulong),
        ("map_installed", ctypes.c_int), ("map_state", ctypes.c_int),
        *((n, ctypes.c_long) for n in ("all_event_masks", "your_event_mask", "do_not_propagate_mask")),
        ("override_redirect", ctypes.c_int), ("screen", ctypes.c_void_p),
    ]


def enter_in_window(display, title):
    """Press Enter in a window that isn't the app's page, which WebDriver can't reach."""
    x, test = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXtst.so.6")
    window, root, name = ctypes.c_ulong, ctypes.c_ulong(), ctypes.c_char_p()
    x.XOpenDisplay.restype = x.XDefaultRootWindow.restype = ctypes.c_void_p
    d = ctypes.c_void_p(x.XOpenDisplay(display.encode()))
    assert d, "no display"
    # Without this, Xlib ends this whole program when a window is gone again.
    ignore = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(lambda *_: 0)
    x.XSetErrorHandler(ignore)
    try:
        children, n = ctypes.POINTER(window)(), ctypes.c_uint()
        x.XQueryTree(d, window(x.XDefaultRootWindow(d)), ctypes.byref(root), ctypes.byref(root),
                     ctypes.byref(children), ctypes.byref(n))
        for w in children[: n.value]:
            if x.XFetchName(d, window(w), ctypes.byref(name)) and name.value == title.encode():
                # It exists a moment before it is on screen, and only then takes the keyboard.
                about = WindowAttributes()
                x.XGetWindowAttributes(d, window(w), ctypes.byref(about))
                if about.map_state != 2:  # IsViewable
                    return False
                x.XSetInputFocus(d, window(w), 1, ctypes.c_ulong(0))
                x.XSync(d, 0)
                time.sleep(0.5)
                enter = x.XKeysymToKeycode(d, ctypes.c_ulong(0xFF0D))
                for down in (1, 0):
                    test.XTestFakeKeyEvent(d, enter, down, ctypes.c_ulong(0))
                x.XSync(d, 0)
                return True
        return False
    finally:
        x.XCloseDisplay(d)


DIALOG = "//*[@role='dialog']"


class Journeys:
    """Run in order; each builds on the vault and sessions of the ones before."""

    def __init__(self, app, home, pw, otp, key, both, second_computer):
        self.app, self.home, self.pw, self.otp, self.key = app, home, pw, otp, key
        self.both = both
        self.second_computer = second_computer
        self.other = None  # the second app, while it runs

    def run_in_shell(self, server, command, path):
        """Type into the focused terminal and read the result on the server."""
        self.app.terminal_has_keyboard()
        time.sleep(0.3)
        self.app.keys(f"{command} > {path}\n".replace("\n", ENTER))
        return wait_for(f"{path} on the server", lambda: server.sh(f"cat {path} 2>/dev/null"))

    def onboarding_and_import(self):
        a = self.app
        a.fill(field("Master password"), MASTER)
        a.fill(field("Confirm master password"), MASTER)
        a.click(button("Create vault"))
        a.find("//*[@data-testid='recovery-key']", 30)
        a.click("//input[@type='checkbox']")
        a.click(button("Continue"))
        a.click("//button[contains(., 'Import ~/.ssh/config')]")
        a.see("Imported 4 hosts")
        a.click(button("Add key to vault"))
        a.see("Added 1 key to your vault.")
        a.click("//summary[contains(., 'was skipped')]")
        a.see("config:5: Ciphers is not supported")
        a.click("//button[contains(@class, 'btn-primary') and not(@disabled)]")
        a.find("//button[@aria-label='Connect to e2e-pw']")

    def password_prompt_retry_and_save(self):
        """B2: a password-only host with no stored credential."""
        a = self.app
        a.click("//button[@aria-label='Connect to e2e-pw']")
        a.click(button("Trust and connect"))
        a.fill(f"{DIALOG}{field('Password')}", "wrong-password")
        a.keys(ENTER)
        a.see("The server didn't accept that")
        a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
        a.click(f"{DIALOG}//input[@type='checkbox']")
        a.keys(ENTER)  # Enter from the checkbox submits, too
        a.gone(DIALOG)
        a.find("//*[@role='tab'][contains(., 'e2e-pw')]")
        assert self.run_in_shell(self.pw, "id -un", "/tmp/who") == "tester"

    def first_pty_size_matches_the_window(self):
        """B5: the PTY used to stay at 80x24 until the window was resized."""
        size = self.run_in_shell(self.pw, "stty size", "/tmp/size")
        rows, cols = map(int, size.split())
        assert (rows, cols) != (24, 80) and rows > 24 and cols > 80, f"PTY is {cols}x{rows}"

    def fast_typing_arrives_in_order(self):
        """Keystrokes used to be separate calls that could overtake each other."""
        line = "the quick brown fox jumps over the lazy dog 0123456789 " * 4
        assert self.run_in_shell(self.pw, f"echo {line}", "/tmp/typed") == line.strip()

    def words_are_found_and_coloured(self):
        a, marks = self.app, "return document.querySelectorAll('.pane.is-focused .xterm-decoration').length"
        self.run_in_shell(self.pw, "clear; printf 'qa%s\\n' zz zz zz | tee /dev/tty", "/tmp/words")
        a.click("//button[@aria-label='Find in terminal']")
        a.fill("//input[@aria-label='Find query']", "qazz")
        a.see("1 of 3")
        a.keys(ENTER)
        a.see("2 of 3")
        a.click("//button[@aria-label='Always colour this word']")
        a.click("//button[@aria-label='Close find']")
        # The marks of the search are gone, those of the word stay and follow new output.
        wait_for("three coloured words", lambda: a.js(marks) == 3)
        a.terminal_has_keyboard()
        a.keys("echo qa''zz" + ENTER)
        wait_for("the new one, too", lambda: a.js(marks) == 4)
        a.keys("seq 300" + ENTER)
        wait_for("the words to scroll away", lambda: a.js(marks) == 0)
        latest = button("Jump to latest")
        a.gone(latest)
        a.chord(SHIFT, PAGE_UP)
        a.click(latest)
        a.gone(latest)
        a.chord(CTRL, SHIFT, "K")
        a.chord(SHIFT, PAGE_UP)
        time.sleep(0.5)
        a.gone(latest)  # nothing is left to scroll to
        a.click("//button[@aria-label='Find in terminal']")
        a.click("//button[@aria-label='Stop colouring qazz']")
        a.click("//button[@aria-label='Close find']")

    def a_recording_lands_in_a_private_file(self):
        a = self.app
        a.click("//button[@aria-label='Record session (.cast)']")
        a.see("Recording to ")
        a.js("document.querySelector('.pane.is-focused .xterm-helper-textarea').focus()")
        self.run_in_shell(self.pw, "echo rec-$((40+2))", "/tmp/rec")
        a.keys("echo rec-$((40+2))" + ENTER)
        time.sleep(0.5)
        a.click("//button[@aria-label='Stop recording']")
        a.see("Saved ")
        [cast] = glob.glob(os.path.join(self.home, "**", "acorn-*.cast"), recursive=True)
        assert os.stat(cast).st_mode & 0o077 == 0, "others can read the recording"
        with open(cast) as f:
            header, *events = [json.loads(line) for line in f]
        assert header["version"] == 2 and header["width"] > 80, header
        assert "rec-42" in "".join(e[2] for e in events), events

    def files_open_and_copy_both_ways(self):
        """B6: folders used to show up as files. A finished copy used to crash the page."""
        a = self.app
        os.makedirs(os.path.join(self.home, "site", "css"))
        for name, text in (("index.html", "hello"), ("css/app.css", "body{}")):
            with open(os.path.join(self.home, "site", name), "w") as f:
                f.write(text)
        self.pw.sh("su tester -c 'mkdir -p ~/reports/2026 && echo hi > ~/reports/q4.txt'")
        a.nav("Files")
        a.click("//button[(@title='Open reports' or @data-title='Open reports')]")
        a.find("//button[(@title='Download q4.txt' or @data-title='Download q4.txt')]")
        a.find("//button[(@title='Open 2026' or @data-title='Open 2026')]")
        a.click("//input[@aria-label='Select q4.txt']")
        a.click("//button[normalize-space()='Download 1']")
        a.see("Downloaded q4.txt")
        with open(os.path.join(self.home, "q4.txt")) as f:
            assert f.read() == "hi\n"
        a.click("//input[@aria-label='Select site']")
        a.click("//button[normalize-space()='Upload 1']")
        a.see("Uploaded site")
        # The channel for browsing is kept open. If the server ends it, the next click opens another.
        assert self.pw.sh("kill $(pidof sftp-server) && echo ended")
        self.pw.sh("su tester -c 'touch ~/reports/later.txt'")
        a.click("//section[@aria-label='Server']//button[@aria-label='Refresh']")
        a.find("//button[(@title='Download later.txt' or @data-title='Download later.txt')]")
        assert self.pw.sh("cat /home/tester/reports/site/index.html /home/tester/reports/site/css/app.css") == "hellobody{}"

    def a_remote_file_is_edited_here_and_sent_back(self):
        a = self.app
        a.click("//section[@aria-label='Server']//button[(@title='Download q4.txt' or @data-title='Download q4.txt')]/ancestor::li"
                "//button[@aria-label='Edit q4.txt']")
        a.see("Saved q4.txt on the server")
        assert self.pw.sh("cat /home/tester/reports/q4.txt") == "hi\nedited here"
        # Somebody else changes it. A second save must not overwrite that.
        with open(os.path.join(self.home, "edited-path")) as f:
            copy = f.read().strip()
        assert os.stat(os.path.dirname(copy)).st_mode & 0o777 == 0o700
        self.pw.sh("echo 'from the server' > /home/tester/reports/q4.txt")
        time.sleep(1.1)  # The file system may only count whole seconds.
        with open(copy, "a") as f:
            f.write("again\n")
        a.see("Your version was not sent")
        assert self.pw.sh("cat /home/tester/reports/q4.txt") == "from the server"
        self.edited_copy = copy

    def a_host_wears_its_own_icon(self):
        """SVG is kept, PNG is scaled down in the real webview, and both survive a save."""
        a = self.app
        png = os.path.join(os.path.dirname(__file__), "../../apps/desktop/src-tauri/icons/128x128@2x.png")
        with open(png, "rb") as f:
            big = base64.b64encode(f.read()).decode()
        svg = base64.b64encode(b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"/>').decode()
        a.nav("Hosts")
        a.click("//button[@aria-label='Edit e2e-pw']")
        a.click(f"{DIALOG}//button[contains(@class, 'icon-current')]")
        a.find(f"{DIALOG}//input[@type='file']")
        for name, kind, data in (("mine.svg", "image/svg+xml", svg), ("mine.png", "image/png", big)):
            a.js(
                "const [name, type, data] = arguments;"
                "const bytes = Uint8Array.from(atob(data), c => c.charCodeAt(0));"
                "const files = new DataTransfer(); files.items.add(new File([bytes], name, {type}));"
                "const input = document.querySelector('.icon-panel input[type=file]');"
                "input.files = files.files; input.dispatchEvent(new Event('change', {bubbles: true}));",
                name, kind, data,
            )
            count = 1 if name == "mine.svg" else 2
            wait_for(f"{name} in the picker", lambda: a.js(
                "return document.querySelectorAll('.icon-choice .is-custom').length") == count)
        a.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
        a.gone(DIALOG)
        width = "return document.querySelector('.host .server-icon.is-custom img')?.naturalWidth"
        assert wait_for("the host's icon", lambda: a.js(width)) == 128

    def an_icon_is_chosen_from_the_list(self):
        """Searched with a typing mistake, picked by key, and kept in the vault with the host."""
        a = self.app
        a.nav("Hosts")
        a.click("//button[@aria-label='Edit e2e-bastion']")
        a.click(f"{DIALOG}//button[contains(@class, 'icon-current')]")
        a.fill("//input[@aria-label='Search icons']", "acess pont")  # typos:ignore
        a.find("//*[@role='option'][@title='Access point']")
        a.keys(ENTER)
        a.gone("//*[@role='listbox'][@aria-label='Icons']")
        a.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
        a.gone(DIALOG)
        a.find("//*[contains(@class, 'host-main')]//*[@data-icon='access-point']")

    def tunnel_forwards_and_dies_with_its_session(self):
        """B8: tunnels used to stay "running" after the session was gone."""
        a, port = self.app, free_port()
        a.nav("Port forwarding")
        a.click("(//button[contains(@class, 'btn-primary')])[1]")
        a.fill(field("Tunnel label"), "loop")
        a.fill(field("Port here"), str(port))
        a.fill(field("Its port"), "22")
        a.click(button("Save tunnel"))
        a.click(button("Start"))
        wait_for("an SSH banner through the tunnel", lambda: ssh_banner(port))
        a.js("""window.__again = null; const call = window.__TAURI_INTERNALS__.invoke;
            call('tunnels_active').then(([t]) => call('tunnel_start', {tunnelId: t.tunnelId, sessionId: t.sessionId}))
                .then(() => 'started twice', String).then((r) => { window.__again = r; })""")
        again = wait_for("the answer to a second start", lambda: a.js("return window.__again"))
        assert "already running" in again, again
        assert ssh_banner(port), "the second start ended the first tunnel"
        self.pw.sh("pkill -u tester")
        wait_for("the tunnel port to close", lambda: not port_open(port))
        a.see("Your version is in")
        with open(self.edited_copy) as f:
            assert f.read().endswith("again\n"), "the unsent copy lost its last change"

    def a_dropped_session_reconnects_by_itself(self):
        """With the saved password, in the same tab, and the new shell takes input."""
        a = self.app
        a.nav("Terminals")
        a.gone("//*[contains(@class, 'reconnect-bar')]")
        assert len(a.js("return [...document.querySelectorAll('[role=tab]')].map(t => t.innerText)")) == 1
        a.js("document.querySelector('.xterm-helper-textarea').focus()")
        self.pw.sh("rm -f /tmp/who")
        assert self.run_in_shell(self.pw, "id -un", "/tmp/who") == "tester"

    def a_reconnected_session_can_end_again(self):
        """Reconnect kept the keyboard and drew over the old text, so the pane looked frozen."""
        a = self.app
        bar = "//*[contains(@class, 'reconnect-bar')]"
        for round in range(3):
            assert self.run_in_shell(self.pw, f"echo {round}", f"/tmp/round{round}") == str(round)
            a.keys("exit" + ENTER)
            a.find(bar)
            a.click(bar + "//button[contains(., 'Reconnect')]")
            a.gone(bar)

    def typing_never_reaches_a_hidden_session(self):
        """What was typed while another connection opened or failed ran on the server behind it."""
        a = self.app
        a.nav("Hosts")
        a.fill("//input[@aria-label='Search hosts or connect']", "tester@127.0.0.1:1")
        a.keys(ENTER)
        card = "//section[contains(@class, 'connect-failed')]"
        a.find(card)
        a.keys("touch /tmp/blind" + ENTER)
        time.sleep(1)
        assert not self.pw.sh("ls /tmp/blind 2>/dev/null"), "it ran on the hidden server"
        a.click(card + "//button[contains(., 'Close')]")
        assert self.run_in_shell(self.pw, "echo back", "/tmp/back") == "back"

    def text_from_another_program_is_pasted(self):
        """The Paste button was refused by WebKit. Hidden signs must not end a paste early."""
        a = self.app
        if not shutil.which("xclip") or "DISPLAY" not in a.env:
            print("SKIP pasting from another program: needs xclip")
            return
        a.terminal_has_keyboard()
        copy = ["xclip", "-quiet", "-selection", "clipboard"]
        other = subprocess.Popen(copy, env=a.env, stdin=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            other.stdin.write(b"echo out\x1b[201~side > /tmp/pasted")
            other.stdin.close()
            time.sleep(0.5)
            a.click("//button[starts-with(@aria-label, 'Paste')]")
            time.sleep(1)
            a.terminal_has_keyboard()
            a.keys(ENTER)
            got = wait_for("the pasted command", lambda: self.pw.sh("cat /tmp/pasted 2>/dev/null"))
            assert got == "out[201~side", got
        finally:
            other.terminate()

    def a_picture_is_pasted_as_a_path(self):
        """Its bytes land in /tmp on the server, private, and only the path is typed."""
        a = self.app
        if not shutil.which("xclip") or "DISPLAY" not in a.env:
            print("SKIP pasting a picture: needs xclip")
            return
        picture = base64.b64decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
        )
        a.terminal_has_keyboard()
        a.keys("ls -l ")
        copy = ["xclip", "-quiet", "-selection", "clipboard", "-t", "image/png"]
        other = subprocess.Popen(copy, env=a.env, stdin=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            other.stdin.write(picture)
            other.stdin.close()
            time.sleep(0.5)
            a.chord(CTRL, SHIFT, "v")
            path = wait_for("the picture", lambda: self.pw.sh("ls /tmp/pasted-*.png 2>/dev/null"))
            time.sleep(0.5)
            a.keys("> /tmp/listed" + ENTER)
            got = wait_for("the typed path", lambda: self.pw.sh("cat /tmp/listed 2>/dev/null"))
            assert got.startswith("-rw-------") and got.endswith(path), got
            # The very bytes that were copied.
            assert base64.b64decode(self.pw.sh(f"base64 {path}")) == picture
        finally:
            other.terminate()

    def a_dropped_file_lands_where_the_shell_is(self):
        """The drop itself is made up: a real one needs a second program to drag from."""
        a = self.app
        self.pw.sh("mkdir -p '/tmp/drop here' && chmod 777 '/tmp/drop here'")
        a.terminal_has_keyboard()
        a.keys("cd '/tmp/drop here'; printf '\\033]7;file://box/tmp/drop%%20here\\a'" + ENTER)
        time.sleep(0.5)
        a.keys("cat ")
        a.js("""const d = new DataTransfer();
            d.items.add(new File(["from here"], "note.txt"));
            document.querySelector(".terminal-host").dispatchEvent(
              new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: d }));""")
        wait_for("the file", lambda: self.pw.sh("cat '/tmp/drop here/note.txt' 2>/dev/null"))
        time.sleep(0.5)
        a.keys("> /tmp/dropped; cd" + ENTER)
        got = wait_for("the typed path", lambda: self.pw.sh("cat /tmp/dropped 2>/dev/null"))
        assert got == "from here", got

    def quick_connect_with_two_factor(self):
        a = self.app
        a.nav("Hosts")
        a.fill("//input[@aria-label='Search hosts or connect']", f"tester@127.0.0.1:{self.otp.port}")
        a.keys(ENTER)
        a.click(button("Trust and connect"))
        a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
        a.keys(ENTER)
        a.fill(f"{DIALOG}{field('Verification code')}", totp())
        a.keys(ENTER)
        a.gone(DIALOG)
        a.find(f"//*[@role='tab'][contains(., '{self.otp.port}')]")
        assert self.run_in_shell(self.otp, "id -un", "/tmp/who") == "tester"

    def typing_shows_at_once_on_a_slow_connection(self):
        """A key's answer takes 300 ms here. The letters don't, and a password never shows."""
        a, link = self.app, SlowLink(self.otp.port, 0.15)
        ghost = "return document.querySelector('.pane.is-focused .quick-echo')?.textContent ?? null"
        # When the letter of a key first shows, or null after a second.
        first = """
        const [key, done] = arguments, box = document.querySelector('.pane.is-focused .xterm-helper-textarea');
        const start = performance.now(), code = key.toUpperCase().charCodeAt(0);
        const event = (t, c) => new KeyboardEvent(t, {key, keyCode: c, charCode: c, bubbles: true, cancelable: true});
        box.dispatchEvent(event('keydown', code));
        const look = () => {
          const took = performance.now() - start;
          if (document.querySelector('.pane.is-focused .quick-echo')?.textContent.includes(key)) done(took);
          else if (took > 1000) done(null);
          else requestAnimationFrame(look);
        };
        look();"""
        try:
            a.nav("Hosts")
            a.fill("//input[@aria-label='Search hosts or connect']", f"tester@127.0.0.1:{link.port}")
            a.keys(ENTER)
            a.click(button("Trust and connect"))
            a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
            a.keys(ENTER)
            a.fill(f"{DIALOG}{field('Verification code')}", totp())
            a.keys(ENTER)
            a.gone(DIALOG)
            a.find(f"//*[@role='tab'][contains(., '{link.port}')]")
            a.terminal_has_keyboard()
            time.sleep(1.5)
            a.keys("true")
            a.find("//*[contains(@class, 'sb-slow')][contains(., 'Slow connection')]")
            a.keys(ENTER)
            time.sleep(1)
            took = [a.js_async(first, key) for key in "echoxyz"]
            assert all(t is not None and t < 100 for t in took), f"typing shows after {took} ms"
            time.sleep(1)
            assert a.js(ghost) is None, "the drawn letters stayed"
            a.keys("\ue003" * 7)
            time.sleep(1)
            assert self.run_in_shell(self.otp, "echo slow-$((40+2))", "/tmp/slow") == "slow-42"
            time.sleep(1)
            # The password is typed before the server has even said that it wants one.
            a.keys("stty -echo; read x; stty echo" + ENTER)
            shown = [a.js_async(first, key) for key in "hunter"]
            assert shown == [None] * 6, "a password was drawn"
            a.keys(ENTER)
            time.sleep(1)
            a.chord(CTRL, SHIFT, "W")
            a.gone(f"//*[@role='tab'][contains(., '{link.port}')]")
        finally:
            link.stop()

    def imported_proxy_jump_and_key_file(self):
        """Imports used to drop ProxyJump, turning bastioned hosts into direct connections."""
        a = self.app
        a.nav("Hosts")
        a.click("//button[@aria-label='Connect to e2e-inner']")
        a.click(button("Trust and connect"))  # the bastion
        a.find(f"{DIALOG}[contains(., 'localhost:22')]")  # then the host behind it
        a.click(button("Trust and connect"))
        a.find("//*[@role='tab'][contains(., 'e2e-inner')]")
        assert self.run_in_shell(self.key, "echo $SSH_CONNECTION", "/tmp/from")[:4] in ("::1 ", "127.")

    def generated_key_is_installed_and_signs_in(self):
        a = self.app
        a.nav("Keychain")
        a.click(button("Create SSH key"))
        a.fill(field("Key name"), "e2e-generated")
        a.click(button("Create key"))
        a.see("ssh-ed25519 ")
        a.choose("Install on", "e2e-inner")
        a.click(button("Install on server"))
        a.see("Key installed on")
        a.click(button("Done"))
        # From here on, only the new key is accepted.
        keys = "/home/tester/.ssh/authorized_keys"
        self.key.sh(f"sed -i '/e2e-generated/!d' {keys}")
        assert self.key.sh(f"grep -c . {keys}") == "1"
        a.nav("Hosts")
        a.click("//button[@aria-label='Edit e2e-bastion']")
        a.choose("Credential", "e2e-generated")
        a.click(f"{DIALOG}{button('New environment')}")
        a.fill(field("Environment name"), "Homelab")
        a.click(f"{DIALOG}{button('Add environment')}")
        a.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
        a.gone(DIALOG)
        a.see("Homelab")
        a.click("//button[@aria-label='Connect to e2e-bastion']")
        a.find("//*[@role='tab'][contains(., 'e2e-bastion')]")
        self.key.sh("rm -f /tmp/who")
        assert self.run_in_shell(self.key, "id -un", "/tmp/who") == "tester"

    def a_password_gives_way_to_a_key(self):
        """The host may use the key only once it has opened the server by itself."""
        a = self.app
        a.nav("Hosts")
        a.click("//button[@aria-label='Connect to e2e-both']")
        a.click(button("Trust and connect"))
        a.fill(f"{DIALOG}{field('Password')}", PASSWORD)
        a.click(f"{DIALOG}//input[@type='checkbox']")
        a.keys(ENTER)
        a.gone(DIALOG)
        a.find("//*[@role='tab'][contains(., 'e2e-both')]")
        # This server announces a second key of the same type.
        a.click(button("Remember keys"))
        a.see("New host keys saved")
        switch = "//button[@aria-label='Switch {} to a key']"
        # This one takes only passwords, so it keeps its password.
        a.nav("Vault & sync")
        a.click(switch.format("e2e-pw"))
        a.click(f"{DIALOG}{button('Switch to a key')}")
        a.see("still signs in with its password")
        a.click(f"{DIALOG}{button('Close')}")
        a.gone(DIALOG)

        keys = "/home/tester/.ssh/authorized_keys"
        a.click(switch.format("e2e-both"))
        a.click(f"{DIALOG}{button('Switch to a key')}")
        a.see("signs in with a key")
        a.click(f"{DIALOG}{button('Done')}")
        a.gone(DIALOG)
        a.gone(switch.format("e2e-both"))
        assert "e2e-both key" in self.both.sh(f"cat {keys}")
        # The old password no longer opens the server, and nothing is asked.
        self.both.sh("echo tester:another-one | chpasswd")
        a.nav("Hosts")
        a.click("//button[@aria-label='Connect to e2e-both']")
        self.both.sh("rm -f /tmp/who")
        a.find("(//*[@role='tab'][contains(., 'e2e-both')])[2]")
        assert self.run_in_shell(self.both, "id -un", "/tmp/who") == "tester"

        # Now the server uses the new key, and the old one is gone: no question, no stop.
        ssh = "/etc/ssh"
        self.both.sh(f"cd {ssh} && mv next_ed25519_key ssh_host_ed25519_key && kill -HUP 1")
        time.sleep(1)
        a.nav("Hosts")
        a.click("//button[@aria-label='Connect to e2e-both']")
        a.find("(//*[@role='tab'][contains(., 'e2e-both')])[3]")
        a.click(button("Forget old key"))
        a.see("Old host key forgotten")

    def a_second_computer_gets_the_vault_through_a_folder(self):
        """Sync used to lose what it received, and no other computer could open the vault."""
        a, folder = self.app, os.path.join(self.home, "Sync")
        os.makedirs(folder)
        a.nav("Vault & sync")
        a.click(button("A folder"))
        a.fill("//input[@aria-label='Sync folder path']", "~/Sync")
        a.click(button("Sync now"))
        a.see("received 0")
        b = self.other = self.second_computer()
        b.click("//button[contains(., 'on another computer')]")
        b.click(button("A folder"))
        b.fill(path_field("Sync folder"), folder)
        b.click(button("Find vault"))
        b.fill(field("Master password of"), MASTER)
        b.click(button("Open vault"))
        # The host, its trusted key and its saved password all came along: no questions.
        b.click("//button[@aria-label='Connect to e2e-pw']")
        b.find("//*[@role='tab'][contains(., 'e2e-pw')]")
        self.pw.sh("rm -f /tmp/who")
        b.terminal_has_keyboard()
        time.sleep(0.3)
        b.keys("id -un > /tmp/who" + ENTER)
        wait_for("the second computer's shell", lambda: self.pw.sh("cat /tmp/who") == "tester")
        # A change there arrives here, and the second computer sends it by itself.
        b.nav("Vault & sync")
        b.click("//label[contains(., 'Sync by itself')]//input")
        time.sleep(1)
        # Every computer writes a file of its own there.
        written = os.path.join(folder, "*", "devices", "*.json")
        newest = lambda: max(os.stat(f).st_mtime_ns for f in glob.glob(written))
        before = newest()
        b.nav("Hosts")
        b.click("//button[@aria-label='Edit e2e-inner']")
        b.fill(f"{DIALOG}//label[contains(span, 'Notes')]//textarea", "from the second computer")
        b.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
        b.gone(DIALOG)
        wait_for("automatic sync", lambda: newest() != before, 30)
        a.click(button("Sync now"))
        a.see("Sent 0, received 1.")
        a.find("(//ul[@aria-labelledby='sync-computers']/li)[2]")
        b.quit()
        self.other = None

    def another_computer_gets_the_vault_through_the_users_server(self):
        """No folder and no other program: Acorn carries the files over SSH."""
        a = self.app
        a.nav("Vault & sync")
        a.click(button("My own server"))
        a.choose("Server", "e2e-pw")
        a.click(button("Sync now"))
        a.see("received 0")
        assert self.pw.sh("stat -c %a /home/tester/acorn-sync") == "700"
        c = self.other = self.second_computer("third")
        c.click("//button[contains(., 'on another computer')]")
        c.fill(field("Server"), f"tester@127.0.0.1:{self.pw.port}")
        c.fill(field("Password on the server"), PASSWORD)
        c.click(button("Find vault"))
        # Nothing about the vault is asked before the server's key was checked.
        c.see("Go on only if its key is really this one")
        c.click(button("The key is right, go on"))
        c.fill(field("Master password of"), MASTER)
        c.click(button("Open vault"))
        c.find("//button[@aria-label='Connect to e2e-pw']")
        c.click("//button[@aria-label='Edit e2e-inner']")
        c.fill(f"{DIALOG}//label[contains(span, 'Notes')]//textarea", "through the server")
        c.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
        c.gone(DIALOG)
        c.nav("Vault & sync")
        c.click(button("Sync now"))
        c.see("Sent 1, received 0.")
        a.click(button("Sync now"))
        a.see("Sent 0, received 1.")
        c.quit()
        self.other = None

    def devices_from_the_private_network_become_hosts(self):
        a = self.app
        a.nav("Hosts")
        a.click("//button[@aria-label='Import hosts']")
        a.click("//*[@role='menuitem'][contains(., 'From Tailscale or NetBird')]")
        a.see("NetBird gave no answer")
        assert "e2e-phone" not in a.text(), "a phone was offered"
        a.click(f"{DIALOG}//label[contains(., 'e2e-nas')]//input")
        a.click(f"{DIALOG}{button('Add 1 host')}")
        a.gone(DIALOG)
        a.find("//button[@aria-label='Connect to e2e-nas']")
        a.click("//button[@aria-label='Import hosts']")
        a.click("//*[@role='menuitem'][contains(., 'From Tailscale or NetBird')]")
        a.see("already added")
        a.click(f"{DIALOG}{button('Cancel')}")
        a.gone(DIALOG)

    def a_copied_message_becomes_a_host(self):
        """The password goes to the vault, and neither to the page nor back to the clipboard."""
        a = self.app
        if not shutil.which("xclip") or "DISPLAY" not in a.env:
            print("SKIP a host from a message: needs xclip")
            return
        copy = ["xclip", "-quiet", "-selection", "clipboard"]
        other = subprocess.Popen(copy, env=a.env, stdin=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            text = f"Your new server\nIP: 192.0.2.77\nUser: root\nPassword: {IN_MESSAGE}\n"
            other.stdin.write(text.encode())
            other.stdin.close()
            time.sleep(0.5)
            a.nav("Hosts")
            a.click("//button[@aria-label='Import hosts']")
            a.click("//*[@role='menuitem'][contains(., 'From a copied message')]")
            a.find(f"{DIALOG}//*[contains(., '192.0.2.77')]")
            assert IN_MESSAGE not in a.js("return document.body.innerHTML"), "the page has it"
            a.fill(f"{DIALOG}{field('Label')}", "from-chat")
            a.click(button("Add 1 host"))
            a.find("//button[@aria-label='Connect to from-chat']")
            left = subprocess.run(
                ["xclip", "-selection", "clipboard", "-o"], env=a.env, capture_output=True, timeout=5
            ).stdout
            assert IN_MESSAGE.encode() not in left, "the clipboard still has the password"
        finally:
            other.terminate()

    def a_separate_vault_shares_nothing(self):
        a = self.app
        work = self.reopen("--vault", "Work")
        work.find(button("Create vault"), 30)
        assert "e2e-pw" not in work.text()
        assert "e2e" not in work.js("return JSON.stringify(localStorage)"), "it knows the hosts"
        work.fill(field("Master password"), OTHER_MASTER)
        work.fill(field("Confirm master password"), OTHER_MASTER)
        work.click(button("Create vault"))
        work.find("//*[@data-testid='recovery-key']", 30)
        work.quit()
        folder = os.path.join(self.home, ".local/share/acorn-ssh/vaults/Work")
        assert sorted(os.listdir(folder))[:1] == ["page"], os.listdir(folder)
        assert os.path.exists(os.path.join(folder, "vault.db"))

        a.nav("Vault")
        a.click(button("Other vaults"))
        a.click(button("Open Work"))

        def started():
            for pid in filter(str.isdigit, os.listdir("/proc")):
                try:
                    with open(f"/proc/{pid}/cmdline", "rb") as f:
                        options = f.read().split(b"\0")[1:3]
                    with open(f"/proc/{pid}/environ", "rb") as f:
                        ours = f"HOME={self.home}".encode() in f.read().split(b"\0")
                except OSError:
                    continue
                if ours and options == [b"--vault", b"Work"]:
                    return int(pid)
            return None

        os.kill(wait_for("the window of the other vault", started), signal.SIGTERM)
        a.gone(DIALOG)

    def servers_from_another_app_are_imported(self):
        a = self.app
        os.makedirs(os.path.join(self.home, "Downloads"), exist_ok=True)
        path = os.path.join(self.home, "Downloads", "termius.csv")
        with open(path, "w") as f:
            f.write("Groups,Label,Hostname/IP,Port,Username,Password\n"
                    f"Lab,e2e-moved,127.0.0.1,{self.pw.port},tester,csv-secret-9\n")
        a.nav("Hosts")
        a.click("//button[@aria-label='Import hosts']")
        a.click("//*[@role='menuitem'][contains(., 'From another app')]")
        a.click(f"{DIALOG}{button(path)}")
        a.see("They were not imported")
        assert "csv-secret-9" not in a.js("return document.documentElement.outerHTML")
        a.click(f"{DIALOG}{button('Cancel')}")
        a.gone(DIALOG)

    def a_host_starts_its_command_and_tunnel_and_names_its_system(self):
        a, port = self.app, free_port()
        a.nav("Port forwarding")
        a.click("(//button[contains(@class, 'btn-primary')])[1]")
        a.fill(field("Tunnel label"), "auto")
        a.fill(field("Port here"), str(port))
        a.fill(field("Its port"), "22")
        a.click("//label[contains(., 'Start when the host connects')]//input")
        a.click(button("Save tunnel"))
        a.gone(DIALOG)
        a.nav("Hosts")
        a.click("//button[@aria-label='Edit e2e-pw']")
        a.fill(field("Run after connecting"), "id -un > /tmp/startup")
        a.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
        a.gone(DIALOG)
        self.pw.sh("rm -f /tmp/startup")
        a.click("//button[@aria-label='Connect to e2e-pw']")
        assert wait_for("the startup command", lambda: self.pw.sh("cat /tmp/startup 2>/dev/null")) == "tester"
        wait_for("the tunnel to start by itself", lambda: ssh_banner(port))

    def typing_suggests_what_was_typed_before(self):
        """And never a password, which the server doesn't print back."""
        a = self.app
        ghost = "return document.querySelector('.suggestion')?.textContent ?? null"
        a.terminal_has_keyboard()
        a.keys("echo suggest-me > /tmp/s1")
        time.sleep(0.3)
        a.keys(ENTER)
        wait_for("the first command", lambda: self.pw.sh("cat /tmp/s1 2>/dev/null"))
        self.pw.sh("rm -f /tmp/s1")
        a.keys("echo su")
        wait_for("the suggestion", lambda: a.js(ghost) == "ggest-me > /tmp/s1")
        a.keys("\ue014" + ENTER)  # Right arrow
        assert wait_for("the accepted command", lambda: self.pw.sh("cat /tmp/s1 2>/dev/null")) == "suggest-me"
        a.keys("stty -echo; read x; stty echo" + ENTER)
        time.sleep(0.5)
        a.keys("hidden-pass-7" + ENTER)
        time.sleep(0.5)
        a.keys("hidden")
        time.sleep(0.5)
        assert a.js(ghost) is None, "a hidden answer was suggested"
        a.keys("\ue003" * 6)  # Backspace

    def a_host_opens_in_kitty(self):
        a = self.app
        if not shutil.which("kitty"):
            print("SKIP Kitty is not installed")
            return
        a.nav("Hosts")
        a.click("//button[@aria-label='Edit e2e-pw']")
        a.choose("Preferred terminal", "Kitty")
        a.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
        a.gone(DIALOG)
        a.click("//button[@aria-label='Open e2e-pw in Kitty']")
        run_dir = os.path.join(os.path.dirname(self.home), "run")

        def kitten(*args):
            sockets = [os.path.join(d, f) for d, _, fs in os.walk(run_dir) for f in fs if "kitty" in f]
            if not sockets:
                return ""
            cmd = ["kitten", "@", "--to", f"unix:{sockets[0]}", *args]
            return subprocess.run(cmd, capture_output=True, text=True).stdout

        try:
            wait_for("a password prompt in Kitty", lambda: "assword" in kitten("get-text"), 30)
            kitten("send-text", MASTER + "\r")
            wait_for("a shell in Kitty", lambda: "$" in kitten("get-text"), 30)
            self.pw.sh("rm -f /tmp/who")
            kitten("send-text", "id -un > /tmp/who\r")
            wait_for("Kitty's shell", lambda: self.pw.sh("cat /tmp/who") == "tester")
        except AssertionError:
            print("     in Kitty:", repr(kitten("get-text")))
            raise
        finally:
            kitten("close-window", "--match", "all")

    def mosh_outlives_its_ssh_connection(self):
        a = self.app
        a.nav("Hosts")
        a.click("//button[@aria-label='Edit e2e-pw']")
        a.click(f"{DIALOG}//label[contains(., 'Use Mosh')]//input")
        a.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
        a.gone(DIALOG)
        a.click("//button[@aria-label='Connect to e2e-pw']")
        a.find("//*[contains(@class, 'chip')][normalize-space()='Mosh']")
        self.pw.sh("rm -f /tmp/who; pkill -u tester -f sshd")
        assert self.run_in_shell(self.pw, "id -un", "/tmp/who") == "tester"
        # The plain SSH tab to this server dropped too. Let it come back before the next step.
        a.gone("//*[contains(@class, 'reconnect-bar')]")

    def a_big_window_gets_bigger_text(self):
        """Text stayed at 13.5px on a full-HD laptop screen, and header buttons stopped mid-page."""
        a = self.app
        a.nav("Hosts")
        measure = (
            "const q = s => document.querySelector(s).getBoundingClientRect();"
            "return [parseFloat(getComputedStyle(document.body).fontSize), q('nav svg.lucide').width,"
            " q('.view-main').right - q('.view-actions').right,"
            " document.documentElement.scrollWidth - innerWidth]"
        )
        small = a.js(measure)
        before = a.req("GET", f"{a.path}/window/rect")
        a.req("POST", f"{a.path}/window/rect", {"x": 0, "y": 0, "width": 1900, "height": 1040})
        wait_for("the window to grow", lambda: a.js("return innerWidth") > 1800)
        big = a.js(measure)
        a.req("POST", f"{a.path}/window/rect", before)
        wait_for("the window to shrink back", lambda: a.js("return innerWidth") < 1400)
        assert big[0] > small[0] * 1.1 and big[1] > small[1] * 1.1, (small, big)
        assert big[2] < 60 and big[3] <= 0, big

    def messages_leave_the_icons_where_they_are(self):
        """One came right after unlocking, and a click on Vault opened Extensions."""
        a = self.app
        place = (
            "const q = s => document.querySelector(s).getBoundingClientRect();"
            "return [q('.rail button:last-of-type').top, innerHeight - q('.main').bottom,"
            " innerHeight - q('.tree').bottom]"
        )
        strip = "document.documentElement.style.setProperty('--strip', arguments[0])"
        panels = "document.documentElement.setAttribute('data-panels', arguments[0])"
        was = a.js("return document.documentElement.style.getPropertyValue('--strip')")
        solid = a.js("return document.documentElement.getAttribute('data-panels')")
        try:
            for look in ("solid", "glass"):
                a.js(panels, look)
                a.js(strip, "0px")
                icon, main, tree = a.js(place)
                a.js(strip, "90px")
                assert a.js(place) == [icon, main + 90, tree + 90], (look, a.js(place))
        finally:
            a.js(strip, was)
            a.js(panels, solid)

    def the_browser_is_not_showing(self):
        """No page zoom, reload or context menu: this is an app, not a web page."""
        blocked = self.app.js(
            "const f = (t, e) => !document.body.dispatchEvent(e);"
            "const o = { bubbles: true, cancelable: true, ctrlKey: true };"
            "return [f(0, new WheelEvent('wheel', { ...o, deltaY: 1 })),"
            " f(0, new KeyboardEvent('keydown', { ...o, key: 'r' })),"
            " f(0, new KeyboardEvent('keydown', { ...o, key: '+' })),"
            " f(0, new MouseEvent('contextmenu', o))]"
        )
        assert blocked == [True] * 4, blocked

    def an_extension_lists_and_acts_without_being_tricked(self):
        """File names come from the server. One that looks like a command must stay a name."""
        a = self.app
        self.pw.sh("mkdir -p /tmp/ext && cd /tmp/ext && touch plain \"x'; touch PWNED #\" && chmod -R 777 .")
        ext = {
            "format": "acorn-extension/1",
            "id": "e2e",
            "name": "Test files",
            "author": "e2e",
            "description": "Files to delete.",
            "views": [
                {
                    "title": "Files",
                    "command": "cd /tmp/ext && ls",
                    "columns": ["name"],
                    "actions": [{"title": "Delete", "command": "cd /tmp/ext && rm {{name}}", "confirm": True}],
                }
            ],
        }
        a.nav("Extensions")
        a.click(button("Add your own"))
        a.fill("//label[contains(span, 'Extension file')]//textarea", json.dumps(ext))
        a.click(button("Review"))
        a.see("cd /tmp/ext && rm {{name}}")
        a.click(button("Add Test files"))
        a.nav("Terminals")
        a.click("//button[@aria-label='Server tools']")
        a.click("//button[contains(@class, 'tool-row')][contains(., 'PWNED')]")
        a.click(button("Delete"))
        a.click("//*[@role='alertdialog']" + button("Delete"))
        wait_for("the file to go", lambda: self.pw.sh("ls /tmp/ext").split() == ["plain"])
        a.gone("//button[contains(@class, 'tool-row')][contains(., 'PWNED')]")

    def every_page_can_be_read(self):
        """Contrast, names and click areas (WCAG 2.2 AA), which unit tests can't see drawn."""
        a = self.app
        root = os.path.join(os.path.dirname(__file__), "../../apps/desktop/node_modules")
        with open(os.path.join(root, "axe-core/axe.min.js")) as f:
            a.js(f.read() + "; window.axe = axe;")
        check = (
            "const done = arguments[0];"
            "axe.run(document, {runOnly: ['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'],"
            "  resultTypes: ['violations']}).then(r => done(r.violations.flatMap("
            "  v => v.nodes.map(n => `${v.id}: ${n.target} ${n.failureSummary}`))), e => done([`${e}`]))"
        )
        still = (
            "return document.getAnimations().every(x => x.playState !== 'running'"
            " || x.effect.getComputedTiming().endTime === Infinity)"
        )
        theme = "return document.documentElement.dataset.theme"
        first = a.js(theme)
        for wanted in ("light", "dark"):
            if a.js(theme) != wanted:
                a.nav("Appearance")
                a.click("//button[@role='tab'][normalize-space()='Theme']")
                a.click(f"//button[contains(., 'Default {wanted}')]")
                wait_for(f"the {wanted} theme", lambda w=wanted: a.js(theme) == w)
            for page in (
                "Hosts", "Files", "Port forwarding", "Snippets", "Keychain", "Vault",
                "Extensions", "Appearance",
            ):
                a.nav(page)
                time.sleep(0.4)
                wait_for("the page to stand still", lambda: a.js(still))  # what fades in is pale at first
                found = a.js_async(check)
                assert not found, f"{page}, {wanted}: {found[:4]}"
                wide = a.js(
                    "return [...document.querySelectorAll('.tree-list, .view-body, .detail')]"
                    ".filter(e => e.scrollWidth > e.clientWidth + 1).map(e => e.className)"
                )
                assert not wide, f"{page} scrolls sideways: {wide}"
        assert a.js(theme) == first, "the journeys that follow expect the first theme"

    def about_lists_the_software_inside(self):
        """The licence texts are inside the program, and the web view may read them."""
        a = self.app
        a.nav("Appearance")
        a.click("//button[@role='tab'][normalize-space()='About']")
        a.click("//button[normalize-space()='Show licences']")
        a.find("//summary[contains(., 'russh ')]")
        a.find("//summary[contains(., 'react ')]")
        a.nav("Hosts")

    def a_backup_needs_the_master_password(self):
        a, path = self.app, os.path.join(self.home, "backup.age")
        a.nav("Vault")
        file = path_field("Backup file")
        if "DISPLAY" in a.env:
            a.click("//label[.='Backup file']/following::button[1]")
            wait_for("the system's window for a file",
                     lambda: enter_in_window(a.env["DISPLAY"], "Save the backup as"))
            wait_for("the chosen path", lambda: a.find(file) and a.js(
                "return [...document.querySelectorAll('.path-field input')].some(i => i.value.endsWith('/acorn-backup.age'))"))
        a.fill(file, path)
        a.fill(field("Backup passphrase"), "for the file only")
        a.fill(field("The same again"), "for the file only")
        master = field("Master password of this vault")
        a.fill(master, "not the password")
        a.click(button("Export backup"))
        a.find("//*[contains(@class, 'toast')][contains(., 'password')]")
        assert not os.path.exists(path), "a backup was written with a wrong master password"
        a.fill(master, MASTER)
        a.click(button("Export backup"))
        wait_for("the backup", lambda: os.path.exists(path))
        with open(path, "rb") as f:
            assert f.read(21) == b"age-encryption.org/v1", "the backup isn't an age file"

    def a_device_is_plugged_into_another(self):
        """The network drawing, saved by the backend and drawn from what it answers."""
        a = self.app
        a.nav("Hosts")
        a.click("//*[@role='radio'][contains(., 'Network')]")
        a.click("//button[@aria-label='Say where e2e-pw is plugged in']")
        a.choose("Plugged into", "e2e-bastion")
        a.fill(field("Port there"), "Gi1/0/3")
        a.click("//*[@role='dialog']" + button("Save"))
        a.find("//ul[@aria-label='Devices, by what they are plugged into']"
               "//*[contains(., 'plugged into e2e-bastion, port Gi1/0/3')]")
        a.find("//button[@aria-label='e2e-bastion: 1 device behind it']")
        a.click("//*[@role='radio'][contains(., 'Map')]")

    def looks_restyle_the_running_app(self):
        """Changing theme used to abort WebKit when it ran without hardware compositing."""
        a = self.app
        a.nav("Appearance")
        for name, backdrop in (("Phosphor", "grid"), ("Morning paper", "none")):
            a.click(f"//button[contains(@class, 'look-card')][contains(., '{name}')]")
            wait_for(
                f"the {name} look",
                lambda b=backdrop: a.js("return document.documentElement.dataset.backdrop") == b,
            )
        a.click(button("Undo"))

    def every_theme_and_look_can_be_worn(self):
        """Themes came without colours, and the page after wearing one was an empty window."""
        a = self.app
        tab = "[...document.querySelectorAll('[role=tab]')].find(t => t.textContent.trim() === arguments[0]).click()"
        seen = "return [...document.querySelectorAll('.theme-preview')].map(e => e.style.background)"
        for kind, cards in (("Looks", ".look-card"), ("Theme", ".theme-card")):
            a.nav("Appearance")
            a.js(tab, kind)
            count = f"return document.querySelectorAll('{cards}').length"
            wait_for(f"the cards of {kind}", lambda c=count: a.js(c) > 20)
            if kind == "Theme":
                colours = a.js(seen)
                assert all(colours) and len(set(colours)) > 20, f"cards without colours: {colours}"
            for n in range(a.js(count)):
                a.js(f"document.querySelectorAll('{cards}')[arguments[0]].click()", n)
                time.sleep(0.05)
                assert a.js(count) > 20, f"the page is gone after number {n} of {kind}"
            a.click(button("Undo") if kind == "Looks" else "//button[contains(@class, 'theme-card')]")
        a.nav("Terminals")

    def every_look_can_be_read(self):
        """Our colours for states stood on the backgrounds of other themes, where they were too faint."""
        a = self.app
        with open(os.path.join(os.path.dirname(__file__), "contrast.js"), encoding="utf-8") as f:
            measure = f.read()
        a.nav("Appearance")
        a.js("[...document.querySelectorAll('[role=tab]')].find(t => t.textContent.trim() === 'Looks').click()")
        count = "return document.querySelectorAll('.look-card').length"
        wait_for("the looks", lambda: a.js(count) > 20)
        # Colours fade from one look to the next. Measured half way, they would be neither.
        a.js("const s = document.createElement('style'); s.id = 'still';"
             "s.textContent = '*, *::before, *::after { transition: none !important }';"
             "document.head.append(s)")
        # Notices of the journey before are faint while they go. Errors stay, and are measured.
        wait_for("old notices to go", lambda: not a.js(
            "return [...document.querySelectorAll('.toast, .toast-line')]"
            ".some(t => t.textContent.includes('Theme: '))"), timeout=30)
        bad = {}
        for n in range(a.js(count)):
            name = a.js("const c = document.querySelectorAll('.look-card')[arguments[0]];"
                        "c.click(); return c.textContent.trim().slice(-30)", n)
            # Marked as the chosen one in the same step as its colours are set.
            wait_for(f"the look {name}", lambda n=n: a.js(
                "return document.querySelectorAll('.look-card')[arguments[0]].matches("
                "'[aria-pressed=true], [aria-checked=true], .is-active, .is-selected')", n))
            # The cards show other looks in those looks' own colours.
            if faint := a.js(measure, ".look-card"):
                bad[name] = faint
        a.js("document.getElementById('still').remove()")
        a.click(button("Undo"))
        assert not bad, f"too faint to read: {bad}"

    def the_layout_changes_without_closing_anything(self):
        """Every preset and each switch, with the same shell alive throughout."""
        a = self.app

        def alive(mark):
            a.click("(//*[@role='tab'][contains(., 'e2e-bastion')])[1]")
            a.js("document.querySelector('.slot:not([hidden]) .xterm-helper-textarea').focus()")
            assert self.run_in_shell(self.key, "echo $$", f"/tmp/pid-{mark}") == pid

        a.nav("Terminals")
        a.click("(//*[@role='tab'][contains(., 'e2e-bastion')])[1]")
        a.js("document.querySelector('.slot:not([hidden]) .xterm-helper-textarea').focus()")
        pid = self.run_in_shell(self.key, "echo $$", "/tmp/pid")
        a.click("//nav[starts-with(@aria-label, 'Pages of')]" + button("Files"))
        a.find("//aside[starts-with(@aria-label, 'Files on')]//section[@aria-label='Server']")
        a.nav("Appearance")
        a.click("//button[@role='tab'][normalize-space()='Interface']")
        for choice in ("Tabs on top", "On their own page", "Prompt"):
            a.click(button(choice))
        alive("switches")
        a.nav("Appearance")
        a.click("//button[@role='tab'][normalize-space()='Interface']")
        a.click("//button[@role='radio'][contains(., 'Focus')]")
        a.gone("//nav[@aria-label='Main']")
        alive("focus")
        a.click("//button[@aria-label='All pages']")
        a.click("//*[@role='menuitem'][contains(., 'Appearance')]")
        a.click("//button[@role='tab'][normalize-space()='Interface']")
        a.click("//button[@role='radio'][contains(., 'Servers')]")
        a.find("//nav[@aria-label='Main']")
        alive("servers")

    def sessions_are_sorted_by_what_needs_you(self):
        """Watch: a real shell runs, fails out of sight, and comes first until somebody looks."""
        a = self.app

        def layout(name):
            a.nav("Appearance")
            a.click("//button[@role='tab'][normalize-space()='Interface']")
            a.click(f"//button[@role='radio'][contains(., '{name}')]")

        def line(part):
            return f"//*[@role='tablist'][@aria-label='{part}']//*[@role='tab'][contains(., 'e2e-bastion')]"

        layout("Watch")
        a.click("(//*[@role='tab'][contains(., 'e2e-bastion')])[1]")
        a.js("document.querySelector('.slot:not([hidden]) .xterm-helper-textarea').focus()")
        a.terminal_has_keyboard()
        # What a shell with marks prints around a command.
        marks = "printf '\\e]133;A\\a\\e]133;C\\a'; sleep 25; (exit 3); printf '\\e]133;D;%s\\a' $?"
        a.keys(marks + ENTER)
        a.find(line("Running"))
        a.click("//nav[@aria-label='Main']//button[@aria-label='Start']")
        a.find(line("Needs you"), 60)
        a.find("//h1[normalize-space()='1 session needs you']")
        a.click("//button[contains(@class, 'home-card')][contains(., 'exit code 3')]")
        a.find(line("Quiet"))
        layout("Servers")

    def three_panels_keep_their_shells(self):
        """More than two panels, with every text row inside its own panel."""
        a = self.app
        count = "return document.querySelectorAll('.slot:not([hidden]) .xterm-screen').length"
        spill = """return Math.max(...[...document.querySelectorAll(
            '.slot:not([hidden]) .terminal-host')].map((h) =>
            h.querySelector('.xterm-screen').getBoundingClientRect().bottom
            - h.getBoundingClientRect().bottom))"""

        def bastion():
            a.click("(//*[@role='tab'][contains(., 'e2e-bastion')])[1]")
            a.js("document.querySelector('.pane.is-focused .xterm-helper-textarea').focus()")

        bastion()
        pid = self.run_in_shell(self.key, "echo $$", "/tmp/pane-pid")
        for label, panels in (("Split right", 2), ("Split down", 3)):
            a.click(f"//button[@aria-label='{label}']")
            wait_for(f"{panels} panels", lambda n=panels: a.js(count) == n)
        for item, panels in (("Grid", 3), ("Zoom this panel", 1), ("Show all panels", 3)):
            a.click("//button[@aria-label='Panels']")
            a.click(f"//*[@role='menuitem'][normalize-space()='{item}']")
            wait_for(f"{panels} panels after {item}", lambda n=panels: a.js(count) == n)
            time.sleep(0.3)
            assert a.js(spill) <= 0, f"text runs {a.js(spill)}px out of its panel after {item}"
        bastion()
        assert self.run_in_shell(self.key, "echo $$", "/tmp/pane-pid2") == pid
        for panels in (2, 1):
            a.click("//button[@aria-label='Panels']")
            a.click("//*[@role='menuitem'][normalize-space()='Hide this panel']")
            wait_for(f"{panels} panels", lambda n=panels: a.js(count) == n)
        bastion()
        assert self.run_in_shell(self.key, "echo $$", "/tmp/pane-pid3") == pid

    def files_go_from_server_to_server(self):
        a = self.app
        self.key.sh("su tester -c 'mkdir -p ~/outbox && echo between > ~/outbox/note.txt'")
        a.click("//*[@role='tab'][contains(., 'e2e-pw')]")
        a.nav("Files")
        a.choose("Session", "e2e-pw")
        a.choose("Copy between", "e2e-bastion")
        a.click("//section[@aria-label='Server e2e-bastion']//li[contains(., 'outbox')]//input")
        a.click("//section[@aria-label='Server e2e-bastion']//button[contains(., 'Copy 1')]")
        copied = "cat /home/tester/outbox/note.txt 2>/dev/null"
        assert wait_for("the copy", lambda: self.pw.sh(copied)) == "between"
        a.choose("Copy between", "This computer")
        a.find("//section[@aria-label='This computer']")

    def a_proxy_and_variables_are_used(self):
        """Through a SOCKS5 proxy that alone knows the server's name."""
        a, asked = self.app, []
        listener = socket.create_server(("127.0.0.1", 0))

        def serve():
            # Twice: trusting a new host key starts a second connection.
            while True:
                try:
                    client, _ = listener.accept()
                except OSError:
                    return
                client.recv(3)
                client.sendall(b"\x05\x00")
                request = client.recv(300)
                asked.append(request[5 : 5 + request[4]].decode())
                server = socket.create_connection(("127.0.0.1", self.pw.port))
                client.sendall(b"\x05\x00\x00\x01" + bytes(6))
                for one, two in ((client, server), (server, client)):
                    threading.Thread(target=pipe, args=(one, two), daemon=True).start()

        def pipe(source, target):
            try:
                while data := source.recv(65536):
                    target.sendall(data)
            except OSError:
                pass

        def edit(host, proxy, env):
            a.nav("Hosts")
            a.click("//button[@aria-label='Edit e2e-pw']")
            a.fill(f"{DIALOG}{field('Hostname')}", host)
            a.fill("//input[@placeholder='socks5://127.0.0.1:1080']", proxy)
            a.fill("//label[contains(span, 'Environment variables')]//textarea", env)
            a.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
            a.gone(DIALOG)

        threading.Thread(target=serve, daemon=True).start()
        edit("only-behind.test", f"socks5://127.0.0.1:{listener.getsockname()[1]}", "LC_ACORN=through")
        a.click("//button[@aria-label='Connect to e2e-pw']")
        a.click(button("Trust and connect"))
        assert self.run_in_shell(self.pw, "echo $LC_ACORN", "/tmp/env") == "through"
        assert set(asked) == {"only-behind.test"}, asked
        edit("127.0.0.1", "", "")
        listener.close()

    def printed_paths_and_ports_open(self):
        a = self.app
        a.click("//*[@role='tab'][contains(., 'e2e-pw')]")
        a.terminal_has_keyboard()
        # Files and tools beside it are still open from before.
        for close in ("Close files", "Close server tools"):
            if a.js(f"return !!document.querySelector('[aria-label=\"{close}\"]')"):
                a.click(f"//button[@aria-label='{close}']")
        a.terminal_has_keyboard()
        # The server's own sshd stands in for a web page.
        a.keys("clear; echo http://localhost:22/hello; echo /etc/ssh/sshd_config" + ENTER)
        time.sleep(1)
        a.ctrl_click_cell(12, 0)
        opened = os.path.join(self.home, "opened-link")
        wait_for("the browser", lambda: os.path.exists(opened) and os.path.getsize(opened))
        with open(opened) as f:
            url = f.read().strip()
        assert url.startswith("http://127.0.0.1:") and url.endswith("/hello"), url
        with socket.create_connection(("127.0.0.1", int(url.split(":")[2].split("/")[0])), 5) as s:
            assert s.recv(8).startswith(b"SSH-2.0"), "the tunnel leads elsewhere"
        a.ctrl_click_cell(8, 1)
        a.find("//aside[contains(@class, 'files-beside')]//*[contains(., 'sshd_config')]")
        a.find("//*[contains(@class, 'file-row') and contains(@class, 'is-selected')][contains(., 'sshd_config')]")
        a.click("//button[@aria-label='Close files']")

    def production_asks_before_something_destructive(self):
        a, ask = self.app, "//*[@role='alertdialog'][contains(., 'Deletes a folder')]"
        a.nav("Hosts")
        a.click("//button[@aria-label='Edit e2e-pw']")
        a.click(f"{DIALOG}//*[@role='radio'][normalize-space()='prod']")
        a.click(f"{DIALOG}//button[starts-with(normalize-space(), 'Save')]")
        a.gone(DIALOG)
        a.click("//button[@aria-label='Connect to e2e-pw']")
        a.find("//*[@class='prod-watermark']")
        self.run_in_shell(self.pw, "mkdir -p /tmp/guarded && echo ok", "/tmp/made")
        a.keys("rm -rf /tmp/guarded" + ENTER)
        a.find(ask)
        time.sleep(0.3)
        assert self.pw.sh("ls -d /tmp/guarded"), "it ran without an answer"
        a.click(f"{ask}//button[contains(., 't run')]")
        a.gone(ask)
        # Still on the prompt. The second time it is meant.
        a.keys(ENTER)
        a.click(f"{ask}{button('Run it')}")
        wait_for("the folder to go", lambda: not self.pw.sh("ls -d /tmp/guarded 2>/dev/null"))
        # From the shell's history, where only the screen knows the command.
        self.pw.sh("su tester -c 'mkdir /tmp/guarded'")
        a.keys("\ue013" + ENTER)  # Arrow up
        a.find(ask)
        a.keys("\ue00c")  # Escape
        a.gone(ask)
        assert self.pw.sh("ls -d /tmp/guarded")
        a.keys("\ue003" * 25)

    def the_sidebar_folds_away(self):
        """By button and shortcut, to look at from the edge, and without touching the shell."""
        a = self.app
        a.nav("Terminals")
        tree = "//aside[@aria-label='Servers']"
        columns = "return document.querySelector('.slot:not([hidden]) .xterm-screen').offsetWidth"
        narrow = a.js(columns)
        a.click("//button[@aria-label='Hide the sidebar']")
        a.gone(tree)
        a.gone("//*[contains(@class, 'sidebar-picture')]")
        wait_for("a wider terminal", lambda: a.js(columns) > narrow + 20)
        a.js(
            "document.querySelector('.peek-edge')"
            ".dispatchEvent(new PointerEvent('pointerover', { bubbles: true }))"
        )
        a.find(tree)
        assert a.js(columns) > narrow + 20, "looking at the sidebar must not resize the terminal"
        a.click("//button[@aria-label='Show the sidebar']")
        a.gone("//*[contains(@class, 'is-peek')]")
        a.find(tree)
        wait_for("the old width", lambda: a.js(columns) == narrow)

    def columns(self, server):
        """How many characters fit beside each other, as the shell was told."""
        server.sh("rm -f /tmp/cols")
        self.app.js("document.querySelector('.slot:not([hidden]) .xterm-helper-textarea').focus()")
        return int(self.run_in_shell(server, "stty size", "/tmp/cols").split()[1])

    def a_font_file_reaches_the_terminal(self):
        """The page used to say "Using font …" while the terminal kept drawing the old one."""
        a = self.app
        a.nav("Terminals")
        before = self.columns(self.pw)
        a.nav("Appearance")
        a.click("//button[@role='tab'][normalize-space()='Terminal']")
        a.find("//span[normalize-space()='Your fonts']")
        # Not monospaced, so its cells can't be as wide as the ones before.
        font = os.path.join(os.path.dirname(__file__), *FONT)
        with open(font, "rb") as f:
            data = base64.b64encode(f.read()).decode()
        a.js(
            "const file = new File([Uint8Array.from(atob(arguments[0]), c => c.charCodeAt(0))],"
            "  'E2eFont-Regular.woff2');"
            "const input = document.querySelector('input[type=file][accept*=woff]');"
            "const d = new DataTransfer(); d.items.add(file); input.files = d.files;"
            "input.dispatchEvent(new Event('change', { bubbles: true }));",
            data,
        )
        a.find("//ul[@aria-label='Your fonts']//li[contains(., 'E2eFont')]")
        a.nav("Terminals")
        wait_for("the terminal to measure the font", lambda: self.columns(self.pw) != before)
        self.font_columns = self.columns(self.pw)

    def pictures_show_only_when_wanted(self):
        """The decoder is WebAssembly, which the content policy has to allow."""
        a = self.app
        # A red Sixel picture, and a blue PNG the way iTerm sends it.
        png = (
            b"\x89PNG\r\n\x1a\n"
            + self.png_part(b"IHDR", struct.pack(">IIBBBBB", 40, 40, 8, 2, 0, 0, 0))
            + self.png_part(b"IDAT", zlib.compress((b"\0" + b"\0\0\xff" * 40) * 40))
            + self.png_part(b"IEND", b"")
        )
        sent = (
            b"\x1bPq#1;2;100;0;0#1" + b"!60~-" * 6 + b"\x1b\\\n"
            b"\x1b]1337;File=inline=1;size=%d:%s\x07\n" % (len(png), base64.b64encode(png))
        )
        self.pw.sh(f"echo {base64.b64encode(sent).decode()} | base64 -d > /tmp/pictures")
        points = (
            "const seen = { red: 0, blue: 0 };"
            "for (const c of document.querySelectorAll('canvas.xterm-image-layer')) {"
            "  if (!c.width || !c.height || !c.getClientRects().length) continue;"
            "  const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;"
            "  for (let i = 0; i < d.length; i += 4) {"
            "    if (d[i] > 200 && d[i + 2] < 60 && d[i + 3] > 200) seen.red++;"
            "    if (d[i + 2] > 200 && d[i] < 60 && d[i + 3] > 200) seen.blue++;"
            "  }"
            "}"
            "return seen;"
        )
        a.nav("Terminals")
        a.terminal_has_keyboard()
        a.keys("clear; cat /tmp/pictures" + ENTER)
        time.sleep(1)
        assert a.js(points) == {"red": 0, "blue": 0}
        a.nav("Appearance")
        a.click("//button[@role='tab'][normalize-space()='Terminal']")
        # The row, as a person would: the drawn switch lies over its checkbox.
        row = "//label[contains(., 'Pictures in the terminal')]"
        # Bringing something into view moves its list, never the window around it.
        moved = a.js(
            "const moved = [];"
            "for (let e = arguments[0]; e; e = e.parentElement) {"
            "  if (['auto', 'scroll'].includes(getComputedStyle(e).overflowY)) continue;"
            "  const was = e.scrollTop; e.scrollTop = was + 50;"
            "  if (e.scrollTop !== was) moved.push(`${e.tagName}.${e.className} ${e.scrollHeight}/${e.clientHeight}`);"
            "  e.scrollTop = was;"
            "}"
            "return moved;",
            {ELEM: a.find(row)},
        )
        assert not moved, f"the window itself can be moved: {moved}"
        a.click(row)
        a.nav("Terminals")
        time.sleep(1)
        a.terminal_has_keyboard()
        a.keys("clear; cat /tmp/pictures" + ENTER)
        try:
            wait_for("both pictures", lambda: min(a.js(points).values()) > 500)
        except AssertionError:
            raise AssertionError(f"coloured points: {a.js(points)}") from None

    @staticmethod
    def png_part(kind, data):
        check = zlib.crc32(kind + data)
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", check)

    def changed_host_key_is_blocked(self):
        a = self.app
        self.pw.sh("rm -f /etc/ssh/ssh_host_*; ssh-keygen -A; kill -HUP 1")
        time.sleep(0.5)
        a.nav("Hosts")
        a.click("//button[@aria-label='Connect to e2e-pw']")
        a.see("Host key verification failed (blocked)")
        assert not a.js("return /connect anyway|trust and connect/i.test(document.body.innerText)")
        a.click(button("Close"))

    def no_secrets_outside_the_encrypted_vault(self):
        stored = self.app.js("return JSON.stringify(localStorage) + document.body.innerHTML")
        blobs = {"webview": stored.encode()}
        for root, _, files in os.walk(self.home):
            for name in files:
                path = os.path.join(root, name)
                if os.path.basename(root) != ".ssh":
                    with open(path, "rb") as f:
                        blobs[path] = f.read()
        assert any(p.endswith("vault.db") for p in blobs), "vault.db was not in the throwaway HOME"
        for where, data in blobs.items():
            for secret in (PASSWORD, MASTER, IN_MESSAGE, "OPENSSH PRIVATE KEY"):
                assert secret.encode() not in data, f"a password is readable in {where}"

    def the_vault_locks_with_the_screen(self):
        a, page = self.app, "//*[@id='lock-title']"
        if not self.logind:
            print("SKIP locking with the screen: needs dbus-daemon and python3-gobject")
            return

        def announce(what):
            self.logind.stdin.write(f"{what}\n".encode())
            self.logind.stdin.flush()

        def unlock():
            # The page, not the notice: the notice of the last lock can still be there.
            a.see("Enter your master password to open")
            a.see("Vault locked with the screen")
            assert "e2e-pw" not in a.js("return document.body.innerText"), "hosts are still shown"
            a.fill(field("Master password"), f"not {MASTER}")
            a.keys(ENTER)
            a.find("//*[@id='unlock-error']/*[@role='alert'][contains(., 'Wrong master password')]")
            a.fill(field("Master password"), MASTER)
            a.keys(ENTER)
            a.nav("Vault")
            a.find(page)

        a.nav("Vault")
        a.find(page)
        announce("lock-other")
        time.sleep(1)
        a.find(page)
        for what in ("lock", "sleep"):
            announce(what)
            unlock()
        # Switched off, nothing happens.
        a.click("//label[contains(., 'when the screen locks')]//input")
        time.sleep(0.3)
        announce("lock")
        time.sleep(1.5)
        a.find(page)

    def a_restart_keeps_the_font(self):
        self.app.quit()
        a = self.app = self.reopen()
        a.fill(field("Master password"), MASTER)
        a.keys(ENTER)
        a.nav("Hosts")
        a.find("//*[contains(@class, 'host-main')]//*[@data-icon='access-point']")
        a.click("//button[@aria-label='Connect to e2e-bastion']")
        a.find("//*[contains(@class, 'xterm-screen')]")
        wait_for("the font after a restart", lambda: self.columns(self.key) == self.font_columns)

    ORDER = [
        onboarding_and_import,
        password_prompt_retry_and_save,
        first_pty_size_matches_the_window,
        fast_typing_arrives_in_order,
        words_are_found_and_coloured,
        a_recording_lands_in_a_private_file,
        files_open_and_copy_both_ways,
        a_remote_file_is_edited_here_and_sent_back,
        a_host_wears_its_own_icon,
        an_icon_is_chosen_from_the_list,
        tunnel_forwards_and_dies_with_its_session,
        an_extension_lists_and_acts_without_being_tricked,
        a_dropped_session_reconnects_by_itself,
        a_reconnected_session_can_end_again,
        typing_never_reaches_a_hidden_session,
        text_from_another_program_is_pasted,
        a_picture_is_pasted_as_a_path,
        a_dropped_file_lands_where_the_shell_is,
        quick_connect_with_two_factor,
        typing_shows_at_once_on_a_slow_connection,
        imported_proxy_jump_and_key_file,
        generated_key_is_installed_and_signs_in,
        a_password_gives_way_to_a_key,
        a_second_computer_gets_the_vault_through_a_folder,
        another_computer_gets_the_vault_through_the_users_server,
        devices_from_the_private_network_become_hosts,
        a_copied_message_becomes_a_host,
        a_separate_vault_shares_nothing,
        servers_from_another_app_are_imported,
        a_host_starts_its_command_and_tunnel_and_names_its_system,
        typing_suggests_what_was_typed_before,
        a_host_opens_in_kitty,
        mosh_outlives_its_ssh_connection,
        a_big_window_gets_bigger_text,
        messages_leave_the_icons_where_they_are,
        the_browser_is_not_showing,
        every_page_can_be_read,
        about_lists_the_software_inside,
        a_backup_needs_the_master_password,
        a_device_is_plugged_into_another,
        looks_restyle_the_running_app,
        every_theme_and_look_can_be_worn,
        every_look_can_be_read,
        the_layout_changes_without_closing_anything,
        sessions_are_sorted_by_what_needs_you,
        the_sidebar_folds_away,
        three_panels_keep_their_shells,
        files_go_from_server_to_server,
        a_proxy_and_variables_are_used,
        printed_paths_and_ports_open,
        production_asks_before_something_destructive,
        a_font_file_reaches_the_terminal,
        pictures_show_only_when_wanted,
        changed_host_key_is_blocked,
        no_secrets_outside_the_encrypted_vault,
        the_vault_locks_with_the_screen,
        a_restart_keeps_the_font,
    ]


def start(args, work, cleanup):
    """Start servers, a private display and the app; returns the journeys to run on it."""
    home = os.path.join(work, "home")
    os.makedirs(os.path.join(home, ".ssh"), mode=0o700)
    servers = []
    # Given back last, when the servers are gone.
    cleanup.append(wait_for_mosh_port().close)
    for auth in ("password", "otp", "key", "both"):
        servers.append(Server(args.engine, args.image, auth))
        cleanup.append(servers[-1].stop)
    pw, otp, key, both = servers
    with open(os.path.join(home, ".ssh", "config"), "w") as f:
        f.write(
            f"Host e2e-pw\n  HostName 127.0.0.1\n  Port {pw.port}\n  User tester\n"
            "  Ciphers aes256-ctr\n"
            f"Host e2e-both\n  HostName 127.0.0.1\n  Port {both.port}\n  User tester\n"
            # `localhost:22` means the bastion itself, so a dropped ProxyJump can't reach it.
            f"Host e2e-bastion\n  HostName 127.0.0.1\n  Port {key.port}\n  User tester\n"
            "  IdentityFile ~/.ssh/id_e2e\n"
            "Host e2e-inner\n  HostName localhost\n  User tester\n  ProxyJump e2e-bastion\n"
            "  IdentityFile ~/.ssh/id_e2e\n"
        )
    with open(os.path.join(home, ".ssh", "id_e2e"), "w") as f:
        f.write(key.sh("cat /harness/id_ed25519") + "\n")

    # Stand-ins, so a real network on this machine is never asked.
    programs = os.path.join(work, "bin")
    os.makedirs(programs)
    peers = {
        name: {
            "HostName": name,
            "DNSName": f"{name}.test.ts.net.",
            "OS": system,
            "TailscaleIPs": [ip],
            "Online": True,
        }
        for name, system, ip in (
            ("e2e-nas", "linux", "100.64.0.2"),
            ("e2e-phone", "iOS", "100.64.0.3"),
        )
    }
    status = {
        "BackendState": "Running",
        "CurrentTailnet": {"MagicDNSEnabled": True},
        "Peer": peers,
    }
    for name, script in (
        ("tailscale", f"cat <<'X'\n{json.dumps(status)}\nX"),
        ("netbird", "exit 1"),
        # A text editor that adds a line, as if somebody typed it and saved.
        ("xdg-mime", "echo e2e-editor.desktop"),
        ("xdg-open", 'echo "$1" > "$HOME/opened-link"'),
        ("gtk-launch", 'sleep 2; echo "edited here" >> "$2"; echo "$2" > "$HOME/edited-path"'),
    ):
        path = os.path.join(programs, name)
        with open(path, "w") as f:
            f.write(f"#!/bin/sh\n{script}\n")
        os.chmod(path, 0o755)

    # Only what the app needs: no SSH_AUTH_SOCK, no session bus, no real HOME.
    env = {
        "PATH": programs + os.pathsep + os.environ["PATH"],
        "LANG": "C.UTF-8",
        "HOME": home,
        "XDG_RUNTIME_DIR": os.path.join(work, "run"),
        "USER": "e2e",
        "GDK_BACKEND": "x11",
        "TAURI_AUTOMATION": "true",
        "TAURI_WEBVIEW_AUTOMATION": "true",
        # No graphics chip on this display. The app then chooses plain drawing by itself.
        "LIBGL_ALWAYS_SOFTWARE": "1",
        # Kept between runs, as on a real computer. Otherwise the graphics driver compiles its
        # programs at every start, and frames of 50 ms are blamed on the app.
        "MESA_SHADER_CACHE_DIR": os.path.join(tempfile.gettempdir(), "acorn-e2e-shaders"),
        # Settings to try out, such as E2E_ENV="WEBKIT_SKIA_ENABLE_CPU_RENDERING=1 JSC_logGC=1".
        **dict(pair.split("=", 1) for pair in os.environ.get("E2E_ENV", "").split()),
    }
    os.makedirs(env["XDG_RUNTIME_DIR"], mode=0o700)
    log = open(os.path.join(args.artifacts, "driver.log"), "w")

    def spawn(cmd, env=env, **kw):
        p = subprocess.Popen(cmd, env=env, stderr=log, start_new_session=True, **kw)

        def stop():
            try:
                os.killpg(p.pid, signal.SIGTERM)
                p.wait(5)
            except ProcessLookupError:
                pass
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL)

        cleanup.append(stop)
        return p

    # A system bus of our own, so locking the real screen doesn't disturb a run.
    address = f"unix:path={work}/system-bus"
    env["DBUS_SYSTEM_BUS_ADDRESS"] = address
    logind = None
    python = "/usr/bin/python3"  # where distributions install python3-gobject
    if (
        shutil.which("dbus-daemon")
        and subprocess.run([python, "-c", "import gi"], stderr=subprocess.DEVNULL).returncode == 0
    ):
        spawn(["dbus-daemon", "--session", "--nofork", f"--address={address}"], stdout=log)
        wait_for("the bus", lambda: os.path.exists(f"{work}/system-bus"))
        stand_in = os.path.join(os.path.dirname(os.path.abspath(__file__)), "logind.py")
        logind = spawn(
            [python, stand_in, address], stdin=subprocess.PIPE, stdout=subprocess.PIPE
        )
        assert logind.stdout.readline() == b"ready\n", "the logind stand-in didn't start"

    if args.gpu:
        # A desktop without a screen, drawn by the real graphics chip. It has its own runtime
        # folder, so it never touches the session of whoever runs this.
        config = os.path.join(work, "sway.conf")
        with open(config, "w") as f:
            scale = os.environ.get("E2E_SCALE", "1")  # 2 for a screen with twice as many pixels
            f.write(
                f"xwayland disable\noutput HEADLESS-1 mode 1920x1080@60Hz scale {scale}\n"
                "default_border none\n"
            )
        del env["LIBGL_ALWAYS_SOFTWARE"]
        env["GDK_BACKEND"] = "wayland"
        screen = {"WLR_BACKENDS": "headless", "WLR_LIBINPUT_NO_DEVICES": "1", "WLR_RENDERER": "gles2"}
        spawn(["sway", "--verbose", "--config", config], env={**env, **screen}, stdout=log)
        sockets = os.path.join(env["XDG_RUNTIME_DIR"], "wayland-*[0-9]")
        wait_for("sway", lambda: glob.glob(sockets))
        env["WAYLAND_DISPLAY"] = os.path.basename(glob.glob(sockets)[0])
    else:
        read_fd, write_fd = os.pipe()
        spawn(
            ["Xvfb", "-displayfd", str(write_fd), "-screen", "0", f"{args.screen}x24", "-nolisten", "tcp"],
            pass_fds=[write_fd],
        )
        os.close(write_fd)
        env["DISPLAY"] = ":" + os.read(read_fd, 16).decode().strip()

    def open_app(env, *options):
        port = free_port()
        spawn(["WebKitWebDriver", f"--port={port}", "--host=127.0.0.1"], env=env, stdout=log)
        wait_for("WebKitWebDriver", lambda: port_open(port))
        app = App(f"http://127.0.0.1:{port}", args.app, options)
        app.env = env
        cleanup.append(app.quit)
        return app

    def second_computer(name="second"):
        other = os.path.join(work, name)
        os.makedirs(os.path.join(other, "run"), mode=0o700)
        return open_app({**env, "HOME": other, "XDG_RUNTIME_DIR": os.path.join(other, "run")})

    for s in servers:
        wait_for(s.name, lambda s=s: ssh_banner(s.port), 30)

    journeys = Journeys(open_app(env), home, pw, otp, key, both, second_computer)
    journeys.logind = logind
    journeys.reopen = lambda *options: open_app(env, *options)
    return journeys


def chosen(args):
    """All journeys, or those up to and including --until. Each builds on the ones before."""
    names = [step.__name__ for step in Journeys.ORDER]
    return Journeys.ORDER[: names.index(args.until) + 1 if args.until else None]


# Errors of the page since the last look. The first look starts it, also after a restart.
PAGE_ERRORS = """
if (!window.pageErrors) {
  window.pageErrors = [];
  const add = (e) => pageErrors.push(String(e?.stack || e).slice(0, 600));
  addEventListener('error', (e) => add(e.error || e.message));
  addEventListener('unhandledrejection', (e) => add(e.reason));
  const log = console.error;
  console.error = (...all) => { add(all.map(String).join(' ')); log(...all); };
}
return pageErrors.splice(0);
"""


def run(args, work, cleanup):
    journeys = start(args, work, cleanup)
    for step in chosen(args):
        name, began = step.__name__, time.monotonic()
        try:
            journeys.app.js(PAGE_ERRORS)
            step(journeys)
            errors = journeys.app.js(PAGE_ERRORS)
            assert not errors, f"the page reported errors: {errors}"
        except Exception:
            traceback.print_exc()
            shot = os.path.join(args.artifacts, f"{name}.png")
            app = journeys.app
            app.shot(shot)
            print(f"FAIL {name}\n     screenshot: {shot}\n     on screen: {app.text()[:1500]!r}")
            if journeys.other:
                journeys.other.shot(shot.replace(".png", "-second.png"))
                print(f"     second computer: {journeys.other.text()[:1500]!r}")
            return 1
        print(f"PASS {name} ({time.monotonic() - began:.1f}s)", flush=True)
    return 0


def repeat(measure, args, work, cleanup):
    """Measure in a fresh app and fresh servers each time. One number alone says little here."""
    seen = {}
    print(f"load of this computer at the start: {os.getloadavg()[0]:.1f}", flush=True)
    for n in range(args.runs):
        own = os.path.join(work, f"run-{n}")
        os.makedirs(own)
        try:
            for name, value in measure(args, own, cleanup).items():
                seen.setdefault(name, []).append(value)
        finally:
            while cleanup:
                cleanup.pop()()
    return seen


def spread(values):
    """The median, and the lowest and highest value behind it."""
    middle, low, high = statistics.median(values), min(values), max(values)
    return f"{middle:7.1f}   ({low:g} to {high:g}, {len(values)} runs)"


def main(run=run, description=__doc__.splitlines()[0], runs=None):
    p = argparse.ArgumentParser(description=description)
    p.add_argument("--app", required=True, help="built desktop binary")
    p.add_argument("--engine", default="podman")
    p.add_argument("--image", required=True, help="harness sshd image")
    p.add_argument(
        "--gpu", action="store_true", help="draw with the graphics chip, on a hidden sway screen"
    )
    p.add_argument(
        "--weak",
        action="store_true",
        help="as on a slow computer: one core at 45%% for the app, its display and this script",
    )
    p.add_argument("--screen", default="1920x1080", help="size without --gpu, such as 1024x768")
    p.add_argument("--artifacts", help="where logs and failure screenshots go")
    p.add_argument(
        "--until",
        choices=[step.__name__ for step in Journeys.ORDER],
        metavar="JOURNEY",
        help="stop after this journey (each needs the ones before it)",
    )
    if runs:
        p.add_argument("--runs", type=int, default=runs, help=f"how often to measure ({runs})")
        p.add_argument("--limit", type=float, help="switches.py: fail above so many ms, leaks.py: MB")
    args = p.parse_args()
    if runs and args.runs < 1:
        p.error("--runs must be at least 1")
    if args.weak and "ACORN_WEAK" not in os.environ:
        # A short period, or the app would run at full speed and then stand still for 55 ms.
        limit = ["-p", "CPUQuota=45%", "-p", "CPUQuotaPeriodSec=5ms"]
        os.environ["ACORN_WEAK"] = "1"
        weak = ["systemd-run", "--user", "--scope", "--quiet", *limit, "taskset", "-c", "0"]
        os.execvp(weak[0], [*weak, sys.executable, *sys.argv])
    for tool in ("sway" if args.gpu else "Xvfb", "WebKitWebDriver", args.engine):
        if not shutil.which(tool):
            sys.exit(f"e2e: {tool} is required on the host")
    args.app = os.path.abspath(args.app)
    args.artifacts = args.artifacts or tempfile.mkdtemp(prefix="acorn-e2e-out-")
    os.makedirs(args.artifacts, exist_ok=True)
    work, cleanup = tempfile.mkdtemp(prefix="acorn-e2e-"), []
    # Stopped from outside, such as by `timeout`: clean up as after Ctrl+C.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    try:
        code = run(args, work, cleanup)
    finally:
        for fn in reversed(cleanup):
            fn()
        shutil.rmtree(work, ignore_errors=True)
    sys.exit(code)


if __name__ == "__main__":
    main()
