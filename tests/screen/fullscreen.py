import sys

import gi
gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk

GLib.set_prgname("movie")
app = Gtk.Application()
def activate(app):
    window = Gtk.ApplicationWindow(application=app, title="Movie")
    window.set_child(Gtk.Label(label="a fullscreen app"))
    if "window" not in sys.argv:
        window.fullscreen()
    window.present()
app.connect("activate", activate)
app.run()
