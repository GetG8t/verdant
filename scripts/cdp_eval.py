"""Evaluate a JS expression inside the running Verdant WebView via CDP.

Usage: python scripts/cdp_eval.py "<expression>" [port]
Requires: pip install websocket-client, and the app started with
WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222
"""
import json
import sys
import time
import urllib.request

import websocket

port = 9222
if sys.argv[1] == "--file":
    with open(sys.argv[2], encoding="utf-8") as fh:
        expr = fh.read()
    if len(sys.argv) > 3:
        port = int(sys.argv[3])
else:
    expr = sys.argv[1]
    if len(sys.argv) > 2:
        port = int(sys.argv[2])
targets = json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=5))
pages = [t for t in targets if t.get("type") == "page"]
if not pages:
    raise SystemExit("no page target")
ws = websocket.create_connection(pages[0]["webSocketDebuggerUrl"], timeout=90, suppress_origin=True)
msg_id = 0


def call(method, params=None):
    global msg_id
    msg_id += 1
    ws.send(json.dumps({"id": msg_id, "method": method, "params": params or {}}))
    while True:
        data = json.loads(ws.recv())
        if data.get("id") == msg_id:
            return data


call("Runtime.enable")
call("Log.enable")
res = call(
    "Runtime.evaluate",
    {"expression": expr, "awaitPromise": True, "returnByValue": True, "userGesture": True},
)
if "exceptionDetails" in res.get("result", {}):
    print("EXCEPTION:", json.dumps(res["result"]["exceptionDetails"], ensure_ascii=False)[:1500])
    sys.exit(1)
value = res.get("result", {}).get("result", {}).get("value")
print(value if isinstance(value, str) else json.dumps(value, ensure_ascii=False, indent=2))
ws.close()
