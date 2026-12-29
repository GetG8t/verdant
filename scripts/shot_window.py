"""Capture a visible top-level window by title substring.

Usage: python scripts/shot_window.py --title "Minecraft" --out shot.png
Prints the matched window title, PID, bounds and whether the window was
actually the foreground window when captured, as JSON.
"""
import argparse
import ctypes
import ctypes.wintypes as wt
import json
import sys
import time

from PIL import ImageGrab

user32 = ctypes.WinDLL("user32", use_last_error=True)
user32.EnumWindows.argtypes = [ctypes.c_void_p, wt.LPARAM]
user32.EnumWindows.restype = wt.BOOL
user32.IsWindowVisible.argtypes = [wt.HWND]
user32.IsWindowVisible.restype = wt.BOOL
user32.GetWindowTextLengthW.argtypes = [wt.HWND]
user32.GetWindowTextLengthW.restype = ctypes.c_int
user32.GetWindowTextW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
user32.GetWindowTextW.restype = ctypes.c_int
user32.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
user32.GetWindowThreadProcessId.restype = wt.DWORD
user32.GetWindowRect.argtypes = [wt.HWND, ctypes.POINTER(wt.RECT)]
user32.GetWindowRect.restype = wt.BOOL
user32.GetForegroundWindow.restype = wt.HWND
user32.ShowWindow.argtypes = [wt.HWND, ctypes.c_int]
user32.ShowWindow.restype = wt.BOOL
user32.BringWindowToTop.argtypes = [wt.HWND]
user32.SetForegroundWindow.argtypes = [wt.HWND]
user32.SetForegroundWindow.restype = wt.BOOL
user32.AttachThreadInput.argtypes = [wt.DWORD, wt.DWORD, wt.BOOL]
user32.SetWindowPos.argtypes = [wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_uint]
user32.SetWindowPos.restype = wt.BOOL
user32.keybd_event.argtypes = [wt.BYTE, wt.BYTE, wt.DWORD, ctypes.c_void_p]
user32.GetWindowLongW.argtypes = [wt.HWND, ctypes.c_int]
user32.GetWindowLongW.restype = wt.LONG
user32.SetWindowLongW.argtypes = [wt.HWND, ctypes.c_int, wt.LONG]
user32.SetWindowLongW.restype = wt.LONG
kernel32 = ctypes.WinDLL("kernel32")
kernel32.GetCurrentThreadId.restype = wt.DWORD

HWND_TOPMOST = wt.HWND(-1)
HWND_NOTOPMOST = wt.HWND(-2)
SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW = 0x0002, 0x0001, 0x0040
GWL_EXSTYLE = -20
WS_EX_TOPMOST = 0x00000008
VK_MENU = 0x12
KEYEVENTF_KEYUP = 0x0002

try:
    user32.SetProcessDPIAware()
except Exception:
    pass


def windows():
    found = []

    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def callback(hwnd, _lparam):
        if user32.IsWindowVisible(hwnd):
            length = user32.GetWindowTextLengthW(hwnd)
            if length:
                buf = ctypes.create_unicode_buffer(length + 1)
                user32.GetWindowTextW(hwnd, buf, length + 1)
                pid = wt.DWORD()
                user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
                found.append((hwnd, buf.value, pid.value))
        return True

    user32.EnumWindows(callback, 0)
    return found


def bring_to_front(hwnd):
    """Best-effort activation that works even when Python is in the background."""
    user32.ShowWindow(hwnd, 9)  # SW_RESTORE
    # A synthetic ALT tap bypasses the foreground lock.
    user32.keybd_event(VK_MENU, 0, 0, None)
    user32.keybd_event(VK_MENU, 0, KEYEVENTF_KEYUP, None)
    fg = user32.GetForegroundWindow()
    fg_thread = user32.GetWindowThreadProcessId(fg, None)
    cur_thread = kernel32.GetCurrentThreadId()
    user32.AttachThreadInput(cur_thread, fg_thread, True)
    user32.BringWindowToTop(hwnd)
    user32.SetForegroundWindow(hwnd)
    user32.AttachThreadInput(cur_thread, fg_thread, False)
    user32.SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW)
    time.sleep(0.5)
    if user32.GetForegroundWindow() != hwnd:
        # Minimize/restore cycle usually moves the window to the top of z-order.
        user32.ShowWindow(hwnd, 6)  # SW_MINIMIZE
        time.sleep(0.2)
        user32.ShowWindow(hwnd, 9)
        user32.keybd_event(VK_MENU, 0, 0, None)
        user32.keybd_event(VK_MENU, 0, KEYEVENTF_KEYUP, None)
        user32.SetForegroundWindow(hwnd)
        user32.SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW)
        time.sleep(0.5)
    return user32.GetForegroundWindow() == hwnd


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--title", default="")
    parser.add_argument("--pid", type=int, default=0)
    parser.add_argument("--out", required=True)
    parser.add_argument("--wait-ms", type=int, default=600)
    args = parser.parse_args()
    matches = [
        w
        for w in windows()
        if (args.title and args.title.lower() in w[1].lower())
        or (args.pid and w[2] == args.pid)
    ]
    if not matches:
        print(json.dumps({"error": "no matching window"}))
        return 1
    hwnd, title, pid = matches[0]
    foreground = bring_to_front(hwnd)
    time.sleep(max(0, args.wait_ms) / 1000.0)
    # Some compositors need the window fully repainted after activation.
    user32.RedrawWindow(hwnd, None, None, 0x0001 | 0x0080 | 0x0100 | 0x0400)
    time.sleep(0.3)
    rect = wt.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    bbox = (rect.left, rect.top, rect.right, rect.bottom)
    img = ImageGrab.grab(bbox=bbox, all_screens=True)
    img.save(args.out)
    foreground_now = user32.GetForegroundWindow() == hwnd
    topmost = bool(user32.GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST)
    print(
        json.dumps(
            {
                "title": title,
                "pid": pid,
                "hwnd": hwnd,
                "bbox": bbox,
                "size": img.size,
                "foreground": foreground_now,
                "topmost": topmost,
                "out": args.out,
            },
            ensure_ascii=False,
        )
    )
    return 0 if (foreground_now or topmost) else 3


if __name__ == "__main__":
    sys.exit(main())
