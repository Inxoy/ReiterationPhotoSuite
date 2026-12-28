"""Turns a textured glTF model into a small .spz gaussian splat for assets/.

    python mesh_to_splat.py model.gltf out.spz [splats]

Needs numpy and pillow. Discs are spread over the surface with their local Z
axis along the outward normal, which is how the app recognises which way a
built-in surface faces. Feet go to the origin. Colour is the bare surface
colour, darkened in crevices; the app adds the light.
"""
import gzip, json, struct, sys
from pathlib import Path
import numpy as np
from PIL import Image

TYPES = {5121: np.uint8, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
WIDTH = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}


def unit(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-12)


def turn(q):
    x, y, z, w = q
    return np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
                     [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                     [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])


def triangles(path):
    """Yields positions, normals, uvs (n, 3, k) and the material of each part."""
    g = json.loads(path.read_text("utf8"))
    blobs = [(path.parent / b["uri"]).read_bytes() for b in g["buffers"]]

    def read(i):
        a = g["accessors"][i]
        v = g["bufferViews"][a["bufferView"]]
        kind, k = np.dtype(TYPES[a["componentType"]]), WIDTH[a["type"]]
        start = v.get("byteOffset", 0) + a.get("byteOffset", 0)
        stride = v.get("byteStride", kind.itemsize * k)
        raw = np.frombuffer(blobs[v["buffer"]], np.uint8)
        rows = start + np.arange(a["count"])[:, None] * stride + np.arange(kind.itemsize * k)
        return raw[rows].copy().view(kind).reshape(a["count"], k)

    def walk(i, parent):
        n = g["nodes"][i]
        m = np.eye(4)
        if "matrix" in n:
            m = np.array(n["matrix"], float).reshape(4, 4).T
        else:
            m[:3, :3] = turn(n.get("rotation", [0, 0, 0, 1])) * np.array(n.get("scale", [1, 1, 1]))
            m[:3, 3] = n.get("translation", [0, 0, 0])
        m = parent @ m
        if "mesh" in n:
            for p in g["meshes"][n["mesh"]]["primitives"]:
                at = p["attributes"]
                index = read(p["indices"])[:, 0].astype(int).reshape(-1, 3)
                pos = read(at["POSITION"]) @ m[:3, :3].T + m[:3, 3]
                nor = unit(read(at["NORMAL"]) @ np.linalg.inv(m[:3, :3]))
                yield pos[index], nor[index], read(at["TEXCOORD_0"])[index], g["materials"][p["material"]]
        for c in n.get("children", []):
            yield from walk(c, m)

    def image(t):
        file = g["images"][g["textures"][t["index"]]["source"]]["uri"]
        return np.asarray(Image.open(path.parent / file).convert("RGB"), np.float32) / 255

    for root in g["scenes"][g.get("scene", 0)]["nodes"]:
        for pos, nor, uv, material in walk(root, np.eye(4)):
            if "glass" in material["name"].lower():
                continue
            base = image(material["pbrMetallicRoughness"]["baseColorTexture"])
            bumps = image(material["normalTexture"]) if "normalTexture" in material else None
            yield pos, nor, uv, base, bumps


def look_up(texture, uv):
    h, w = texture.shape[:2]
    return texture[(uv[:, 1] % 1 * h).astype(int) % h, (uv[:, 0] % 1 * w).astype(int) % w]


def openness(p, n, rng):
    """How much of the sky above each point is free, by marching through voxels."""
    lo, size = p.min(0), np.ptp(p, axis=0).max()
    cells = 72
    cell = size / cells
    grid = np.zeros((cells + 3,) * 3, bool)
    grid[tuple(((p - lo) / cell + 1).astype(int).T)] = True
    free = np.zeros(len(p))
    rays = 24
    for _ in range(rays):
        d = unit(unit(rng.normal(size=p.shape)) + n)
        clear = np.ones(len(p), bool)
        for step in np.arange(2.2, 18, 1.0):
            at = ((p + (n * 0.6 + d * step) * cell - lo) / cell + 1).astype(int)
            inside = ((at >= 0) & (at < cells + 3)).all(1)
            at[~inside] = 0
            clear &= ~(grid[tuple(at.T)] & inside)
        free += clear
    return free / rays


def convert(source, target, count):
    rng = np.random.default_rng(1)
    parts = list(triangles(source))
    areas = [np.linalg.norm(np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]), axis=1) / 2 for t, *_ in parts]
    total = sum(a.sum() for a in areas)
    size = (total / count) ** 0.5 * 0.85
    P, N, C = [], [], []
    for (t, nor, uv, base, bumps), area in zip(parts, areas):
        # Even steps through the summed area cover better than independent picks.
        k = max(int(round(count * area.sum() / total)), 1)
        at = (np.arange(k) + rng.random(k)) / k * area.sum()
        f = np.minimum(np.searchsorted(np.cumsum(area), at), len(area) - 1)
        a, b = rng.random(k), rng.random(k)
        flip = a + b > 1
        a[flip], b[flip] = 1 - a[flip], 1 - b[flip]
        w = np.stack([1 - a - b, a, b], 1)[:, :, None]
        p, n, st = (t[f] * w).sum(1), unit((nor[f] * w).sum(1)), (uv[f] * w).sum(1)
        if bumps is not None:
            e1, e2 = t[f, 1] - t[f, 0], t[f, 2] - t[f, 0]
            d1, d2 = uv[f, 1] - uv[f, 0], uv[f, 2] - uv[f, 0]
            side = np.where(d1[:, :1] * d2[:, 1:] - d2[:, :1] * d1[:, 1:] < 0, -1.0, 1.0)
            tangent = (e1 * d2[:, 1:] - e2 * d1[:, 1:]) * side
            tangent = unit(tangent - n * (tangent * n).sum(1, keepdims=True))
            # glTF counts v downwards, normal maps count green upwards.
            up = np.cross(n, tangent) * side
            m = look_up(bumps, st) * 2 - 1
            n = unit(tangent * m[:, :1] + up * m[:, 1:2] + n * np.maximum(m[:, 2:], 0.2))
        P.append(p), N.append(n), C.append(look_up(base, st))
    p, n, c = np.concatenate(P), np.concatenate(N), np.concatenate(C)
    lo, hi = p.min(0), p.max(0)
    p = p - [(lo[0] + hi[0]) / 2, lo[1], (lo[2] + hi[2]) / 2]
    c = np.clip(c, 0.02, 1) * (0.25 + 0.75 * openness(p, n, rng)[:, None]) ** (1 / 2.2)

    # Shortest turn from +Z to the normal.
    q = np.stack([-n[:, 1], n[:, 0], np.zeros(len(n)), 1 + n[:, 2]], 1)
    q[n[:, 2] < -0.9999] = [1, 0, 0, 0]
    q = unit(q)
    byte = lambda v: np.clip(np.round(v), 0, 255).astype(np.uint8)
    fixed = np.round(p * 4096).astype("<i4").view(np.uint8).reshape(-1, 3, 4)[:, :, :3]
    scale = np.log(np.array([size, size, size * 0.15]))
    body = b"".join([
        struct.pack("<IIIBBBB", 0x5053474E, 2, len(p), 0, 12, 0, 0),
        fixed.tobytes(),
        np.full(len(p), 242, np.uint8).tobytes(),
        byte(((c - 0.5) / 0.2820948 * 0.15 + 0.5) * 255).tobytes(),
        np.tile(byte((scale + 10) * 16), (len(p), 1)).tobytes(),
        byte((q[:, :3] + 1) * 127.5).tobytes(),
    ])
    target.write_bytes(gzip.compress(body, 9, mtime=0))
    print(f"{target.name}: {len(p)} splats, {target.stat().st_size / 1e6:.2f} MB, size {np.round(hi - lo, 2)}")


if __name__ == "__main__":
    convert(Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3]) if len(sys.argv) > 3 else 60_000)
