"""Tests for the parts that need no agent. Run them with: python -m unittest discover tools/benchmark"""

import json
import struct
import tempfile
import unittest
from pathlib import Path

import bench
import measure
import model

CORNERS = [(x, y, z) for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)]
QUADS = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]


def write_boxes(path, boxes):
    """A GLB file with one cube of 2 m that is moved and scaled by nodes."""
    corners = [i for a, b, c, d in QUADS for i in (a, b, c, a, c, d)]
    binary = b"".join(struct.pack("<3f", *corner) for corner in CORNERS)
    binary += struct.pack("<36H", *corners)
    accessors = [
        {"bufferView": 0, "componentType": 5126, "count": 8, "type": "VEC3"},
        {"bufferView": 1, "componentType": 5123, "count": 36, "type": "SCALAR"},
    ]
    nodes = [{"mesh": 0, "translation": at, "scale": size} for at, size in boxes]
    gltf = {
        "scenes": [{"nodes": list(range(len(nodes)))}],
        "nodes": nodes,
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "accessors": accessors,
        "bufferViews": [{"byteLength": 96}, {"byteOffset": 96, "byteLength": 72}],
    }
    text = json.dumps(gltf).encode()
    text += b" " * (-len(text) % 4)
    chunks = struct.pack("<II", len(text), 0x4E4F534A) + text
    chunks += struct.pack("<II", len(binary), 0x004E4942) + binary
    path.write_bytes(b"glTF" + struct.pack("<II", 2, 12 + len(chunks)) + chunks)


class ModelTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "result.glb"

    def test_exact_models_pass(self):
        # Half sizes 20, 10 and 5 mm
        write_boxes(self.path, [((0, 0.01, 0), (0.02, 0.01, 0.005))])
        expected = {
            "min": [-20, 0, -5],
            "max": [20, 20, 5],
            "size": [40, 20, 10],
            "closed": True,
            "volume": 8,
            "inside": [[0, 10, 0], [19, 19, 4]],
            "outside": [[0, 21, 0], [21, 10, 0], [0, 10, -6]],
        }
        self.assertEqual(model.check(self.path, expected), [])

    def test_mistakes_are_found(self):
        write_boxes(self.path, [((0, 0.01, 0), (0.02, 0.01, 0.005))])
        expected = {"max": [20, 21, 5], "volume": 9, "inside": [[0, 21, 0]], "outside": [[0, 1, 0]]}
        self.assertEqual(
            model.check(self.path, expected),
            [
                "max is [20.0, 20.0, 5.0], not [20, 21, 5]",
                "the volume is 8 cm3, not 9",
                "[0, 21, 0] is not inside",
                "[0, 1, 0] is not outside",
            ],
        )
        self.assertEqual(model.check(self.path.with_name("x.glb"), {}), ["no file was exported"])

    def test_overlapping_parts_are_solid(self):
        write_boxes(self.path, [((0, 0, 0), (1, 1, 1)), ((1, 0, 0), (1, 1, 1))])
        expected = {"closed": True, "inside": [[500, 0, 0], [1500, 0, 0]], "outside": [[2500, 0, 0]]}
        self.assertEqual(model.check(self.path, expected), [])

    def test_open_edges_are_counted(self):
        write_boxes(self.path, [((0, 0, 0), (1, 1, 1))])
        # One side less
        self.assertEqual(model.open_edges(model.read(self.path)[2:]), 4)

    def test_rotations_are_applied(self):
        turned = {"rotation": (0, 0, 0.5**0.5, 0.5**0.5), "translation": (1, 2, 3)}
        x, y, z = model.transform(model.local_matrix(turned), (1, 0, 0))
        self.assertAlmostEqual(x, 1)
        self.assertAlmostEqual(y, 3)
        self.assertAlmostEqual(z, 3)


def request(number, tool, arguments, usage, output):
    """Two rows of a transcript as Claude Code writes them."""
    block = {"type": "tool_use", "id": f"call{number}", "name": tool, "input": arguments}
    message = {"id": f"message{number}", "usage": usage, "content": [block]}
    start = {"type": "message_start", "message": {"id": message["id"]}}
    end = {"type": "message_delta", "usage": {"output_tokens": output}}
    return [
        {"type": "stream_event", "event": start},
        {"type": "assistant", "message": message},
        {"type": "stream_event", "event": end},
    ]


def reply(number, text, is_error=False):
    block = {"type": "tool_result", "tool_use_id": f"call{number}", "content": text}
    return {"type": "user", "message": {"content": [block | {"is_error": is_error}]}}


class MeasureTest(unittest.TestCase):
    def transcript(self):
        usages = [
            {"cache_read_input_tokens": 6000, "cache_creation_input_tokens": 4000},
            {"cache_read_input_tokens": 10000, "cache_creation_input_tokens": 3000},
            {"cache_read_input_tokens": 13000, "cache_creation_input_tokens": 1000},
            {"cache_read_input_tokens": 14000, "cache_creation_input_tokens": 1000},
        ]
        rows = [{"type": "system", "subtype": "init", "model": bench.MODEL}]
        rows += request(1, "mcp__clai__docs", {}, usages[0], 100)
        rows += [reply(1, "x" * 9000)]
        rows += request(2, "mcp__clai__run", {"script": "box('a', 1" + " " * 700}, usages[1], 500)
        rows += [reply(2, "script:1: wrong", is_error=True)]
        rows += request(3, "mcp__clai__run", {"script": "box('a', 1)" + " " * 700}, usages[2], 500)
        rows += [reply(3, "+ a 8v 6f, closed")]
        rows += request(4, "mcp__clai__run", {"script": "export('a.glb')"}, usages[3], 50)
        rows += [reply(4, "wrote a.glb")]
        usage = {
            "input_tokens": 0,
            "cache_creation_input_tokens": 9000,
            "cache_read_input_tokens": 43000,
            "output_tokens": 1150,
        }
        paid = (9000 * 8 + 43000 * 0.2 + 1150 * 20) / 1e6
        result = {"type": "result", "subtype": "success", "duration_ms": 61000}
        return [*rows, result | {"usage": usage, "total_cost_usd": paid}]

    def test_costs_do_not_depend_on_the_cache(self):
        numbers = measure.measure(self.transcript())
        self.assertAlmostEqual(numbers["paid"], 0.1036)
        # 6000 tokens were in the cache already
        self.assertAlmostEqual(numbers["cost"], 0.1036 + 6000 * 7.8 / 1e6)
        self.assertEqual((numbers["requests"], numbers["failed"]), (4, 1))
        self.assertEqual((numbers["input"], numbers["output"]), (52000, 1150))

    def test_parts_add_up_to_the_costs(self):
        numbers = measure.measure(self.transcript())
        split = numbers["split"]
        self.assertAlmostEqual(sum(split.values()), numbers["cost"], places=3)
        for part in ("setup", "docs", "scripts", "failed", "export", "thinking"):
            self.assertGreater(split[part], 0, part)
        self.assertEqual(split["images"], 0)
        self.assertGreater(split["setup"], split["docs"])

    def test_outdated_prices_are_noticed(self):
        rows = self.transcript()
        rows[-1]["total_cost_usd"] = 1.0
        with self.assertRaises(ValueError):
            measure.measure(rows)

    def test_time_in_tools_is_counted_once(self):
        rows = []
        for number in (1, 2):
            call = request(number, "mcp__clai__docs", {}, {}, 1)[1]
            rows.append(call | {"timestamp": f"2027-01-01T12:00:0{number}.000Z"})
        rows.append(reply(1, "") | {"timestamp": "2027-01-01T12:00:03.000Z"})
        rows.append(reply(2, "") | {"timestamp": "2027-01-01T12:00:04.500Z"})
        self.assertEqual(measure.tool_seconds(rows), 3.5)

    def test_unfinished_runs_have_no_numbers(self):
        self.assertIsNone(measure.measure(self.transcript()[:-1]))


class ServerTest(unittest.TestCase):
    def test_missing_tools_are_noticed(self):
        for status, expected in (("failed", True), ("connected", False), ("pending", False)):
            init = {"type": "system", "mcp_servers": [{"name": "clai", "status": status}]}
            self.assertEqual(bench.has_failed_server([init, {"type": "result"}]), expected, status)
        self.assertFalse(bench.has_failed_server([]))


class TaskTest(unittest.TestCase):
    def test_tasks_are_complete(self):
        for name in bench.TASKS:
            task = bench.read_task(name)
            self.assertIn("{W}/result.glb", task["prompt"], name)
            self.assertGreater(task["budget"], 0)
            if "reference" in task:
                self.assertTrue((bench.REPO / task["reference"]).is_file(), name)


if __name__ == "__main__":
    unittest.main()
