"""Watches an X display for a new top-level window and for its first painted
content, through libX11.

A window counts when a mapped child of the root is at least 200 x 100. It
counts as painted when a sample of its pixels holds more than a few colours.
"""

import ctypes
import ctypes.util
import time

x11 = ctypes.CDLL(ctypes.util.find_library("X11") or "libX11.so.6")

Window = ctypes.c_ulong


class Attributes(ctypes.Structure):
    _fields_ = [("x", ctypes.c_int), ("y", ctypes.c_int), ("width", ctypes.c_int),
                ("height", ctypes.c_int), ("border_width", ctypes.c_int), ("depth", ctypes.c_int),
                ("visual", ctypes.c_void_p), ("root", Window), ("class_", ctypes.c_int),
                ("bit_gravity", ctypes.c_int), ("win_gravity", ctypes.c_int),
                ("backing_store", ctypes.c_int), ("backing_planes", ctypes.c_ulong),
                ("backing_pixel", ctypes.c_ulong), ("save_under", ctypes.c_int),
                ("colormap", ctypes.c_ulong), ("map_installed", ctypes.c_int),
                ("map_state", ctypes.c_int), ("all_event_masks", ctypes.c_long),
                ("your_event_mask", ctypes.c_long), ("do_not_propagate_mask", ctypes.c_long),
                ("override_redirect", ctypes.c_int), ("screen", ctypes.c_void_p)]


x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XDefaultRootWindow.restype = Window
x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
x11.XQueryTree.argtypes = [ctypes.c_void_p, Window, ctypes.POINTER(Window), ctypes.POINTER(Window),
                           ctypes.POINTER(ctypes.POINTER(Window)), ctypes.POINTER(ctypes.c_uint)]
x11.XGetWindowAttributes.argtypes = [ctypes.c_void_p, Window, ctypes.POINTER(Attributes)]
x11.XGetImage.restype = ctypes.c_void_p
x11.XGetImage.argtypes = [ctypes.c_void_p, Window, ctypes.c_int, ctypes.c_int, ctypes.c_uint,
                          ctypes.c_uint, ctypes.c_ulong, ctypes.c_int]
x11.XGetPixel.restype = ctypes.c_ulong
x11.XGetPixel.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
x11.XDestroyImage.argtypes = [ctypes.c_void_p]
x11.XFree.argtypes = [ctypes.c_void_p]

# Windows may vanish between the query and the request; that is not an error.
HANDLER = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(lambda *_: 0)
x11.XSetErrorHandler(HANDLER)


class Screen:
    def __init__(self, name):
        self.display = x11.XOpenDisplay(name.encode())
        if not self.display:
            raise RuntimeError(f"cannot open display {name}")
        self.root = x11.XDefaultRootWindow(self.display)

    def windows(self):
        root, parent = Window(), Window()
        children = ctypes.POINTER(Window)()
        count = ctypes.c_uint()
        x11.XQueryTree(self.display, self.root, ctypes.byref(root), ctypes.byref(parent),
                       ctypes.byref(children), ctypes.byref(count))
        found = {}
        for index in range(count.value):
            attributes = Attributes()
            window = children[index]
            if (x11.XGetWindowAttributes(self.display, window, ctypes.byref(attributes))
                    and attributes.map_state == 2
                    and attributes.width >= 200 and attributes.height >= 100):
                found[window] = (attributes.width, attributes.height)
        if count.value:
            x11.XFree(children)
        return found

    def painted(self, window, size):
        width, height = size
        image = x11.XGetImage(self.display, window, 0, 0, width, height, 0xFFFFFFFF, 2)
        if not image:
            return False
        colours = {x11.XGetPixel(image, x, y)
                   for x in range(0, width, max(1, width // 40))
                   for y in range(0, height, max(1, height // 40))}
        x11.XDestroyImage(image)
        return len(colours) > 3

    def wait_for_window(self, known, started, timeout=60):
        """(milliseconds to mapped, milliseconds to painted, size)."""
        mapped = None
        while time.monotonic() - started < timeout:
            new = {w: s for w, s in self.windows().items() if w not in known}
            now = (time.monotonic() - started) * 1000
            if new:
                mapped = mapped or now
                for window, size in new.items():
                    if self.painted(window, size):
                        return mapped, (time.monotonic() - started) * 1000, size
            time.sleep(0.002)
        return mapped, None, None
