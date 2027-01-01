"""Renders a finished model with ClAI, whatever program has built it."""

import base64
import json
import subprocess


def render(clai, directory, target):
    """Writes an image of result.glb. Returns an error message or None."""
    process = subprocess.Popen(
        [str(clai), "mcp", "--dir", str(directory)],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
        encoding="utf-8",
    )

    def send(message):
        process.stdin.write(json.dumps({"jsonrpc": "2.0"} | message) + "\n")
        process.stdin.flush()

    def request(number, method, parameters):
        send({"id": number, "method": method, "params": parameters})
        for line in process.stdout:
            reply = json.loads(line)
            if reply.get("id") == number:
                return reply["result"]
        raise RuntimeError("the server has ended")

    try:
        client = {"name": "benchmark", "version": "1"}
        options = {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client}
        request(1, "initialize", options)
        send({"method": "notifications/initialized"})
        view = {"views": ["persp", "front", "left", "-150,25"], "size": 1400}
        arguments = {"script": 'import("result.glb")', "view": view}
        result = request(2, "tools/call", {"name": "run", "arguments": arguments})
    finally:
        process.stdin.close()
        process.wait(30)
    for block in result["content"]:
        if block["type"] == "image":
            target.write_bytes(base64.b64decode(block["data"]))
            return None
    return "".join(block.get("text", "") for block in result["content"])
