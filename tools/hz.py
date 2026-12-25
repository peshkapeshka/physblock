#!/usr/bin/env python3
"""One-shot MCP call to `horizon-launcher mcp`: hz.py TOOL '{json args}'."""
import base64, json, os, subprocess, sys

tool = sys.argv[1]
args = json.loads(sys.argv[2]) if len(sys.argv) > 2 else {}
here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
def launcher():
    """HZ_LAUNCHER, иначе самый новый ~/.local/opt/horizon-launcher/<версия>, иначе из PATH."""
    if os.environ.get("HZ_LAUNCHER"):
        return os.environ["HZ_LAUNCHER"]
    opt = os.path.expanduser("~/.local/opt/horizon-launcher")
    try:
        vers = sorted((v for v in os.listdir(opt) if os.path.isfile(os.path.join(opt, v, "horizon-launcher"))),
                      key=lambda v: [int(x) if x.isdigit() else x for x in v.split(".")])
    except OSError:
        vers = []
    return os.path.join(opt, vers[-1], "horizon-launcher") if vers else "horizon-launcher"

p = subprocess.Popen([launcher(), "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)

def send(o):
    p.stdin.write(json.dumps(o) + "\n"); p.stdin.flush()

def recv(want):
    for line in p.stdout:
        try:
            o = json.loads(line)
        except Exception:
            continue
        if o.get("id") == want:
            return o

send({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "hz", "version": "1"}}})
recv(1)
send({"jsonrpc": "2.0", "method": "notifications/initialized"})
if tool == "list":
    send({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})
    r = recv(2)
    for t in r["result"]["tools"]:
        print(t["name"], "-", t.get("description", "")[:150].replace("\n", " "))
else:
    send({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": args}})
    r = recv(2)
    res = r.get("result") or r.get("error")
    n = 0
    for c in (res.get("content") or []) if isinstance(res, dict) else []:
        if c.get("type") == "image":
            path = os.path.join(here, "shot.png" if n == 0 else f"shot{n}.png")
            open(path, "wb").write(base64.b64decode(c["data"]))
            print("image:", path); n += 1
        elif c.get("type") == "text":
            print(c["text"])
    if not (isinstance(res, dict) and res.get("content")):
        print(json.dumps(res, ensure_ascii=False))
p.stdin.close(); p.terminate()
