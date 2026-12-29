"""Writes the .mesh files in assets/: triangles with small textures.

A file is gzip around: the length of a JSON header (u32), the header, then for
each part its indices, positions, normals, colours and texture coordinates, and
its pictures as JPEG. Numbers are stored byte plane by byte plane, which packs
better. src/splat/mesh.rs reads it.

Needs numpy, pillow and meshoptimizer.
"""
import gzip, io, json, struct
import numpy as np
from PIL import Image
import meshoptimizer

MOST = 30_000  # triangles in one model
LEAVES = 100_000  # and in one made of loose leaves


def planes(a):
    a = np.ascontiguousarray(a)
    return a.view(np.uint8).reshape(-1, a.itemsize).T.tobytes()


def jpeg(picture, side, quality):
    picture = Image.fromarray((np.clip(picture, 0, 1) * 255).round().astype(np.uint8))
    if max(picture.size) > side:
        picture = picture.resize([max(round(v * side / max(picture.size)), 1) for v in picture.size], Image.LANCZOS)
    out = io.BytesIO()
    picture.save(out, "JPEG", quality=quality, subsampling=0 if picture.mode == "L" else 2)
    return out.getvalue()


def weld(*columns):
    """Shared corners of loose triangles: which rows to keep, and the indices."""
    rows = np.concatenate([np.round(c.reshape(len(columns[0]) * 3, -1) * k).astype(np.int64) for c, k in zip(columns, (1e5, 100, 1e4, 255))], 1)
    _, keep, index = np.unique(rows, axis=0, return_index=True, return_inverse=True)
    return keep, index.ravel().astype(np.uint32)


def pieces(index, pos):
    """The lowest corner that each corner hangs together with."""
    # Corners at one place belong together, whatever their normals are.
    _, first, same = np.unique(np.round(pos * 1e5).astype(np.int64), axis=0, return_index=True, return_inverse=True)
    index = first[same.ravel()][index]
    parent = np.arange(len(pos))
    t = index.reshape(-1, 3)
    while True:
        low = np.minimum.reduce(parent[t], axis=1)
        new = parent.copy()
        for k in range(3):
            np.minimum.at(new, t[:, k], low)
        new = new[new]
        if (new == parent).all():
            return parent[first[same.ravel()]]
        parent = new


def thin(index, pos, target, parent):
    """Leaves cannot be simplified: leave some out and make the others larger."""
    t = index.reshape(-1, 3)
    leaves, of = np.unique(parent[t[:, 0]], return_inverse=True)
    share = target / len(t)
    rng = np.random.default_rng(1)
    _, leaf = np.unique(parent, return_inverse=True)
    n = np.bincount(leaf)
    middle = np.stack([np.bincount(leaf, pos[:, k]) / n for k in range(3)], 1)[leaf]
    # Branches stay as they are.
    reach = np.sqrt(np.maximum.reduceat(((pos - middle) ** 2).sum(1)[np.argsort(leaf, kind="stable")], np.r_[0, np.cumsum(n)[:-1]]))
    usual = np.median(reach[np.unique(leaf[t[:, 0]])])
    large = (reach > 3 * usual)
    used = np.unique(leaf[t[:, 0]])
    keep = (rng.random(len(leaves)) < share) | large[used]
    grow = np.where(large, 1, np.minimum(min(share ** -0.5, 4), np.maximum(3 * usual / np.maximum(reach, 1e-9), 1)))[leaf][:, None]
    return t[keep[of]].ravel().astype(np.uint32), (middle + (pos - middle) * grow).astype(np.float32)


def merged(parts):
    """Parts with the same pictures become one."""
    groups = {}
    for p in parts:
        key = tuple(None if p.get(k) is None else hash(np.asarray(p[k]).tobytes()) for k in ("base", "cut", "bumps")) + ("uv" in p, "colour" in p)
        groups.setdefault(key, []).append(p)
    return [{**g[0], **{k: np.concatenate([p[k] for p in g]) for k in ("pos", "nor", "uv", "colour") if k in g[0]}} for g in groups.values()]


def pack_mesh(target, parts, most=MOST):
    """`parts` are dicts of loose triangles: pos, nor, uv (n, 3, k), colour (n, 3, 4 with 1 for what
    glows) and the pictures base, cut and bumps, of which any may be missing."""
    parts = merged(parts)
    total = sum(len(p["pos"]) for p in parts)
    head, body, count, corners = [], [], 0, 0
    for p in parts:
        pos, nor = p["pos"].astype(np.float32), p["nor"].astype(np.float32)
        uv = p.get("uv", np.zeros((len(pos), 3, 2))).astype(np.float32)
        colour = p.get("colour", np.tile([1.0, 1, 1, 0], (len(pos), 3, 1))).astype(np.float32)
        keep, index = weld(pos, nor, uv, colour)
        pos, nor, uv, colour = (a.reshape(-1, a.shape[-1])[keep] for a in (pos, nor, uv, colour))
        if total > most:
            together = pieces(index, pos)
            loose = len(index) / 3 / len(np.unique(together[index])) < 80
            goal = max(int(len(index) // 3 * (max(most, LEAVES) if loose else most) / total), 60) * 3
            goal = min(goal, len(index))
            out = np.zeros_like(index)
            n = meshoptimizer.simplify(out, index, np.ascontiguousarray(pos), target_index_count=goal, target_error=0.01)
            if loose or n > goal * 1.6:
                index, pos = thin(index, pos, goal // 3, together)
            else:
                index = out[:n].copy()
        index = index.reshape(-1, 3)
        index = index[(index[:, 0] != index[:, 1]) & (index[:, 1] != index[:, 2]) & (index[:, 0] != index[:, 2])]
        # In the order of use, so that neighbours in the file are neighbours in space.
        index = index[np.argsort(index.min(1), kind="stable")].ravel()
        used, first = np.unique(index, return_index=True)
        used = used[np.argsort(first)]
        new = np.zeros(len(pos), np.int64)
        new[used] = np.arange(len(used))
        index, pos, nor, uv, colour = new[index], pos[used], nor[used], uv[used], colour[used]
        if not len(index):
            continue
        shift = np.floor(uv.min(0))
        uv = uv - shift
        lo, size = pos.min(0), np.maximum(np.ptp(pos, axis=0), 1e-6)
        wide = np.maximum(uv.max(0), 1e-6)
        pictures = [jpeg(p["base"], p.get("side", 1024), 80) if p.get("base") is not None and p["base"].size > 3 else b"",
                    jpeg(p["bumps"], 512, 85) if p.get("bumps") is not None else b"",
                    jpeg(np.minimum(p["cut"] * 1.5, 1), 1024, 75) if p.get("cut") is not None else b""]
        if p.get("base") is not None and p["base"].size == 3:
            colour = colour * np.append(p["base"].ravel(), 1)
        blobs = [
            planes(np.diff(index, prepend=0).astype("<i4")),
            planes((np.clip((pos - lo) / size, 0, 1) * 65535).round().astype("<u2")),
            planes((nor * 127).round().astype(np.int8)),
            planes((np.clip(colour, 0, 1) * 255).round().astype(np.uint8)),
            planes((uv / wide * 65535).round().astype("<u2")),
        ]
        head.append(dict(corners=len(pos), indices=len(index), lo=lo.tolist(), size=size.tolist(), uv=wide.tolist(), pictures=[len(b) for b in pictures]))
        body += blobs + pictures
        count, corners = count + len(index) // 3, corners + len(pos)
    header = json.dumps(head).encode()
    target.write_bytes(gzip.compress(struct.pack("<I", len(header)) + header + b"".join(body), 9, mtime=0))
    print(f"{target.name}: {count} of {total} triangles, {corners} corners, {len(head)} parts, {target.stat().st_size / 1e6:.2f} MB")
