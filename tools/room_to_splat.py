"""Turns a room, as a plain OBJ in metres with z up, into a .spz for assets/rooms/,
or into a .mesh of triangles if that is what the output is called.

    python room_to_splat.py room.obj out.spz splats across along [--start METRES] [--outside] [--ground]

The place at `across` and `along` (0..1 of the inside) is where the picture is
taken: it goes to the origin, and the length of the room runs away from the
camera. --start keeps at least that much room behind it. Only what can be seen
from there is kept, unless --outside is given. --ground widens the floor
around a building that is seen from outside.

Needs numpy and scipy. Colours come from the names of the materials. Glass and
lampshades are marked by full opacity, which the app reads as giving light.
"""
import argparse
from pathlib import Path
import numpy as np
from scipy import ndimage
from mesh_to_splat import pack, unit

COLOURS = {
    "stein": (.62, .60, .56), "hell": (.80, .78, .74), "dunkel": (.34, .33, .31), "holz": (.42, .36, .28), "boden": (.50, .49, .46),
    "gewoelbe": (.86, .83, .77), "rippe": (.50, .47, .43), "boden_hell": (.72, .70, .65), "metall": (.74, .75, .77),
    "glas_blau": (.16, .24, .55), "glas_rot": (.58, .14, .12), "glas_gold": (.80, .62, .22),
    "samt_rot": (.55, .03, .04), "samt_schwarz": (.05, .05, .05), "marmor": (.90, .88, .84), "marmor_sockel": (.62, .60, .57),
    "lack_hell": (.86, .80, .68), "lack_dunkel": (.05, .03, .03), "leder": (.06, .06, .06), "schirm": (1, .93, .78),
    "schale": (.80, .78, .74), "schale_rippe": (.50, .48, .45),
}
GROUND = 40
MASONRY = ("stein", "hell", "gewoelbe", "boden", "boden_hell")


def read(path):
    """Triangles, their material, and whether they belong to a closed solid (then facing outwards)."""
    points, faces, stuff, name = [], [], [], None
    for line in path.read_text("utf8").splitlines():
        w = line.split()
        if w[:1] == ["usemtl"]:
            name = w[1]
        elif w[:1] == ["v"]:
            points.append([float(x) for x in w[1:4]])
        elif w[:1] == ["f"]:
            i = [int(x.split("/")[0]) - 1 for x in w[1:]]
            for k in range(1, len(i) - 1):
                faces.append((i[0], i[k], i[k + 1])), stuff.append(name)
    points = np.array(points)
    # Corners at the same place are one corner.
    _, same = np.unique(np.round(points, 3), axis=0, return_inverse=True)
    parent = list(range(len(points)))

    def root(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i
    for a, b, c in faces:
        parent[root(a)] = root(b)
        parent[root(b)] = root(c)
    groups = {}
    for k, f in enumerate(faces):
        groups.setdefault(root(f[0]), []).append(k)
    faces, closed = np.array(faces), np.zeros(len(faces), bool)
    for members in groups.values():
        edges = {}
        for k in members:
            f = same[faces[k]].ravel()
            for e in range(3):
                edges.setdefault(tuple(sorted((f[e], f[(e + 1) % 3]))), []).append((k, f[e] < f[(e + 1) % 3]))
        if any(len(v) != 2 for v in edges.values()):
            continue
        # Turn neighbours the same way round, then all of them outwards.
        near = {k: [] for k in members}
        for (a, da), (b, db) in edges.values():
            near[a].append((b, da == db)), near[b].append((a, da == db))
        turned = {}
        for first in members:
            if first in turned:
                continue
            turned[first], todo, part = False, [first], [first]
            while todo:
                a = todo.pop()
                for b, wrong in near[a]:
                    if b not in turned:
                        turned[b] = turned[a] != wrong
                        todo.append(b), part.append(b)
            t = points[faces[part]]
            sign = np.where([turned[k] for k in part], -1, 1)
            t = t - t.mean((0, 1))
            volume = (np.einsum("ij,ij->i", t[:, 0], np.cross(t[:, 1], t[:, 2])) * sign).sum()
            for k, s in zip(part, sign):
                if s * np.sign(volume) < 0:
                    faces[k] = faces[k][::-1]
                closed[k] = True
    # Sides where the surface ends or bends. Side i lies opposite corner i.
    t = points[faces]
    n = unit(np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]))
    sides = {}
    for k, f in enumerate(same[faces].reshape(-1, 3)):
        for i in range(3):
            sides.setdefault(tuple(sorted((f[(i + 1) % 3], f[(i + 2) % 3]))), []).append((k, i))
    edge = np.ones((len(faces), 3), bool)
    for both in sides.values():
        for k, i in both:
            edge[k, i] = not any(j != k and abs(n[j] @ n[k]) > 0.8 for j, _ in both)
    return t, np.array(stuff), closed, edge


def march(solid, at, way, reach):
    """Whether the first `reach` cells from each place along each way are free."""
    free = np.ones(len(at), bool)
    limit = np.array(solid.shape) - 1
    for step in range(reach):
        c = np.floor(at + way * step).astype(int)
        inside = ((c >= 0) & (c <= limit)).all(1)
        free &= ~(solid[tuple(np.clip(c, 0, limit).T)] & inside)
    return free


def stones(side=1024, across=3.6, up=4.0):
    """A tile of coursed stone, as brightness and as relief."""
    rng = np.random.default_rng(3)
    y, x = np.mgrid[0:side, 0:side] / side
    y, x = y * up / 0.5, x * across / 0.9
    row = np.floor(y).astype(int)
    x = x + (row % 2) * 0.5
    column = np.floor(x).astype(int) % 4
    edge = np.minimum(np.minimum(x % 1, 1 - x % 1) * 0.9, np.minimum(y % 1, 1 - y % 1) * 0.5)
    rough = sum(ndimage.zoom(rng.normal(size=(k, k)), side / k, order=1, mode="grid-wrap", grid_mode=True) * w for k, w in ((8, .3), (32, .3), (128, .25), (512, .15)))
    height = np.clip(edge / 0.02, 0, 1) + rough * 0.12
    dy, dx = np.gradient(height)
    bumps = unit(np.stack([-dx * 5, dy * 5, np.ones_like(dx)], 2)) * 0.5 + 0.5
    tone = (0.93 + 0.07 * rng.random((8, 4))[row % 8, column] + rough * 0.035) * (0.72 + 0.28 * np.clip(edge / 0.012, 0, 1))
    return np.repeat(np.clip(tone, 0, 1)[:, :, None], 3, 2), bumps


def smooth(t, n, area):
    """Corner normals: faces that meet at a small angle blend."""
    _, place = np.unique(np.round(t.reshape(-1, 3), 3), axis=0, return_inverse=True)
    place = place.ravel()
    order = np.argsort(place, kind="stable")
    face = np.repeat(np.arange(len(t)), 3)
    start = np.searchsorted(place[order], place)
    size = np.bincount(place)[place]
    out = np.zeros((len(place), 3))
    for k in range(min(size.max(), 40)):
        has = k < size
        other = face[order[np.minimum(start + k, len(order) - 1)]]
        close = has & ((n[other] * n[face]).sum(1) > 0.8)
        out[close] += n[other[close]] * area[other[close], None]
    return unit(out).reshape(-1, 3, 3)


def write_mesh(target, t, stuff, normal, area, floor, openness, choose, turn, finest):
    from pack_mesh import pack_mesh
    stuff, closed = stuff.copy(), np.arange(len(t))
    # Small enough for corners to be darker than the middle of a wall.
    while True:
        long = np.stack([np.linalg.norm(t[:, (i + 1) % 3] - t[:, i], axis=1) for i in range(3)], 1)
        cut = long.max(1) > finest
        if not cut.any():
            break
        side = long[cut].argmax(1)
        k = np.arange(len(side))
        a, b, c = t[cut][k, side], t[cut][k, (side + 1) % 3], t[cut][k, (side + 2) % 3]
        m = (a + b) / 2
        t = np.concatenate([t[~cut], np.stack([a, m, c], 1), np.stack([m, b, c], 1)])
        closed = np.concatenate([closed[~cut], closed[cut], closed[cut]])
    n, keep = choose(closed, t.mean(1))
    for k in range(3):
        # Also keep what is only seen at a corner.
        more, seen = choose(closed, t[:, k] * 0.9 + t.mean(1) * 0.1)
        n[seen & ~keep] = more[seen & ~keep]
        keep |= seen
    t, n, stuff = t[keep], n[keep], stuff[closed[keep]]
    size = np.linalg.norm(np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]), axis=1)
    inner = t * 0.85 + t.mean(1, keepdims=True) * 0.15
    free = openness(inner.reshape(-1, 3), np.repeat(n, 3, 0))
    # One value for all corners at a place that face the same way.
    key = np.concatenate([np.round(t.reshape(-1, 3), 3), np.round(np.repeat(n, 3, 0), 1)], 1)
    _, which = np.unique(key, axis=0, return_inverse=True)
    which = which.ravel()
    free = (np.bincount(which, free) / np.bincount(which))[which].reshape(-1, 3)
    colour = np.array([COLOURS[x] for x in stuff])[:, None, :] * (0.3 + 0.7 * free[:, :, None]) ** (1 / 2.2)
    lit = np.char.startswith(stuff.astype(str), "glas") | (stuff == "schirm")
    colour[lit] = np.array([COLOURS[x] for x in stuff[lit]]).reshape(-1, 1, 3)
    colour = np.concatenate([colour, np.repeat(lit[:, None, None], 3, 1)], 2)
    corner = smooth(t, n, size)
    flat = np.abs(n[:, 2]) > 0.7
    along = np.where((np.abs(n[:, 0]) > np.abs(n[:, 1]))[:, None], t[:, :, 1], t[:, :, 0])
    uv = np.stack([np.where(flat[:, None], t[:, :, 0], along) / 3.6, -np.where(flat[:, None], t[:, :, 1], t[:, :, 2]) / 4.0], 2)
    stone = np.isin(stuff, MASONRY)
    base, bumps = stones()
    # Seen the right way round, in case only one side of a triangle would be drawn.
    wrong = (np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]) * n).sum(1) < 0
    for a in (t, corner, uv, colour):
        a[wrong] = a[wrong][:, ::-1]
    place = turn((t - floor).reshape(-1, 3)).reshape(-1, 3, 3)
    corner = turn(corner.reshape(-1, 3)).reshape(-1, 3, 3)
    parts = [dict(pos=place[stone], nor=corner[stone], uv=uv[stone], colour=colour[stone], base=base, bumps=bumps),
             dict(pos=place[~stone], nor=corner[~stone], colour=colour[~stone])]
    pack_mesh(target, [p for p in parts if len(p["pos"])], most=10**9)


def convert(source, target, count, across, along, start=0.0, outside=False, ground=False):
    rng = np.random.default_rng(1)
    t, stuff, closed, edge = read(source)
    cross = np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0])
    area = np.linalg.norm(cross, axis=1) / 2
    normal = unit(cross)
    lo, hi = t.min((0, 1)), t.max((0, 1))
    middle = lo + (hi - lo) * [across, along, 0]
    # The ground around a building is seen from far away: it gets few splats.
    ground = (stuff == "boden") & (ground > 0)
    if ground.any():
        margin = 1 + 2 * GROUND / (hi - lo)[:2].min()
        centre = (lo + hi) / 2
        t[ground, :, :2] = (t[ground, :, :2] - centre[:2]) * margin + centre[:2]
        area[ground] *= margin**2
        lo, hi = t.min((0, 1)), t.max((0, 1))

    longest = np.stack([np.linalg.norm(t[:, (i + 2) % 3] - t[:, (i + 1) % 3], axis=1) for i in range(3)], 1)
    height = 2 * area[:, None] / np.maximum(longest, 1e-9)

    def spread(k, weight):
        total = np.cumsum(area * weight)
        each = np.sqrt(total[-1] / k / weight)
        f = np.minimum(np.searchsorted(total, (np.arange(k) + rng.random(k)) / k * total[-1]), len(area) - 1)
        # An even sequence within each triangle leaves no holes, as independent picks would.
        i = np.arange(k) - np.searchsorted(f, f)
        a, b = (rng.random(len(area))[f] + i * 0.7548776662) % 1, (rng.random(len(area))[f] + i * 0.5698402910) % 1
        flip = a + b > 1
        a[flip], b[flip] = 1 - a[flip], 1 - b[flip]
        # Discs stay inside edges, which would look frayed otherwise.
        w = np.stack([1 - a - b, a, b], 1)
        for _ in range(2):
            for s in range(3):
                least = np.where(edge[f, s], np.minimum(each[f] * 0.75 / np.maximum(height[f, s], 1e-9), 0.3), 0)
                new = np.maximum(w[:, s], least)
                w *= ((1 - new) / np.maximum(1 - w[:, s], 1e-6))[:, None]
                w[:, s] = new
        return f, (t[f] * w[:, :, None]).sum(1)

    # The room as cells, and which of the empty ones are connected with the camera.
    cell = max((hi - lo).max() / 420, 0.08)
    # Enough points that no cell of a wall is missed.
    f, p = spread(int(area.sum() / cell**2 * 16), np.ones(len(area)))
    solid = np.zeros(np.ceil((hi - lo) / cell).astype(int) + 5, bool)
    solid[tuple(((p - lo) / cell + 2).astype(int).T)] = True
    eye = np.array([middle[0], max(middle[1], lo[1] + start), lo[2] + 1.7])
    parts, _ = ndimage.label(~solid)
    here = tuple(((eye - lo) / cell + 2).astype(int))
    assert parts[here], "the camera stands in something solid"
    open_to = parts == parts[here]
    if outside:
        open_to |= parts == parts[0, 0, 0]
    elif open_to[0, 0, 0]:
        print("  not closed: the outside is kept too")

    def seen(p, n):
        c = np.floor((p + n * cell * 1.8 - lo) / cell + 2).astype(int)
        return open_to[tuple(np.clip(c, 0, np.array(solid.shape) - 1).T)]

    def choose(f, p):
        n = normal[f].copy()
        front, back = seen(p, n), seen(p, -n)
        # A sheet has no outside: show the side that is seen, or the one towards the camera.
        sheet = ~closed[f]
        flip = sheet & (back & (~front | (((eye - p) * n).sum(1) < 0)))
        n[flip] *= -1
        return n, np.where(sheet, front | back, front)

    turn = lambda v: np.stack([v[:, 0], v[:, 2], -v[:, 1]], 1)
    floor = np.array([eye[0], eye[1], lo[2]])

    # Corners within a few metres are darker. Starting well off the surface
    # and never at the same height keeps the grid out of sight.
    def openness(p, n):
        at = (p + n * cell * rng.uniform(2.2, 3.2, (len(p), 1)) - lo) / cell + 2
        return np.mean([march(solid, at, unit(unit(rng.normal(size=p.shape)) + n), max(int(2.5 / cell), 6)) for _ in range(24)], 0)

    if target.suffix == ".mesh":
        return write_mesh(target, t, stuff, normal, area, floor, openness, choose, turn, 1.2 if (hi - lo).max() > 60 else 0.7)

    # Small parts, such as mouldings, get finer splats than the large flat ones.
    size = np.sqrt(area)
    dense = np.clip((np.median(size[area > 0]) * 3 + 0.5) / (size + 0.05), 0.6, 6.0)
    dense[ground] = 0.06
    f, p = spread(200_000, dense)
    kept = choose(f, p)[1].mean()
    f, p = spread(int(count / kept), dense)
    n, keep = choose(f, p)
    f, p, n = f[keep], p[keep], n[keep]
    each = np.sqrt((area * dense).sum() / (count / kept) / dense[f]) * 0.85

    name = stuff[f]
    c = np.array([COLOURS[x] for x in name])
    lit = np.char.startswith(name.astype(str), "glas") | (name == "schirm")
    # No two stones are quite alike.
    stone = np.isin(name, MASONRY)
    flat = np.abs(n[:, 2]) > 0.7
    along_wall = np.where(np.abs(n[:, 0]) > np.abs(n[:, 1]), p[:, 1], p[:, 0])
    row = np.floor(np.where(flat, p[:, 1], p[:, 2]) / 0.5)
    column = np.floor(np.where(flat, p[:, 0], along_wall) / 0.9 + (row % 2) * 0.5)
    own = np.abs(np.sin(row * 12.9898 + column * 78.233) * 43758.5453) % 1
    c = np.where(stone[:, None], c * (0.94 + 0.08 * own[:, None]), c)
    c = np.where(lit[:, None], c, c * (0.3 + 0.7 * openness(p, n)[:, None]) ** (1 / 2.2))
    c = np.clip(c * rng.uniform(0.97, 1.03, (len(c), 1)), 0.02, 1)

    for word in ("glas", "schirm"):
        mine = np.char.startswith(name.astype(str), word)
        if mine.any():
            blobs, k = ndimage.label(np.histogramdd(p[mine], [np.arange(a, b + 1.5, 0.5) for a, b in zip(lo, hi)])[0] > 0, np.ones((3, 3, 3)))
            which = blobs[tuple(((p[mine] - lo) / 0.5).astype(int).T)]
            q, m = turn(p[mine] - floor), turn(n[mine])
            for j in range(1, k + 1):
                w = which == j
                print(f"  {word}: {(each[mine][w] ** 2).sum() / 0.72:.1f} m2 at {q[w].mean(0).round(2)} facing {unit(m[w].mean(0)).round(1)}")
    pack(target, turn(p - floor), turn(n), c, each, np.where(lit, 255, 242))
    print("  bounds", turn(np.array([lo, hi]) - floor).round(2).tolist())


if __name__ == "__main__":
    a = argparse.ArgumentParser()
    a.add_argument("source", type=Path), a.add_argument("target", type=Path), a.add_argument("splats", type=int)
    a.add_argument("across", type=float), a.add_argument("along", type=float)
    a.add_argument("--start", type=float, default=0.0), a.add_argument("--outside", action="store_true"), a.add_argument("--ground", action="store_true")
    a = a.parse_args()
    convert(a.source, a.target, a.splats, a.across, a.along, a.start, a.outside, a.ground)
