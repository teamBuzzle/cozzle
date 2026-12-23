#!/usr/bin/env python3
"""What a click at a point of cozzle's X window goes to: `[width, height]` of the web page there, or `app` for
cozzle's own drawing. It moves the pointer there. For scripts/check-popup.sh on Linux.

  scripts/x-page-at.py <window id> <x> <y>

Each page lies in a child window of cozzle's window, and cozzle cuts its cards and menus out of the shape of those.
So the X server itself knows what is on top.
"""

import ctypes
import sys
from ctypes import POINTER, byref, c_char_p, c_int, c_uint, c_ulong, c_void_p

x11 = ctypes.CDLL("libX11.so.6")
x11.XOpenDisplay.argtypes, x11.XOpenDisplay.restype = [c_char_p], c_void_p
x11.XWarpPointer.argtypes = [c_void_p, c_ulong, c_ulong, c_int, c_int, c_uint, c_uint, c_int, c_int]
x11.XSync.argtypes = [c_void_p, c_int]
x11.XQueryPointer.argtypes = [c_void_p, c_ulong] + [POINTER(c_ulong)] * 2 + [POINTER(c_int)] * 4 + [POINTER(c_uint)]
x11.XGetGeometry.argtypes = [c_void_p, c_ulong, POINTER(c_ulong)] + [POINTER(c_int)] * 2 + [POINTER(c_uint)] * 4

window, x, y = (int(arg) for arg in sys.argv[1:4])
display = x11.XOpenDisplay(None)
if not display:
    sys.exit("x-page-at: no X display")
x11.XWarpPointer(display, 0, window, 0, 0, 0, 0, x, y)
x11.XSync(display, 0)

root, page = c_ulong(), c_ulong()
at = [c_int() for _ in range(4)]
if not x11.XQueryPointer(display, window, byref(root), byref(page), *map(byref, at), byref(c_uint())):
    sys.exit("x-page-at: the pointer is on another screen")
if page.value:
    width, height = c_uint(), c_uint()
    place = [c_int(), c_int()]
    rest = [c_uint(), c_uint()]
    x11.XGetGeometry(display, page, byref(root), *map(byref, place), byref(width), byref(height), *map(byref, rest))
    print([width.value, height.value])
else:
    print("app")
