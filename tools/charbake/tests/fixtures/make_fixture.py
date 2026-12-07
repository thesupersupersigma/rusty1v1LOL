"""Writes tests/fixtures/mini/ and mini_skin/: made-up bake outputs (format 1) for the charbake tests: a
character with clips and a skin without (it binds to the first one). Nothing here comes from the game. Usage: python3 -I -B tools/charbake/tests/fixtures/make_fixture.py
"""
import json, math, struct, zlib
from pathlib import Path

OUT = Path(__file__).resolve().parent / "mini"
IDENTITY = [0.0, 0.0, 0.0, 1.0]
ONE = [1.0, 1.0, 1.0]


def floats(name, values):
    (OUT / name).write_bytes(struct.pack(f"<{len(values)}f", *values))
    return name


def flat(rows):
    return [v for row in rows for v in row]


def png(name, pixels):  # 2x2 RGBA
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    raw = b"".join(b"\0" + bytes(flat(pixels[r : r + 2])) for r in (0, 2))
    (OUT / name).write_bytes(
        b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def node(name, parent, position, scale=ONE):
    return {"name": name, "parent": parent, "position": position, "rotation": IDENTITY, "scale": scale}


NODES = [
    node("Rig", -1, [0.0, 0.0, 0.0]),
    node("Root", 0, [0.0, 0.0, 0.0]),
    node("Hips", 1, [0.1, 1.0, 0.2]),
    node("Arm", 2, [0.5, 0.2, 0.0]),
    node("Face", 3, [0.0, 0.1, -0.3], [2.0, 2.0, 2.0]),
]


def bind_pose(x, y, z):  # inverse of a pure translation, row-major
    return [1, 0, 0, -x, 0, 1, 0, -y, 0, 0, 1, -z, 0, 0, 0, 1]


def clip(name, file, length, loop, times, changes, root_z=lambda k: 0.0):
    """changes(k) -> {node index: (position, rotation)} for frame k; other nodes stay at rest."""
    pose = []
    for k in range(len(times)):
        moved = changes(k)
        for i, n in enumerate(NODES):
            position, rotation = moved.get(i, (n["position"], n["rotation"]))
            pose += list(position) + list(rotation) + list(n["scale"])
    root = flat([[0.0, 0.0, root_z(k)] + IDENTITY for k in range(len(times))])
    return {"name": name, "clip_name": name, "length": length, "frame_rate": 30.0, "loop": loop, "human": True,
            "frames": len(times), "root_motion": root_z(len(times) - 1) != 0.0, "animated_nodes": len(changes(0)),
            "data": floats(file, times + pose + root)}


def turn(k):
    half = math.radians(15.0 * k)  # Hips: 0, 30, 60, 90 degrees about Y
    q = [0.0, math.sin(half), 0.0, math.cos(half)]
    if k == 2:
        q = [-v for v in q]  # the same rotation with the other sign
    return {2: ([0.1 + 0.1 * k, 1.0, 0.2], q), 3: ([0.5, 0.2, 0.0], [0.5, 0.5, 0.5, 0.5])}


def main():
    (OUT / "textures").mkdir(parents=True, exist_ok=True)
    png("textures/checker.png", [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]])
    quad = {
        "name": "body", "skinned": True, "node": -1, "vertex_count": 4,
        "positions": floats("mesh0_positions.bin", flat([[1, 0, 0], [0, 1, 0], [0, 0, 1], [1, 1, 0]])),
        "normals": floats("mesh0_normals.bin", flat([[1, 0, 0], [0, 1, 0], [0, 0, 1], [0.6, 0.8, 0]])),
        "tangents": floats("mesh0_tangents.bin", flat([[0, 0, 1, 1], [1, 0, 0, -1], [0, 1, 0, 1], [0, 0, 1, 1]])),
        "uvs": floats("mesh0_uvs.bin", flat([[0, 0], [1, 0], [0.25, 0.75], [1, 1]])),
        "joints": [2, 3],
        "bind_poses": floats("mesh0_bindposes.bin", bind_pose(0.1, 1.0, 0.2) + bind_pose(0.6, 1.2, 0.2)),
        "bone_indices": "mesh0_boneindices.bin",
        # The last vertex weighs 1.2 in total (to be renormalised) and names a joint with weight 0.
        "bone_weights": floats("mesh0_boneweights.bin", flat([[1, 0, 0, 0], [1, 0, 0, 0], [0.25, 0.75, 0, 0], [0.6, 0.6, 0, 0]])),
        "submeshes": [{"material": 0, "index_count": 6, "indices": "mesh0_sub0.bin"}],
    }
    (OUT / quad["bone_indices"]).write_bytes(struct.pack("<16H", 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 0))
    (OUT / "mesh0_sub0.bin").write_bytes(struct.pack("<6I", 0, 1, 2, 1, 3, 2))
    face = {
        "name": "face", "skinned": False, "node": 4, "vertex_count": 3,
        "positions": floats("mesh1_positions.bin", flat([[0, 0, 0], [0.1, 0, 0], [0, 0.1, 0]])),
        "normals": floats("mesh1_normals.bin", flat([[0, 0, -1]] * 3)),
        "tangents": "", "uvs": floats("mesh1_uvs.bin", flat([[0, 0], [1, 0], [0, 1]])),
        "joints": [], "bind_poses": "", "bone_indices": "", "bone_weights": "",
        "submeshes": [{"material": 1, "index_count": 3, "indices": "mesh1_sub0.bin"}],
    }
    (OUT / "mesh1_sub0.bin").write_bytes(struct.pack("<3I", 0, 1, 2))
    bake = {
        "format_version": 1, "unity_version": "fixture", "fps": 30, "character": "Dummy",
        "player_scale": [0.95, 0.95, 0.95], "nodes": NODES,
        "materials": [
            {"name": "body", "base_color": [1.0, 0.5, 0.25, 1.0], "base_texture": "textures/checker.png", "alpha_blend": False,
             "textures": [{"property": "_BaseMap", "file": "textures/checker.png", "scale": [1, 1], "offset": [0, 0]}]},
            {"name": "face", "base_color": [1.0, 1.0, 1.0, 1.0], "base_texture": "", "alpha_blend": True, "textures": []},
        ],
        "meshes": [quad, face],
        "clips": [
            clip("idle", "clip000.bin", 0.05, True, [0.0, 1 / 30, 0.05], lambda k: {}),
            clip("turn", "clip001.bin", 0.1, False, [0.0, 1 / 30, 2 / 30, 0.1], turn, lambda k: 0.1 * k),
        ],
    }
    (OUT / "character.json").write_text(json.dumps(bake, indent=1) + "\n", newline="\n")


def skin():
    """A skin of the character above: the same Root/Hips/Arm joints, two sockets, one body, no clips."""
    global OUT
    OUT = OUT.parent / "mini_skin"
    (OUT / "textures").mkdir(parents=True, exist_ok=True)
    png("textures/checker.png", [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]])
    nodes = NODES[:4] + [node("defaultHandler", 3, [0.0, 0.0, 0.1]), node("LHandHolder", 3, [0.0, 0.0, -0.1])]
    body = {
        "name": "body", "skinned": True, "node": -1, "vertex_count": 3,
        "positions": floats("body_pos.bin", flat([[1, 0, 0], [0, 1, 0], [0, 0, 1]])),
        "normals": floats("body_nrm.bin", flat([[1, 0, 0], [0, 1, 0], [0, 0, 1]])),
        "tangents": "", "uvs": floats("body_uv.bin", flat([[0, 0], [1, 0], [0, 1]])),
        "joints": [2, 3],
        "bind_poses": floats("body_bind.bin", bind_pose(0.1, 1.0, 0.2) + bind_pose(0.6, 1.2, 0.2)),
        "bone_indices": "body_bi.bin", "bone_weights": floats("body_bw.bin", flat([[1, 0, 0, 0], [0.5, 0.5, 0, 0], [0, 1, 0, 0]])),
        "submeshes": [{"material": 0, "index_count": 3, "indices": "body_idx.bin"}],
    }
    (OUT / "body_bi.bin").write_bytes(struct.pack("<12H", 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0))
    (OUT / "body_idx.bin").write_bytes(struct.pack("<3I", 0, 1, 2))
    props = {"_Cull": 0.0, "_HColor": [0.75, 0.5, 0.5, 1.0], "_RampThreshold": 0.5}
    bake = {
        "format_version": 1, "unity_version": "fixture", "fps": 30, "character": "Dummy",
        "player_scale": [0.95, 0.95, 0.95], "nodes": nodes,
        "materials": [{"name": "skin", "base_color": [1.0, 0.5, 0.25, 1.0], "base_texture": "textures/checker.png",
                       "alpha_blend": False, "shader": "PlayerToonShader", "props": props, "textures": []}],
        "meshes": [body], "clips": [],
    }
    (OUT / "character.json").write_text(json.dumps(bake, indent=1) + "\n", newline="\n")


main()
skin()
