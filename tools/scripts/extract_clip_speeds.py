"""character area: how fast each baked clip's feet move over the ground, for datagen (animator.ron `clips`).

Output: ignored/re/character/clip_speeds.json
Usage:  python3 -I -B tools/scripts/extract_clip_speeds.py [bake output dir]
Reads the Unity bake (docs/port/character.md §5; default ignored/unity-bake-output). The clips play in
place, so a foot standing on the ground slides backwards under the body at the speed the character
walks. Per foot: the frames where the ankle is within 3 cm of its lowest point (stance), the mean
horizontal speed of the ankle over those frames; the clip's speed is the mean of both feet, in metres
per second at the prefab's 0.95 scale. Clips whose ankles do not move report 0.
"""
import json, math, os, struct, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BAKE = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "ignored/unity-bake-output")
OUT = os.path.join(ROOT, "ignored/re/character/clip_speeds.json")
STANCE = 0.03


def qmul(a, b):
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz)


def qrot(q, v):
    x, y, z, w = qmul(qmul(q, (v[0], v[1], v[2], 0.0)), (-q[0], -q[1], -q[2], q[3]))
    return (x, y, z)


bake = json.load(open(os.path.join(BAKE, "character.json")))
nodes = bake["nodes"]
n = len(nodes)
scale = bake["player_scale"]
scale = scale[0] if isinstance(scale, list) else scale
feet = [i for i, nd in enumerate(nodes) if nd["name"] in ("Ankle_L", "Ankle_R")]
assert len(feet) == 2, "no Ankle_L/Ankle_R in the bake"


def chain(i):
    out = []
    while i > 0:
        out.append(i)
        i = nodes[i]["parent"]
    return out[::-1]


chains = [chain(f) for f in feet]
speeds = {}
for clip in bake["clips"]:
    frames = clip["frames"]
    raw = open(os.path.join(BAKE, clip["data"]), "rb").read()
    times = struct.unpack_from(f"<{frames}f", raw, 0)
    pose = struct.unpack_from(f"<{frames * n * 10}f", raw, frames * 4)
    tracks = []
    for ch in chains:
        track = []
        for f in range(frames):
            pos, rot = (0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 1.0)
            for i in ch:  # rig space: node 0 (the rig) stays at rest and is left out
                o = (f * n + i) * 10
                p = qrot(rot, pose[o:o + 3])
                pos = (pos[0] + p[0], pos[1] + p[1], pos[2] + p[2])
                rot = qmul(rot, pose[o + 3:o + 7])
            track.append(pos)
        tracks.append(track)
    per_foot = []
    for track in tracks:
        low = min(p[1] for p in track)
        v = [math.hypot(track[f + 1][0] - track[f][0], track[f + 1][2] - track[f][2]) / (times[f + 1] - times[f])
             for f in range(frames - 1)
             if track[f][1] < low + STANCE and track[f + 1][1] < low + STANCE and times[f + 1] > times[f]]
        per_foot.append(sum(v) / len(v) if v else 0.0)
    speeds[clip["name"]] = round(scale * sum(per_foot) / 2, 3)

os.makedirs(os.path.dirname(OUT), exist_ok=True)
json.dump({"source": os.path.relpath(BAKE, ROOT), "clips": [
    {"name": c["name"], "length": round(c["length"], 4), "loop": c["loop"], "ground_speed": speeds[c["name"]]}
    for c in bake["clips"]]}, open(OUT, "w"), indent=1)
for k in ("IdleUnarmed", "WalkForward", "RunningUnarmed", "SprintUnarmed", "E", "W", "S", "NE", "AimedWalk",
          "AimedRunForward_Back", "Crouch_Walk", "AimedCrouchWalk"):
    print(k, speeds[k])
