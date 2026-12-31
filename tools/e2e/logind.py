"""A stand-in for systemd-logind on a private system bus. Each line on stdin is an announcement:
`lock` (this user's screen), `lock-other` (somebody else's) or `sleep`."""

import os
import sys

from gi.repository import Gio, GLib

NAME, ROOT = "org.freedesktop.login1", "/org/freedesktop/login1"
SESSIONS = {"lock": (f"{ROOT}/session/_31", os.getuid()), "lock-other": (f"{ROOT}/session/_32", 4242)}
PROPERTIES = "org.freedesktop.DBus.Properties"
XML = f"""<node><interface name="{PROPERTIES}"><method name="Get">
<arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/>
</method></interface></node>"""

bus = Gio.DBusConnection.new_for_address_sync(
    sys.argv[1],
    Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
)
owners = dict(SESSIONS.values())


def get(_bus, _sender, path, _interface, _method, _args, call):
    user = GLib.Variant("(uo)", (owners[path], f"{ROOT}/user/_{owners[path]}"))
    call.return_value(GLib.Variant("(v)", (user,)))


for path in owners:
    info = Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0]
    bus.register_object(path, info, get, None, None)


def announce(source, _condition):
    word = source.readline().strip()
    if word == "sleep":
        value = GLib.Variant("(b)", (True,))
        bus.emit_signal(None, ROOT, f"{NAME}.Manager", "PrepareForSleep", value)
    elif word in SESSIONS:
        changed = {"LockedHint": GLib.Variant("b", True)}
        value = GLib.Variant("(sa{sv}as)", (f"{NAME}.Session", changed, []))
        bus.emit_signal(None, SESSIONS[word][0], PROPERTIES, "PropertiesChanged", value)
    return bool(word)


GLib.io_add_watch(sys.stdin, GLib.PRIORITY_DEFAULT, GLib.IOCondition.IN, announce)
Gio.bus_own_name_on_connection(
    bus, NAME, Gio.BusNameOwnerFlags.NONE, lambda *_: print("ready", flush=True), None
)
GLib.MainLoop().run()
