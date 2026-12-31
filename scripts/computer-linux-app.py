#!/usr/bin/env python3
"""A small app for the tests of computer use on Linux (src/computer/linux_desktop_tests.rs).

It writes one line on standard output for each thing that happens to it.
  --over X Y     shows a window without a frame around that point, above the others
  --lock-screen  answers on the session bus as a lock screen, locked while the file in COZZLE_TEST_LOCK is there
"""

import os
import subprocess
import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gio, GLib, Gtk  # noqa: E402


def say(text):
    print(text, flush=True)


def lock_screen():
    interface = Gio.DBusNodeInfo.new_for_xml(
        "<node><interface name='org.freedesktop.ScreenSaver'>"
        "<method name='GetActive'><arg type='b' direction='out'/></method></interface></node>"
    ).interfaces[0]
    lock = os.environ["COZZLE_TEST_LOCK"]

    def called(_bus, _sender, _path, _interface, _method, _args, call):
        call.return_value(GLib.Variant("(b)", (os.path.exists(lock),)))

    def acquired(bus, _name):
        bus.register_object("/org/freedesktop/ScreenSaver", interface, called, None, None)

    Gio.bus_own_name(Gio.BusType.SESSION, "org.freedesktop.ScreenSaver", 0, acquired, lambda *_: say("ready"), None)
    GLib.MainLoop().run()


def over(x, y):
    window = Gtk.Window(type=Gtk.WindowType.POPUP)
    window.set_default_size(120, 60)
    window.move(x - 60, y - 30)
    window.show_all()
    Gtk.main()


def pressed(_button):
    say("pressed without an event" if Gtk.get_current_event() is None else "pressed with an event")


def dialog(_button, parent):
    window = Gtk.Dialog(title="A question", transient_for=parent, modal=True)
    window.add_button("Fine", 1)
    window.connect("response", lambda w, _: (say("dialog closed"), w.destroy()))
    window.show_all()


def shell(_button):
    subprocess.Popen(["/bin/sh"], stdin=subprocess.PIPE)


def named(widget, name):
    widget.get_accessible().set_name(name)
    return widget


def menu(name, entries):
    top = Gtk.MenuItem(label=name)
    inside = Gtk.Menu()
    for entry in entries:
        if isinstance(entry, tuple):
            inside.append(menu(*entry))
        else:
            item = Gtk.MenuItem(label=entry)
            item.connect("activate", lambda _, entry=entry: say(f"menu: {entry}"))
            inside.append(item)
    top.set_submenu(inside)
    return top


def main():
    GLib.set_prgname("cozzle-test-app")
    GLib.set_application_name("cozzle-test-app")
    window = Gtk.Window(title="cozzle test app")
    bar = Gtk.MenuBar()
    bar.append(menu("File", ["Open", ("Recent", ["One"]), "Delete"]))
    bar.append(menu("View", ["Zoom In"]))
    first = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)

    def button(label, act):
        out = Gtk.Button(label=label)
        out.connect("clicked", act)
        return out

    title = named(Gtk.Entry(text="first"), "Title")
    title.connect("changed", lambda entry: say(f"title: {entry.get_text()}"))
    wrap = Gtk.CheckButton(label="Wrap")
    wrap.connect("toggled", lambda box: say(f"wrap: {box.get_active()}"))
    secret = named(Gtk.Entry(visibility=False, text="not-for-agents"), "Code word")
    # A field without the role of a password field that shows signs all the same.
    pin = named(Gtk.Entry(text="●●●●"), "Pin")
    closed = button("Off limits", pressed)
    closed.set_sensitive(False)
    for widget in (
        button("Press me", pressed),
        title,
        wrap,
        secret,
        pin,
        closed,
        button("Open a dialog", lambda b: dialog(b, window)),
        button("Start a shell", shell),
    ):
        first.add(widget)
    book = Gtk.Notebook()
    book.append_page(first, Gtk.Label(label="First page"))
    book.append_page(Gtk.Label(label="On the second page"), Gtk.Label(label="Second page"))
    book.connect("switch-page", lambda _book, _page, number: say(f"page: {number}"))
    rows = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    rows.add(bar)
    rows.add(book)
    window.add(rows)
    window.set_default_size(420, 420)
    window.connect("destroy", Gtk.main_quit)
    window.show_all()
    Gtk.main()


if sys.argv[1:2] == ["--over"]:
    over(int(sys.argv[2]), int(sys.argv[3]))
elif sys.argv[1:2] == ["--lock-screen"]:
    lock_screen()
else:
    main()
