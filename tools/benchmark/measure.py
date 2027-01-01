"""Turns the transcript of an agent into numbers."""

import base64
import json
import re
import struct
from datetime import datetime

# Dollars for a million tokens: input, written to the cache for an hour, read from it, output
PRICES = {"claude-opus-5-6": (4.0, 8.0, 0.2, 20.0)}

# What the tokens were spent on
PARTS = ("setup", "docs", "scripts", "failed", "images", "export", "thinking")

SCRIPT_TOOLS = ("run", "execute_blender_code", "execute_blender_code_for_cli")
DOCS_TOOLS = ("docs", "get_python_api_docs", "search_api_docs", "search_manual_docs")
IMAGE_TOOLS = (
    "Read",
    "view",
    "get_screenshot_of_area_as_image",
    "get_screenshot_of_window_as_image",
    "render_thumbnail_to_path",
    "render_viewport_to_path",
)
EXPORTS = re.compile(r"\bexport\(|export_scene")
# Signs that a script does more than exporting
BUILDS = re.compile(
    r"\b(box|cylinder|cone|sphere|torus|prism|plane|grid|mesh)\(|:(bevel|extrude|inset|cut|move)\("
    r"|bmesh|primitive_|from_pydata|modifiers|\.co\b"
)


def load(path):
    with open(path, encoding="utf-8") as file:
        return [json.loads(line) for line in file if line.strip()]


def text_tokens(text):
    """An estimate. Only the ratio between the parts of one request depends on it."""
    return len(text) / 3.5


def image_tokens(data):
    return image_area(base64.b64decode(data)) / 750


def image_area(data):
    if data[:4] == b"\x89PNG":
        width, height = struct.unpack(">II", data[16:24])
        return width * height
    at = 2
    while at + 9 < len(data):
        marker, length = data[at + 1], struct.unpack(">H", data[at + 2 : at + 4])[0]
        if 0xC0 <= marker <= 0xCF and marker not in (0xC4, 0xC8, 0xCC):
            height, width = struct.unpack(">HH", data[at + 5 : at + 9])
            return width * height
        at += 2 + length
    return 0


class Request:
    """One answer of the model and the results of the tools it has called."""

    def __init__(self, usage):
        cached = usage.get("cache_read_input_tokens", 0)
        written = usage.get("cache_creation_input_tokens", 0)
        self.cached = cached
        self.context = usage.get("input_tokens", 0) + cached + written
        self.output = None
        # Tool name and input by id
        self.calls = {}
        self.text = 0.0
        # Estimated tokens per part
        self.written = dict.fromkeys(PARTS, 0.0)
        self.returned = dict.fromkeys(PARTS, 0.0)
        self.failed = 0


def read_requests(rows):
    requests, outputs, calls = {}, {}, {}
    current = None
    for row in rows:
        kind = row.get("type")
        if kind == "stream_event":
            event = row["event"]
            if event["type"] == "message_start":
                current = event["message"]["id"]
            elif event["type"] == "message_delta" and current:
                outputs[current] = event["usage"]["output_tokens"]
        elif kind == "assistant":
            message = row["message"]
            request = requests.setdefault(message["id"], Request(message["usage"]))
            for block in message["content"]:
                if block["type"] == "tool_use":
                    calls[block["id"]] = (request, block["name"].split("__")[-1], block["input"])
                elif block["type"] == "text":
                    request.text += text_tokens(block["text"])
        elif kind == "user" and isinstance(row["message"]["content"], list):
            for block in row["message"]["content"]:
                if block.get("type") == "tool_result" and block["tool_use_id"] in calls:
                    add_result(*calls[block["tool_use_id"]], block)
    for name, request in requests.items():
        request.output = outputs.get(name)
    return list(requests.values())


def add_result(request, tool, arguments, block):
    content = block.get("content") or []
    if isinstance(content, str):
        content = [{"type": "text", "text": content}]
    text = "".join(part["text"] for part in content if part["type"] == "text")
    script = str(arguments.get("script") or arguments.get("code") or "")
    if block.get("is_error") or re.match(r'\s*\{\s*"status":\s*"error"', text):
        part = "failed"
        request.failed += 1
    elif tool in DOCS_TOOLS:
        part = "docs"
    elif tool in IMAGE_TOOLS:
        part = "images"
    elif tool in SCRIPT_TOOLS and EXPORTS.search(script) and not BUILDS.search(script):
        part = "export"
    else:
        part = "scripts"
    request.written[part] += text_tokens(json.dumps(arguments, ensure_ascii=False))
    request.returned[part] += text_tokens(text)
    for image in content:
        if image["type"] == "image":
            request.returned["images"] += image_tokens(image["source"]["data"])


def scaled(parts, total):
    """The same ratio with another sum."""
    known = sum(parts.values())
    return {name: value * total / known if known else 0.0 for name, value in parts.items()}


def split(requests, prices):
    """Dollars for each part, as if the cache had been empty at the start.

    A token is paid when it is written, again when it enters the cache, and a little with every
    later request. So the same text costs more at the start of a conversation than at its end.
    """
    _, write, read, output = (price / 1e6 for price in prices)
    dollars = dict.fromkeys(PARTS, 0.0)

    def carry(part, tokens, index):
        later = len(requests) - index
        if later > 0:
            dollars[part] += tokens * (write + read * (later - 1))

    carry("setup", requests[0].context, 0)
    for index, request in enumerate(requests):
        visible = sum(request.written.values())
        written = request.written
        if visible > request.output:
            written = scaled(written, request.output)
            visible = request.output
        thinking = request.output - visible
        for part, tokens in {**written, "thinking": thinking}.items():
            dollars[part] += tokens * output
        if index + 1 == len(requests):
            break
        growth = max(0, requests[index + 1].context - request.context)
        own = min(growth, request.output)
        kept = scaled({**written, "thinking": thinking}, own)
        returned = scaled(request.returned, growth - own)
        for part in PARTS:
            carry(part, kept[part] + returned[part], index + 1)
    return {name: round(value, 4) for name, value in dollars.items()}


def tool_seconds(rows):
    """How long the agent has waited for tools. The remaining time depends on the load of the API."""
    starts, spans = {}, []
    for row in rows:
        if row.get("type") not in ("assistant", "user") or "timestamp" not in row:
            continue
        time = datetime.fromisoformat(row["timestamp"]).timestamp()
        content = row["message"]["content"]
        for block in content if isinstance(content, list) else []:
            if block["type"] == "tool_use":
                starts[block["id"]] = time
            elif block["type"] == "tool_result" and block["tool_use_id"] in starts:
                spans.append((starts[block["tool_use_id"]], time))
    # Calls of one answer overlap
    total, end = 0.0, 0.0
    for start, stop in sorted(spans):
        total += max(0.0, stop - max(start, end))
        end = max(end, stop)
    return round(total, 1)


def measure(rows):
    """The numbers of one run. None if the agent has not finished."""
    result = next((row for row in reversed(rows) if row.get("type") == "result"), None)
    requests = read_requests(rows)
    if result is None or not requests:
        return None
    start = next(row for row in rows if row.get("subtype") == "init")
    usage = result["usage"]
    prices = PRICES[start["model"]]
    amounts = (
        usage["input_tokens"],
        usage["cache_creation_input_tokens"],
        usage["cache_read_input_tokens"],
        usage["output_tokens"],
    )
    paid = sum(amount * price for amount, price in zip(amounts, prices)) / 1e6
    if abs(paid - result["total_cost_usd"]) > 0.01:
        raise ValueError(f"PRICES are outdated: {paid:.3f} instead of {result['total_cost_usd']:.3f}")
    # Another run may have left the first part of the prompt in the cache
    cold = paid + requests[0].cached * (prices[1] - prices[2]) / 1e6

    # Older transcripts only have the sum
    unknown = [request for request in requests if request.output is None]
    rest = usage["output_tokens"] - sum(r.output for r in requests if r.output is not None)
    weights = [sum(request.written.values()) + request.text + 50 for request in unknown]
    for request, weight in zip(unknown, weights):
        request.output = rest * weight / sum(weights)
    return {
        "model": start["model"],
        "claude_code": start.get("claude_code_version"),
        "finished": result.get("subtype") == "success",
        "cost": round(cold, 4),
        "paid": round(result["total_cost_usd"], 4),
        "input": sum(request.context for request in requests),
        "output": usage["output_tokens"],
        "requests": len(requests),
        "failed": sum(request.failed for request in requests),
        "seconds": round(result["duration_ms"] / 1000),
        "tool_seconds": tool_seconds(rows),
        "split": split(requests, prices),
    }
