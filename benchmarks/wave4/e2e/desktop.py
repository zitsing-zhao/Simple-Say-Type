"""Live only. Restrict hotkeys to our foreground EDIT and abort on physical input."""
import ctypes as c
from ctypes import wintypes as w
import threading
import time

import win32api
import win32con as wc
import win32gui as gui

from isolated import REAL_KEYS, Unsafe, qpc, refuse_other_apps
from run import EDIT

USER = c.windll.user32


class Guard:
    def __init__(self):
        self.abort = threading.Event()
        self.ready = threading.Event()
        self.next_check = 0
        self.thread = threading.Thread(target=self.monitor, daemon=True)
        self.thread.start()
        if not self.ready.wait(3):
            raise Unsafe("input guard unavailable")
        self.check()

    def monitor(self):
        callback = c.WINFUNCTYPE(c.c_ssize_t, c.c_int, w.WPARAM, w.LPARAM)
        USER.SetWindowsHookExW.argtypes = [c.c_int, callback, w.HINSTANCE, w.DWORD]
        USER.SetWindowsHookExW.restype = w.HHOOK
        USER.CallNextHookEx.argtypes = [w.HHOOK, c.c_int, w.WPARAM, w.LPARAM]
        USER.CallNextHookEx.restype = c.c_ssize_t
        USER.UnhookWindowsHookEx.argtypes = [w.HHOOK]

        def watch(index, injected):
            @callback
            def handle(code, wp, lp):
                if code >= 0 and not c.cast(lp, c.POINTER(w.DWORD))[index] & injected:
                    self.abort.set()
                return USER.CallNextHookEx(None, code, wp, lp)
            return handle

        hooks = [watch(2, 0x10), watch(3, 1)]
        handles = [USER.SetWindowsHookExW(i, cb, None, 0) for i, cb in enumerate(hooks, 13)]
        try:
            if not all(handles):
                return
            self.tid = win32api.GetCurrentThreadId()
            self.ready.set()
            gui.PumpMessages()
        finally:
            self.abort.set()
            for h in handles:
                if h:
                    USER.UnhookWindowsHookEx(h)

    def check(self, pid=None):
        gui.PumpWaitingMessages()
        if self.abort.is_set() or not self.thread.is_alive():
            raise Unsafe("physical input or guard lost")
        if pid is None or time.monotonic() >= self.next_check:
            refuse_other_apps(pid)
            self.next_check = time.monotonic() + .5

    def close(self):
        if self.thread.is_alive():
            win32api.PostThreadMessage(self.tid, wc.WM_QUIT, 0, 0)
            self.thread.join(2)


class Target:
    """Single-threaded parent and child. Capture QPC at synchronous EN_CHANGE delivery."""
    def __init__(self, password=False):
        self.arrivals = []
        self.armed = False
        self.menus = 0
        cls = gui.WNDCLASS()
        cls.hInstance = self.instance = win32api.GetModuleHandle(None)
        cls.lpszClassName = self.name = f"Wave4Edit{qpc()}"
        cls.lpfnWndProc = {wc.WM_COMMAND: self.command, wc.WM_SYSCOMMAND: self.system}
        gui.RegisterClass(cls)
        self.hwnd = gui.CreateWindow(self.name, "Wave 4 test target", wc.WS_OVERLAPPEDWINDOW,
                                     100, 100, 650, 260, 0, 0, self.instance, None)
        flags = wc.ES_PASSWORD if password else wc.ES_MULTILINE | wc.ES_AUTOVSCROLL
        self.edit = gui.CreateWindow("EDIT", "", wc.WS_CHILD | wc.WS_VISIBLE | flags,
                                     0, 0, 620, 200, self.hwnd, 1, self.instance, None)

    def command(self, hwnd, msg, wp, lp):
        if self.armed and wp >> 16 == wc.EN_CHANGE and lp == self.edit:
            self.arrivals.append(qpc())
        return 0

    def system(self, hwnd, msg, wp, lp):
        # An Alt tap or Alt+Space that got through. The menu itself would block this thread.
        if wp & 0xFFF0 == wc.SC_KEYMENU:
            self.menus += 1
            return 0
        return gui.DefWindowProc(hwnd, msg, wp, lp)

    def focus(self, selection=False):
        gui.ShowWindow(self.hwnd, wc.SW_SHOW)
        # Windows lets the process that sent the last input take the foreground. 0xE8 is an unassigned
        # key code that no program reacts to.
        win32api.keybd_event(0xE8, 0, wc.KEYEVENTF_KEYUP, 0)
        USER.SetForegroundWindow(self.hwnd)
        gui.SetFocus(self.edit)
        if selection:
            gui.SetWindowText(self.edit, "hello world again")
            self.select(6, 11)
        gui.PumpWaitingMessages()
        self.require_focus()
        self.armed = True

    def select(self, a, b):
        gui.SendMessage(self.edit, wc.EM_SETSEL, a, b)

    def require_focus(self):
        if gui.GetForegroundWindow() != self.hwnd or gui.GetFocus() != self.edit:
            raise Unsafe("target lost focus")

    def read(self):
        return gui.GetWindowText(self.edit) if self.hwnd else ""

    def close(self):
        if self.hwnd:
            self.armed = False
            if gui.IsWindow(self.hwnd):
                gui.DestroyWindow(self.hwnd)
            gui.UnregisterClass(self.name, self.instance)
            self.hwnd = None


class Hotkey:
    def __init__(self, app, case):
        self.app = app
        if case in REAL_KEYS:
            alt, space = (0xA5, 0x38, wc.KEYEVENTF_EXTENDEDKEY), (0x20, 0x39, 0)
            self.keys = [alt, space]
            # Both orders of letting go are natural.
            self.ups = [space, alt] if case == "edit-keys" else [alt, space]
        else:
            vk = 0x7d if case in EDIT else 0x7c
            self.keys = self.ups = [(vk, win32api.MapVirtualKey(vk, 0) or (0x64 + vk - 0x7c), 0)]
        self.held = False

    def send(self, target, down):
        self.app.wait(0)
        target.require_focus()
        if self.held == down:
            raise Unsafe("unbalanced test hotkey")
        self.held = True
        stamp = qpc()
        for i, (vk, scan, flags) in enumerate(self.keys if down else self.ups):
            if i:
                self.app.wait(.06)
                stamp = qpc() if down else stamp
            win32api.keybd_event(vk, scan, flags | (0 if down else wc.KEYEVENTF_KEYUP), 0)
        self.held = down
        return stamp

    def release(self):
        if self.held:
            for vk, scan, flags in self.ups:
                win32api.keybd_event(vk, scan, flags | wc.KEYEVENTF_KEYUP, 0)
            self.held = False
