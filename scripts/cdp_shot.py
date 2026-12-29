"""Capture a PNG screenshot of the running Verdant WebView via CDP.
Usage: python scripts/cdp_shot.py out.png [port]
"""
import base64
import json
import sys
import urllib.request

import websocket

out = sys.argv[1]
port = int(sys.argv[2]) if len(sys.argv) > 2 else 9222
targets = json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=5))
page = [t for t in targets if t.get("type") == "page"][0]
ws = websocket.create_connection(page["webSocketDebuggerUrl"], timeout=30, suppress_origin=True)
ws.send(json.dumps({"id": 1, "method": "Page.captureScreenshot", "params": {"format": "png", "captureBeyondViewport": False}}))
while True:
    data = json.loads(ws.recv())
    if data.get("id") == 1:
        png = base64.b64decode(data["result"]["data"])
        with open(out, "wb") as f:
            f.write(png)
        print(f"saved {out} ({len(png)} bytes)")
        break
ws.close()
