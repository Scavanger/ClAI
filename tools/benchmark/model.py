"""Reads a GLB file and checks the model in it against exact dimensions."""

import json
import math
import struct
from collections import Counter

# Points closer together than this are the same one. Files store a point once per normal.
WELD = 1e-6

COMPONENTS = {5121: ("B", 1), 5123: ("H", 2), 5125: ("I", 4), 5126: ("f", 4)}


def read(path):
    """The triangles of all objects in scene coordinates, each as three points."""
    with open(path, "rb") as file:
        data = file.read()
    if data[:4] != b"glTF":
        raise ValueError("not a GLB file")
    length = struct.unpack_from("<I", data, 12)[0]
    gltf = json.loads(data[20 : 20 + length])
    binary = data[20 + length + 8 :]

    def accessor(index):
        entry = gltf["accessors"][index]
        view = gltf["bufferViews"][entry["bufferView"]]
        code, size = COMPONENTS[entry["componentType"]]
        width = {"SCALAR": 1, "VEC3": 3}[entry["type"]]
        stride = view.get("byteStride") or size * width
        start = view.get("byteOffset", 0) + entry.get("byteOffset", 0)
        rows = range(start, start + stride * entry["count"], stride)
        return [struct.unpack_from(f"<{width}{code}", binary, at) for at in rows]

    triangles = []

    def visit(index, parent):
        node = gltf["nodes"][index]
        world = multiply(parent, local_matrix(node))
        if "mesh" in node:
            for part in gltf["meshes"][node["mesh"]]["primitives"]:
                if part.get("mode", 4) != 4:
                    continue
                points = [transform(world, p) for p in accessor(part["attributes"]["POSITION"])]
                if "indices" in part:
                    corners = [i for (i,) in accessor(part["indices"])]
                else:
                    corners = range(len(points))
                corners = [points[i] for i in corners]
                triangles.extend(zip(corners[::3], corners[1::3], corners[2::3]))
        for child in node.get("children", []):
            visit(child, world)

    identity = [[float(r == c) for c in range(4)] for r in range(4)]
    for root in gltf["scenes"][gltf.get("scene", 0)]["nodes"]:
        visit(root, identity)
    return triangles


def local_matrix(node):
    if "matrix" in node:
        return [list(node["matrix"][row::4]) for row in range(4)]
    x, y, z, w = node.get("rotation", (0, 0, 0, 1))
    sx, sy, sz = node.get("scale", (1, 1, 1))
    tx, ty, tz = node.get("translation", (0, 0, 0))
    return [
        [(1 - 2 * (y * y + z * z)) * sx, 2 * (x * y - z * w) * sy, 2 * (x * z + y * w) * sz, tx],
        [2 * (x * y + z * w) * sx, (1 - 2 * (x * x + z * z)) * sy, 2 * (y * z - x * w) * sz, ty],
        [2 * (x * z - y * w) * sx, 2 * (y * z + x * w) * sy, (1 - 2 * (x * x + y * y)) * sz, tz],
        [0.0, 0.0, 0.0, 1.0],
    ]


def multiply(a, b):
    return [[sum(a[r][i] * b[i][c] for i in range(4)) for c in range(4)] for r in range(4)]


def transform(matrix, point):
    return tuple(sum(row[i] * point[i] for i in range(3)) + row[3] for row in matrix[:3])


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def bounds(triangles):
    points = [point for triangle in triangles for point in triangle]
    return [[pick(p[axis] for p in points) for axis in range(3)] for pick in (min, max)]


def volume(triangles):
    return sum(dot(a, cross(b, c)) for a, b, c in triangles) / 6


def open_edges(triangles):
    """Number of edges without a neighbour that runs in the opposite direction."""
    edges = Counter()
    for triangle in triangles:
        a, b, c = (tuple(round(x / WELD) for x in point) for point in triangle)
        if a != b and b != c and c != a:
            edges.update([(a, b), (b, c), (c, a)])
    return sum(max(0, count - edges[(b, a)]) for (a, b), count in edges.items())


def is_inside(triangles, point):
    """Whether the surfaces surround the point. Parts of the model may overlap."""
    angle = 0.0
    for triangle in triangles:
        a, b, c = (tuple(x - y for x, y in zip(corner, point)) for corner in triangle)
        la, lb, lc = (math.sqrt(dot(v, v)) for v in (a, b, c))
        below = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb
        angle += 2 * math.atan2(dot(a, cross(b, c)), below)
    return angle / (4 * math.pi) > 0.5


def check(path, expected):
    """What is wrong with the model, empty if nothing is. Expected lengths are millimetres."""
    try:
        triangles = read(path)
    except FileNotFoundError:
        return ["no file was exported"]
    except (ValueError, KeyError, IndexError, struct.error) as error:
        return [f"cannot read the file: {error!r}"]
    if not triangles:
        return ["the file has no faces"]
    problems = []
    tolerance = expected.get("tolerance", 0.5)
    low, high = bounds(triangles)
    size = [b - a for a, b in zip(low, high)]
    for name, actual in (("min", low), ("max", high), ("size", size)):
        actual = [round(1000 * x, 2) for x in actual]
        wanted = expected.get(name, actual)
        if any(abs(a - e) > tolerance for a, e in zip(actual, wanted)):
            problems.append(f"{name} is {actual}, not {wanted}")
    if expected.get("closed") and (count := open_edges(triangles)):
        problems.append(f"{count} open edges")
    if "volume" in expected:
        actual = 1e6 * volume(triangles)
        if abs(actual / expected["volume"] - 1) > expected.get("volume_tolerance", 0.01):
            problems.append(f"the volume is {actual:.4g} cm3, not {expected['volume']:.4g}")
    for name, wanted in (("inside", True), ("outside", False)):
        for point in expected.get(name, []):
            if is_inside(triangles, [x / 1000 for x in point]) != wanted:
                problems.append(f"{point} is not {name}")
    return problems
