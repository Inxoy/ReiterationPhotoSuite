"""Turns a Microsoft Rocketbox avatar into a .spz and its skeleton for assets/people/.

    python avatar_to_splat.py Female_Adult_11.fbx woman.spz [splats]

The textures must lie beside the .fbx. Writes woman.joints next to the .spz:
the 22 joints of src/splat/rig.rs, one per line, in metres. Heads get finer
splats than the rest.
"""
import re, struct, sys, zlib
from pathlib import Path
import numpy as np
from PIL import Image
from mesh_to_splat import unit, write

ARRAYS = {"f": "<f4", "d": "<f8", "l": "<i8", "i": "<i4", "b": "i1"}
SINGLE = {"Y": "<h", "C": "<b", "I": "<i", "F": "<f", "D": "<d", "L": "<q"}
JOINTS = ["Pelvis", "Spine1", "Spine2", "Neck", "Head", "L UpperArm", "L Forearm", "L Hand", "R UpperArm", "R Forearm", "R Hand",
          "L Thigh", "L Calf", "L Foot", "R Thigh", "R Calf", "R Foot", None, "L Finger22", "R Finger22", "L Toe0", "R Toe0"]


def read_fbx(path):
    """The file as nested (name, values, children)."""
    d = path.read_bytes()
    assert d[:18] == b"Kaydara FBX Binary", "only binary FBX files"
    wide = struct.unpack_from("<I", d, 23)[0] >= 7500

    def node(o):
        end, count, _ = struct.unpack_from("<QQQ" if wide else "<III", d, o)
        o += 24 if wide else 12
        name = d[o + 1:o + 1 + d[o]].decode()
        o += 1 + d[o]
        if end == 0:
            return None, o
        values, inside = [], []
        for _ in range(count):
            t = chr(d[o])
            o += 1
            if t in SINGLE:
                values.append(struct.unpack_from(SINGLE[t], d, o)[0])
                o += struct.calcsize(SINGLE[t])
            elif t in ARRAYS:
                _, packed, size = struct.unpack_from("<III", d, o)
                raw = d[o + 12:o + 12 + size]
                values.append(np.frombuffer(zlib.decompress(raw) if packed else raw, ARRAYS[t]))
                o += 12 + size
            else:
                size = struct.unpack_from("<I", d, o)[0]
                values.append(d[o + 4:o + 4 + size])
                o += 4 + size
        while o < end:
            child, o = node(o)
            if child is None:
                break
            inside.append(child)
        return (name, values, inside), end

    o, top = 27, []
    while True:
        n, o = node(o)
        if n is None:
            return ("", [], top)
        top.append(n)


def every(n, name):
    return [k for k in n[2] if k[0] == name]


def first(n, *names):
    for name in names:
        n = every(n, name)[0]
    return n


def main(source, target, count):
    top = read_fbx(source)
    objects = first(top, "Objects")
    names = {m[1][0]: m[1][1].split(b"\0")[0].decode() for m in objects[2] if len(m[1]) > 1 and isinstance(m[1][1], bytes)}
    where = {names[first(n, "Node")[1][0]]: first(n, "Matrix")[1][0].reshape(4, 4).T for n in every(first(objects, "Pose"), "PoseNode")}

    mesh = max(every(objects, "Geometry"), key=lambda g: len(first(g, "Vertices")[1][0]) if every(g, "Vertices") else 0)
    links = [c[1][1:3] for c in every(first(top, "Connections"), "C")]
    model = next(b for a, b in links if a == mesh[1][0])
    skins = [names[a] for a, b in links if b == model and a in {m[1][0] for m in every(objects, "Material")}]
    corners = first(mesh, "PolygonVertexIndex")[1][0]
    assert (corners[2::3] < 0).all() and (corners[0::3] >= 0).all(), "expected only triangles"
    corners = np.where(corners < 0, ~corners, corners)
    place = where.get(names[model], np.eye(4))
    # Some meshes are stored away from their own origin.
    settings = first(next(m for m in every(objects, "Model") if m[1][0] == model), "Properties70")
    offset = next((p[1][4:7] for p in settings[2] if p[1][0] == b"GeometricTranslation"), [0, 0, 0])
    points = (first(mesh, "Vertices")[1][0].reshape(-1, 3) + offset) @ place[:3, :3].T + place[:3, 3]
    pos = points[corners].reshape(-1, 3, 3) / 100
    nor = unit(first(mesh, "LayerElementNormal", "Normals")[1][0].reshape(-1, 3) @ np.linalg.inv(place[:3, :3])).reshape(-1, 3, 3)
    layer = first(mesh, "LayerElementUV")
    uv = first(layer, "UV")[1][0].reshape(-1, 2)[first(layer, "UVIndex")[1][0]].reshape(-1, 3, 2) * [1, -1] + [0, 1]
    skin = first(mesh, "LayerElementMaterial", "Materials")[1][0]
    skin = np.resize(skin, len(pos))

    head = where["Bip01 Head"][:3, 3] / 100
    neck = where["Bip01 Neck"][:3, 3] / 100
    parts, detail = [], []
    for i, name in enumerate(skins):
        # Some have variants of a texture: x_a_head beside x_head_color_a.
        stem = re.sub(r"_[a-z]_(head|body)", r"_\1", name.lower())
        find = lambda kind: next(iter(sorted(source.parent.glob(f"{stem}_{kind}*.tga"))), None)
        color = Image.open(find("color"))
        base = np.asarray(color.convert("RGB"), np.float32) / 255
        cut = np.asarray(color.getchannel("A"), np.float32) / 255 if "opacity" in name.lower() and "A" in color.getbands() else None
        bumps = find("normal")
        bumps = np.asarray(Image.open(bumps).convert("RGB"), np.float32) / 255 if bumps else None
        # Only splats need the head apart.
        for near in [None] if target.suffix == ".mesh" else [False, True]:
            use = (skin == i) & (near is None or (pos[:, :, 1].mean(1) > neck[1]) == near)
            if use.any():
                parts.append((pos[use], nor[use], uv[use], base, cut, bumps))
                detail.append(5.0 if near else 1.0)
    moved = write(parts, target, count, detail)

    if target.suffix == ".mesh":
        return
    joints = [None if j is None else where[f"Bip01 {j}"][:3, 3] / 100 for j in JOINTS]
    joints[17] = np.array([head[0], pos[:, :, 1].max() - 0.01, head[2]])
    target.with_suffix(".joints").write_text("".join("%.4f %.4f %.4f\n" % tuple(j + moved) for j in joints), newline="\n")


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3]) if len(sys.argv) > 3 else 90_000)
