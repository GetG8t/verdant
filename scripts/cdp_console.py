"""Collect console messages/exceptions from the Verdant WebView for N seconds
after reloading the current page. Usage: python scripts/cdp_console.py [seconds] [port]"""
import json
import sys
import time
import urllib.request

import websocket

seconds = float(sys.argv[1]) if len(sys.argv) > 1 else 4
port = int(sys.argv[2]) if len(sys.argv) > 2 else 9222
targets = json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=5))
page = [t for t in targets if t.get("type") == "page"][0]
ws = websocket.create_connection(page["webSocketDebuggerUrl"], timeout=10, suppress_origin=True)
ws.settimeout(0.5)
mid = 0
for method in ("Runtime.enable", "Log.enable", "Page.enable"):
    mid += 1
    ws.send(json.dumps({"id": mid, "method": method}))
mid += 1
ws.send(json.dumps({"id": mid, "method": "Page.reload", "params": {"ignoreCache": True}}))
end = time.time() + seconds
while time.time() < end:
    try:
        msg = json.loads(ws.recv())
    except Exception:
        continue
    method = msg.get("method")
    if method == "Runtime.consoleAPICalled":
        args = " ".join(str(a.get("value", a.get("description", ""))) for a in msg["params"].get("args", []))
        print(f"[console.{msg['params'].get('type')}] {args}")
    elif method == "Runtime.exceptionThrown":
        d = msg["params"].get("exceptionDetails", {})
        print(f"[exception] {d.get('text')} {d.get('exception', {}).get('description', '')}")
    elif method == "Log.entryAdded":
        e = msg["params"].get("entry", {})
        print(f"[log.{e.get('level')}] {e.get('text')}")
ws.close()
