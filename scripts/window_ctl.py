"""Find/close visible top-level windows by title substring.

Usage:
  python scripts/window_ctl.py find --title Minecraft
  python scripts/window_ctl.py close --title Minecraft [--wait 30]
`close` sends WM_CLOSE (the same request as clicking the title-bar X) and
optionally waits until no matching window remains.
"""
import argparse
import ctypes
import ctypes.wintypes as wt
import json
import sys
import time

user32 = ctypes.windll.user32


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
                found.append({"hwnd": hwnd, "title": buf.value, "pid": pid.value})
        return True

    user32.EnumWindows(callback, 0)
    return found


def matching(title):
    return [w for w in windows() if title.lower() in w["title"].lower()]


def _kill_tree(pid):
    """Force-stop a process tree (used only by `close --force` after a hang)."""
    try:
        import subprocess

        subprocess.run(
            ["taskkill", "/PID", str(pid), "/T", "/F"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=15,
        )
    except Exception:
        pass


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["find", "close", "click"])
    parser.add_argument("--title", required=True)
    parser.add_argument("--wait", type=float, default=0)
    parser.add_argument("--x", type=int, default=0, help="client x for click")
    parser.add_argument("--y", type=int, default=0, help="client y for click")
    parser.add_argument(
        "--force",
        action="store_true",
        help="close: if WM_CLOSE does not finish within --wait, kill the process tree",
    )
    args = parser.parse_args()
    found = sorted(matching(args.title), key=lambda w: w["pid"])
    if args.action == "find":
        print(json.dumps({"windows": found}, ensure_ascii=False))
        return 0 if found else 1
    if not found:
        print(json.dumps({"error": "no matching window", "title": args.title}))
        return 1
    # Prefer the newest/last window in z-order if several match: EnumWindows
    # reports top-level windows in top-to-bottom z-order, keep that for click.
    if args.action == "click":
        w = found[0]
        lparam = ((args.y & 0xFFFF) << 16) | (args.x & 0xFFFF)
        user32.PostMessageW(w["hwnd"], 0x0200, 0, lparam)  # WM_MOUSEMOVE
        time.sleep(0.1)
        user32.PostMessageW(w["hwnd"], 0x0201, 1, lparam)  # WM_LBUTTONDOWN
        time.sleep(0.08)
        user32.PostMessageW(w["hwnd"], 0x0202, 0, lparam)  # WM_LBUTTONUP
        print(json.dumps({"clicked": w, "x": args.x, "y": args.y}, ensure_ascii=False))
        return 0
    for w in found:
        user32.PostMessageW(w["hwnd"], 0x0010, 0, 0)  # WM_CLOSE
    print(json.dumps({"closed": found}, ensure_ascii=False))
    deadline = time.time() + args.wait
    while args.wait and time.time() < deadline:
        time.sleep(0.5)
        if not matching(args.title):
            break
    remaining = matching(args.title)
    if remaining:
        if not args.force:
            print(json.dumps({"remaining": remaining}, ensure_ascii=False))
            return 2
        forced = []
        for w in remaining:
            _kill_tree(w["pid"])
            forced.append({"pid": w["pid"], "title": w["title"]})
        print(json.dumps({"remaining": remaining, "force_killed": forced}, ensure_ascii=False))
        return 3
    return 0


if __name__ == "__main__":
    sys.exit(main())
