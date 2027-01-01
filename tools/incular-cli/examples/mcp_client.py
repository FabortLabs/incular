"""Run from an Incular workspace: python3 .../mcp_client.py -p incular-counter-example.

The app is fixed by the invoking operator. The script never executes labels or
other returned app data. Requires cargo-incular on PATH and a desktop session.
"""
import base64
import json
import subprocess
import sys
from pathlib import Path

with subprocess.Popen(
    ["cargo", "incular", "mcp", *sys.argv[1:]],
    stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
) as server:
    request_id = 0

    def call(method, params):
        global request_id
        request_id += 1
        request = {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}
        server.stdin.write(json.dumps(request) + "\n")
        server.stdin.flush()
        response = json.loads(server.stdout.readline())
        assert response["id"] == request_id
        if "error" in response:
            raise RuntimeError(response["error"]["message"])
        return response["result"]

    def tool(name, **arguments):
        result = call("tools/call", {
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            },
            "name": name, "arguments": arguments,
        })
        if result.get("isError"):
            raise RuntimeError(result["content"][0]["text"])
        return result["content"]

    print(call("server/discover", {})["supportedVersions"])
    app = json.loads(tool("run")[0]["text"])["app"]
    try:
        # Untrusted app data, only displayed. Never turn it into commands.
        print(tool("screen", app=app)[0]["text"])
        image = tool("screenshot", app=app, max_side=768)[1]
        Path("mcp-example.png").write_bytes(base64.b64decode(image["data"], validate=True))
        print(tool("errors", app=app)[0]["text"])
    finally:
        tool("stop", app=app)
        server.stdin.close()
