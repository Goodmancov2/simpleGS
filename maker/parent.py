"""Listening to the program that started this one, through standard input."""
import os
import threading
import time


def listen(ended, said=None):
    """Calls said(line) for every line it writes, and ended() when it closes the pipe, so also when it ends in any way."""
    def read():
        if os.name != "nt":
            return os.read(0, 65536)
        # Waiting in a read would lock standard input, and with it every library that looks at it while it loads
        import ctypes
        import msvcrt
        peek, there = ctypes.windll.kernel32.PeekNamedPipe, ctypes.c_ulong()
        while peek(ctypes.c_void_p(msvcrt.get_osfhandle(0)), None, 0, None, ctypes.byref(there), None):
            if there.value:
                return os.read(0, there.value)
            time.sleep(0.2)
        return b""

    def go():
        rest = b""
        while got := read():
            *lines, rest = (rest + got).split(b"\n")
            for line in lines if said else []:
                said(line.decode("utf-8", "replace"))
        ended()
    threading.Thread(target=go, daemon=True).start()
