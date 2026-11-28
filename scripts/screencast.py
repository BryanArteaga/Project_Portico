#!/usr/bin/env python3
"""Mantiene vivo un ScreenCast de niri para un output y publica el id del nodo.

niri模式下 `Start()` sólo arranca las corrientes ya creadas, así que primero
se llama a `RecordMonitor` y después a `Start`. La conexión D-Bus debe
permanecer abierta: si el cliente muere, niri cierra la corriente.

Uso: python3 scripts/screencast.py HDMI-A-1
"""

import sys

import dbus
import dbus.mainloop.glib
from gi.repository import GLib


def main() -> int:
    if len(sys.argv) != 2:
        print("uso: screencast.py <output>", file=sys.stderr)
        return 2

    dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    root = bus.get_object(
        "org.gnome.Mutter.ScreenCast", "/org/gnome/Mutter/ScreenCast"
    )
    screencast = dbus.Interface(root, "org.gnome.Mutter.ScreenCast")

    session_path = screencast.CreateSession(dbus.Dictionary({}))
    session = dbus.Interface(
        bus.get_object("org.gnome.Mutter.ScreenCast", session_path),
        "org.gnome.Mutter.ScreenCast.Session",
    )

    def on_node(node_id):
        print("node=%d" % int(node_id), flush=True)

    bus.add_signal_receiver(
        on_node,
        signal_name="PipeWireStreamAdded",
        dbus_interface="org.gnome.Mutter.ScreenCast.Stream",
    )

    stream_path = session.RecordMonitor(sys.argv[1], dbus.Dictionary({}))
    print("stream=%s" % str(stream_path), flush=True)
    session.Start()

    GLib.MainLoop().run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
