#!/usr/bin/env python3
"""One tools/call to the server mcp_server.sh started, printing the text it returns.

    mcp_call.py TOOL '{"json": "arguments"}'
    mcp_call.py --raw METHOD '{"params"}'

Images are written beside the state as img<N>.png and their path printed. Set
ZXRS_MCP_DIR if the server was started with a state directory of its own.
From Python, import call() and use it directly: it is far quicker than a process
a call when a script makes thousands of them.
"""
import json
import os
import sys
import time
import base64

DIR = os.environ.get("ZXRS_MCP_DIR", os.path.join(os.environ.get("TMPDIR", "/tmp"), "zxrs-mcp"))


class NoServer(RuntimeError):
    """No server is reading the fifo in DIR."""


def server_alive():
    """The pid in DIR/server.pid, if that process is running, else None."""
    try:
        pid = int(open(os.path.join(DIR, "server.pid")).read())
        os.kill(pid, 0)
        return pid
    except (OSError, ValueError):
        return None


def call(tool, args=None, method=None, timeout=600):
    # Without a server reading the fifo, opening it to write blocks for ever,
    # which no timeout covers: a build once sat for two and a half hours on a
    # server that had been stopped. So the server is looked for first, and
    # the fifo opened without blocking, which fails at once with no reader.
    if server_alive() is None:
        raise NoServer(f"no MCP server is running in {DIR}: start one with "
                       f"mcp_server.sh start {DIR}")
    idf = os.path.join(DIR, "id")
    n = int(open(idf).read()) + 1 if os.path.exists(idf) else 1
    open(idf, "w").write(str(n))
    msg = {"jsonrpc": "2.0", "id": n}
    if method:
        msg["method"], msg["params"] = method, args or {}
    else:
        msg["method"] = "tools/call"
        msg["params"] = {"name": tool, "arguments": args or {}}
    log = os.path.join(DIR, "out.log")
    # Read on from where the log stood: rereading it whole every call makes a
    # long session slower and slower.
    start = os.path.getsize(log)
    try:
        fd = os.open(os.path.join(DIR, "in.fifo"), os.O_WRONLY | os.O_NONBLOCK)
    except OSError as e:
        raise NoServer(f"nothing is reading {DIR}/in.fifo ({e.strerror}): the server "
                       f"has gone; start one with mcp_server.sh start {DIR}") from e
    with os.fdopen(fd, "w") as f:
        os.set_blocking(fd, True)
        f.write(json.dumps(msg) + "\n")
    began = time.time()
    with open(log) as f:
        f.seek(start)
        pending = ""
        while time.time() - began < timeout:
            chunk = f.read()
            if not chunk:
                time.sleep(0.02)
                continue
            pending += chunk
            *whole, pending = pending.split("\n")
            for line in whole:
                try:
                    reply = json.loads(line)
                except ValueError:
                    continue
                if reply.get("id") != n:
                    continue
                if "error" in reply:
                    return "ERROR " + json.dumps(reply["error"])
                result = reply["result"]
                if "content" not in result:
                    return json.dumps(result)
                out = []
                for item in result["content"]:
                    if item.get("type") == "text":
                        out.append(item["text"])
                    elif item.get("type") == "image":
                        path = os.path.join(DIR, f"img{n}.png")
                        open(path, "wb").write(base64.b64decode(item["data"]))
                        out.append(f"[image] {path}")
                if result.get("isError"):
                    out.append("(isError)")
                return "\n".join(out)
    if server_alive() is None:
        raise NoServer(f"the MCP server in {DIR} stopped before it answered")
    return "TIMEOUT"


if __name__ == "__main__":
    if sys.argv[1] == "--raw":
        print(call(None, json.loads(sys.argv[3]) if len(sys.argv) > 3 else {}, method=sys.argv[2]))
    else:
        print(call(sys.argv[1], json.loads(sys.argv[2]) if len(sys.argv) > 2 else {}))
