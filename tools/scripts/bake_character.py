"""character area: the character bake without Unity, the same files Rusty1v1Bake.cs writes in the editor.

Reads (read-only) the AssetRipper export: Resources/PolyPlayer.prefab (the QUICK rig), Avatar/QuickAvatar.asset,
AnimatorController/PlayerAnimator.controller and the clips, meshes, materials and textures they name.
Output: character.json, mesh*.bin, clip*.bin, textures/, bake_log.txt (docs/port/character.md section 5).
Usage:  target/venv/bin/python -I -B tools/scripts/bake_character.py [output dir, default ignored/unity-bake-output]
        ... bake_character.py <bake dir> --check <other bake dir>   compare two bakes, write nothing
        ... bake_character.py --test                                self-check, needs no game files
"""
import json, math, os, re, shutil, struct, sys
from bisect import bisect_right
from glob import glob
from multiprocessing import Pool

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from player_yaml import EXP, ROOT, load_docs

ASSETS = EXP + "/Assets"
OUT = os.path.join(ROOT, "ignored/unity-bake-output")
RIG = "QUICK"
RENDERERS = ["SM_Chr_Quick_01", "Root/Hips/Spine_01/Spine_02/Spine_03/Neck/Head/SM_Chr_QuickFace_01"]
FPS = 30

# Unity's humanoid system: the bones in m_HumanBoneIndex order, and what each muscle turns. A bone's muscles
# are listed for its axes z, y, x (x is the twist); "" where the bone has no muscle for that axis.
BONES = ("Hips,Left Upper Leg,Right Upper Leg,Left Lower Leg,Right Lower Leg,Left Foot,Right Foot,Spine,Chest,UpperChest,Neck,Head,"
         "Left Shoulder,Right Shoulder,Left Arm,Right Arm,Left Forearm,Right Forearm,Left Hand,Right Hand,Left Toes,Right Toes").split(",")
SPINE, NECK = ("Front-Back", "Left-Right", "Twist Left-Right"), ("Nod Down-Up", "Tilt Left-Right", "Turn Left-Right")
MUSCLES = {"Spine": SPINE, "Chest": SPINE, "UpperChest": SPINE, "Neck": NECK, "Head": NECK}
LIMB_MUSCLES = {"Upper Leg": ("Front-Back", "In-Out", "Twist In-Out"), "Lower Leg": ("Stretch", "", "Twist In-Out"),
                "Foot": ("Up-Down", "Twist In-Out"), "Toes": ("Up-Down",), "Shoulder": ("Down-Up", "Front-Back"),
                "Arm": ("Down-Up", "Front-Back", "Twist In-Out"), "Forearm": ("Stretch", "", "Twist In-Out"), "Hand": ("Down-Up", "In-Out")}
FINGERS = ("Thumb", "Index", "Middle", "Ring", "Little")
# Part of a limb bone's twist goes to the next bone: (bone, next bone, the avatar's setting).
TWISTS = [("Forearm", "Hand", "m_ForeArmTwist"), ("Arm", "Forearm", "m_ArmTwist"),
          ("Lower Leg", "Foot", "m_LegTwist"), ("Upper Leg", "Lower Leg", "m_UpperLegTwist")]
# Where Unity puts each bone's mass: the mean of these joints. The left forearm's is Unity's own slip.
MASS_AT = {"Hips": ("Left Upper Leg", "Right Upper Leg", "Spine"), "Spine": ("Spine", "Chest"), "Chest": ("Chest", "UpperChest"),
           "UpperChest": ("UpperChest", "Neck", "Left Shoulder", "Right Shoulder"), "Neck": ("Neck", "Head"), "Head": ("Head",),
           "Left Upper Leg": ("Left Upper Leg", "Left Lower Leg"), "Right Upper Leg": ("Right Upper Leg", "Right Lower Leg"),
           "Left Lower Leg": ("Left Lower Leg", "Left Foot"), "Right Lower Leg": ("Right Lower Leg", "Right Foot"),
           "Left Foot": ("Left Foot",), "Right Foot": ("Right Foot",), "Left Toes": ("Left Toes",), "Right Toes": ("Right Toes",),
           "Left Shoulder": ("Left Shoulder", "Left Arm"), "Right Shoulder": ("Right Shoulder", "Right Arm"),
           "Left Arm": ("Left Arm", "Left Forearm"), "Right Arm": ("Right Arm", "Right Forearm"),
           "Left Forearm": ("Left Arm", "Left Hand"), "Right Forearm": ("Right Forearm", "Right Hand"),
           "Left Hand": ("Left Hand",), "Right Hand": ("Right Hand",)}


def f32(x):
    return struct.unpack("<f", struct.pack("<f", x))[0]


def vec(d, keys="xyz"):
    return tuple(f32(d[k]) for k in keys)


def ints(text):
    return struct.unpack(f"<{len(text) // 8}i", bytes.fromhex(text))


# ---- rotations (x, y, z, w) and rigid transforms (position, rotation) -------------------------------
def add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def unit(v):
    length = math.sqrt(sum(x * x for x in v))
    return tuple(x / length for x in v)


def qmul(a, b):
    (ax, ay, az, aw), (bx, by, bz, bw) = a, b
    return (aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz)


def conj(q):
    return (-q[0], -q[1], -q[2], q[3])


def qrot(q, v):
    (x, y, z), (qx, qy, qz, qw) = v, q
    tx, ty, tz = 2 * (qy * z - qz * y), 2 * (qz * x - qx * z), 2 * (qx * y - qy * x)
    return (x + qw * tx + (qy * tz - qz * ty), y + qw * ty + (qz * tx - qx * tz), z + qw * tz + (qx * ty - qy * tx))


def xmul(a, b):
    return (add(a[0], qrot(a[1], b[0])), qmul(a[1], b[1]))


def xinv(a):
    q = conj(a[1])
    return (qrot(q, (-a[0][0], -a[0][1], -a[0][2])), q)


def xlerp(x, w):
    """The fraction w of the transform x."""
    (p, q), sign = x, math.copysign(1, x[1][3])
    return (tuple(v * w for v in p), unit((q[0] * sign * w, q[1] * sign * w, q[2] * sign * w, 1 - w + q[3] * sign * w)))


def yaw(q):
    return unit((0, q[1], 0, q[3]))


def turn_y(degrees):
    return (0, math.sin(math.radians(degrees) / 2), 0, math.cos(math.radians(degrees) / 2))


def from_axes(x, y, z):
    """The rotation with these columns. Unity leaves x and z a little short of length 1, and that shifts the result."""
    d = (x[0] - y[1] - z[2], y[1] - x[0] - z[2], z[2] - x[0] - y[1], x[0] + y[1] + z[2])
    i = d.index(max(d))
    return unit(((1 + d[0], x[1] + y[0], x[2] + z[0], y[2] - z[1]), (x[1] + y[0], 1 + d[1], y[2] + z[1], z[0] - x[2]),
                 (x[2] + z[0], y[2] + z[1], 1 + d[2], x[1] - y[0]), (y[2] - z[1], z[0] - x[2], x[1] - y[0], 1 + d[3]))[i])


# ---- curves -----------------------------------------------------------------------------------------
def curve(keys, rate):
    """keys: [(time, value, in slope, out slope)] -> f(time). A curve with a key on every frame is stored by the
    editor as plain samples and read back linearly; any other is a cubic per segment."""
    times, dense = [k[0] for k in keys], len(keys) == round(keys[-1][0] * rate) + 1

    def at(t):
        if t >= times[-1]:
            return keys[-1][1]
        i = max(bisect_right(times, t) - 1, 0)
        (t0, v0, _, m0), (t1, v1, m1, _) = keys[i], keys[i + 1]
        if t <= t0 or math.isinf(m0) or math.isinf(m1):
            return v0
        dt, dv, u = t1 - t0, v1 - v0, t - t0
        if dense:
            return v0 + dv * (u / dt)
        return (((m0 + m1 - 2 * dv / dt) * u / dt + 3 * dv / dt - 2 * m0 - m1) * u / dt + m0) * u + v0
    return at if len(keys) > 1 else lambda t: keys[0][1]


class Clip:
    def __init__(self, name):
        d = next(x["data"] for x in load_docs(f"{ASSETS}/AnimationClip/{name}.anim") if x["type"] == "AnimationClip")
        self.name, self.clip_name, self.rate, self.set = name, str(d["m_Name"]), d["m_SampleRate"], d["m_AnimationClipSettings"]
        self.motion = d["m_HasMotionFloatCurves"]
        keys = {c["attribute"]: [tuple(f32(float(str(k[f]).replace("Infinity", "inf"))) for f in ("time", "value", "inSlope", "outSlope"))
                                 for k in c["curve"]["m_Curve"]] for c in d["m_FloatCurves"]}
        self.curves = {a: curve(k, self.rate) for a, k in keys.items()}
        self.length = max(k[-1][0] for k in keys.values())
        if self.set["m_Mirror"] or self.set["m_CycleOffset"] or self.set["m_StartTime"]:
            raise SystemExit(f"{name}: mirror, cycle offset and start time are not handled")

    def get(self, names, t):
        return tuple(self.curves[n](t) if n in self.curves else 0.0 for n in names)

    def transform(self, what, t, scale):
        """RootT/RootQ, LeftFootT/Q ...: positions are in units of the avatar's human scale."""
        return (tuple(v * scale for v in self.get([f"{what}T.{a}" for a in "xyz"], t)), unit(self.get([f"{what}Q.{a}" for a in "xyzw"], t)))


# ---- the avatar ------------------------------------------------------------------------------------
class Avatar:
    def __init__(self, path):
        d = load_docs(path)[0]["data"]
        tos, a = d["m_TOS"], d["m_Avatar"]
        h = a["m_Human"]["data"]
        skeleton = h["m_Skeleton"]["data"]
        bones, hands = ints(h["m_HumanBoneIndex"]), [ints(h[k]["data"]["m_HandBoneIndex"]) for k in ("m_LeftHand", "m_RightHand")]
        if h["m_HasTDoF"] or min(bones[:len(BONES)] + hands[0] + hands[1]) < 0:
            raise SystemExit(f"{path}: needs every bone but the eyes and the jaw, and no translation DoF")
        self.bone = dict(zip(BONES, bones))
        self.parent = [n["m_ParentId"] for n in skeleton["m_Node"]]
        self.path = [tos[str(i & 0xFFFFFFFF)] for i in ints(skeleton["m_ID"])]
        # The human skeleton is in metres; the bones below the hips are in units of the rig's Root.
        self.local = [(vec(x["t"]), unit(vec(x["q"], "xyzw"))) for x in h["m_SkeletonPose"]["data"]["m_X"]]
        root = a["m_DefaultPose"]["data"]["m_X"][ints(a["m_HumanSkeletonIndexArray"])[0]]
        self.root, self.size = (vec(root["t"]), vec(root["q"], "xyzw")), f32(root["s"]["x"])
        self.scale, self.mass = f32(h["m_Scale"]), dict(zip(BONES, map(f32, h["m_HumanBoneMass"])))
        self.rest = vec(h["m_RootX"]["q"], "xyzw")
        self.axes = {}
        for i, n in enumerate(skeleton["m_Node"]):
            if n["m_AxesId"] >= 0:
                x = skeleton["m_AxesArray"][n["m_AxesId"]]
                self.axes[i] = (vec(x["m_PreQ"], "xyzw"), conj(vec(x["m_PostQ"], "xyzw")),
                                [(f32(x["m_Limit"]["m_Max"][k]) * x["m_Sgn"][k], -f32(x["m_Limit"]["m_Min"][k]) * x["m_Sgn"][k]) for k in "xyz"])
        self.muscles = {self.bone[b]: [f"{b} {m}" for m in ms] for b, ms in MUSCLES.items()}
        for side, hand in zip(("Left", "Right"), hands):
            for b, ms in LIMB_MUSCLES.items():
                self.muscles[self.bone[f"{side} {b}"]] = [m and f"{side} {b} {m}" for m in ms]
            for f, finger in enumerate(FINGERS):
                for k in range(3):
                    self.muscles[hand[f * 3 + k]] = [f"{side}Hand.{finger}.{k + 1} Stretched"] + [f"{side}Hand.{finger}.Spread"] * (k == 0)
        self.twists = [(self.bone[f"{s} {a_}"], self.bone[f"{s} {b}"], f32(h[w])) for s in ("Left", "Right") for a_, b, w in TWISTS]
        # What the body's place depends on: the bones with a mass and what is above them.
        need = set(self.bone.values())
        for i in reversed(range(len(self.parent))):
            if i in need:
                need.add(self.parent[i])
        self.chain = sorted(need - {-1, 0})
        self.weight = {}
        for b, joints in MASS_AT.items():
            for j in joints:
                self.weight[self.bone[j]] = self.weight.get(self.bone[j], 0) + self.mass[b] / len(joints)

    def turn(self, bone, angles):
        """The local rotation of a bone for its (twist, swing y, swing z) angles."""
        x, y, z = (math.tan(v / 2) for v in angles)
        swing_twist = (x, y + z * x, z - y * x, 1.0)  # (0, y, z, 1) * (x, 0, 0, 1)
        pre, post, _ = self.axes[bone]
        return unit(qmul(qmul(pre, swing_twist), post))

    def pose(self, clip, t):
        """[(position, rotation)] per human bone with the body's place in clip space, hips in units of the rig."""
        turn, angles = [x[1] for x in self.local], {}
        for bone, names in self.muscles.items():
            m = (clip.get(names, t) + (0.0, 0.0))[2::-1]
            angles[bone] = [v * (hi if v >= 0 else lo) for v, (hi, lo) in zip(m, self.axes[bone][2])]
            turn[bone] = self.turn(bone, angles[bone])
        for bone, child, keep in self.twists:  # forearm before arm: the arm's share is not passed on to the hand
            x, y, z = angles[bone]
            part = self.turn(bone, (x * keep, y, z))
            turn[child] = qmul(qmul(conj(part), turn[bone]), turn[child])
            turn[bone] = part
        at = {0: ((0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 1.0))}
        for i in self.chain:
            p, q = at[self.parent[i]]
            s = 1.0 if i == 1 else self.size
            at[i] = (add(p, qrot(q, tuple(v * s for v in self.local[i][0]))), qmul(q, turn[i]))
        centre = tuple(sum(w * at[i][0][k] for i, w in self.weight.items()) for k in range(3))
        la, ra, ll, rl = (at[self.bone[b]][0] for b in ("Left Arm", "Right Arm", "Left Upper Leg", "Right Upper Leg"))
        up = unit(sub(add(la, ra), add(ll, rl)))
        front = cross(unit(add(sub(ra, la), sub(rl, ll))), up)
        body = (centre, qmul(from_axes(cross(up, front), up, front), conj(self.rest)))
        return turn, xmul(xinv(body), at[1])


def root_motion(clip, scale):
    """f(time) -> (the rig's transform, the body's transform in the rig), by the clip's import settings."""
    s = clip.set
    baked = {"q": s["m_LoopBlendOrientation"], "y": s["m_LoopBlendPositionY"], "xz": s["m_LoopBlendPositionXZ"]}
    if (s["m_KeepOriginalOrientation"] and not baked["q"]) or (s["m_KeepOriginalPositionXZ"] and not baked["xz"]):
        raise SystemExit(f"{clip.name}: 'original' root rotation or XZ without 'bake into pose' is not handled")
    offset, level = turn_y(s["m_OrientationOffsetY"]), f32(s["m_Level"]) * scale
    body = lambda t: clip.transform("Root", t, scale)
    (x0, y0, z0), q0 = body(0.0)
    if s["m_KeepOriginalPositionY"]:
        floor = 0.0
    elif s["m_HeightFromFeet"]:
        floor = min(xmul(body(0.0), clip.transform(foot, 0.0, scale))[0][1] for foot in ("LeftFoot", "RightFoot"))
    else:
        floor = y0

    def rig(x):
        (px, py, pz), q = x
        if clip.motion:  # shortcut: a clip with its own Motion curves keeps the rig there; the game's one has it at 0
            return ((0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 1.0))
        if baked["xz"]:
            px, pz = (0.0, 0.0) if s["m_KeepOriginalPositionXZ"] else (x0, z0)
        facing = ((0.0, 0.0, 0.0, 1.0) if s["m_KeepOriginalOrientation"] else yaw(q0)) if baked["q"] else yaw(q)
        return ((px, floor + level + (0.0 if baked["y"] else py - y0), pz), qmul(facing, offset))

    inside = lambda x: xmul(xinv(rig(x)), x)
    loop = xmul(xinv(inside(body(f32(s["m_StopTime"])))), inside(body(0.0))) if s["m_LoopBlend"] else None

    def at(t):
        x = body(t)
        # The loop blend closes the gap between the last and the first pose; the editor's sampling weighs it by
        # the second's fraction of the time, not by the share of the clip.
        return rig(x), xmul(inside(x), xlerp(loop, t % 1.0)) if loop else inside(x)
    return at


def sample_times(length):
    if length <= 0.0001:
        return [0.0]
    times, end = [], f32(length - f32(0.0001))
    while f32(len(times) / FPS) < end:
        times.append(f32(len(times) / FPS))
    return times + [length]


def angle(a, b):
    """UnityEngine.Quaternion.Angle in degrees, its dot product in f32 (near 0 that decides an angle's last 0.002 degrees)."""
    d = 0.0
    for x, y in zip(a, b):
        d = f32(d + f32(f32(x) * f32(y)))
    d = min(abs(d), 1.0)
    return 0.0 if d > f32(1 - 1e-6) else f32(math.degrees(math.acos(d)) * 2)


def bake_clip(job):
    """Writes one clip's file; returns its entry in character.json and its line in the log."""
    number, name, avatar, nodes, paths, out = job
    clip = Clip(name)
    node = [paths.index(p) if p in paths else None for p in avatar.path]
    times, place = sample_times(clip.length), root_motion(clip, avatar.scale)
    rest = [n["position"] + n["rotation"] + n["scale"] for n in nodes]
    pose, root, first, animated, travel, far = [], [], None, set(), 0.0, 0.0
    for t in times:
        turn, hips = avatar.pose(clip, t)
        rig, body = place(t)
        hips = xmul(body, hips)
        frame = list(rest)
        for i, n in enumerate(node):
            p, q = avatar.root if i == 0 else (tuple(v / avatar.size for v in hips[0]), hips[1]) if i == 1 else (avatar.local[i][0], turn[i])
            frame[n] = list(p) + list(q) + rest[n][7:]
        pose += frame
        root += list(rig[0]) + list(rig[1])
        first = first or frame
        animated |= {n for n in range(1, len(nodes)) if n != node[1] and angle(frame[n][3:7], first[n][3:7]) > 0.5}
        travel = max(travel, math.hypot(frame[node[1]][0] - first[node[1]][0], frame[node[1]][2] - first[node[1]][2]))
        far = max(far, math.hypot(*rig[0]))
    moves = any(math.hypot(*root[k:k + 3]) > 0.001 or angle(root[k + 3:k + 7], (0, 0, 0, 1)) > 0.1 for k in range(0, len(root), 7))
    file, loop = f"clip{number:03}.bin", bool(clip.set["m_LoopTime"])
    write(out, file, "f", times + [v for f in pose for v in f] + root)
    log = [f"clip {number:03} {name}: {len(times)} frames, {clip.length:.3f} s{', loops' if loop else ''}, {len(animated)} nodes animate, "
           f"root motion {far:.2f} m, hips travel {travel:.2f} m"]
    if not animated and clip.length > 0.2:
        log.append(f"WARNING: {name} does not change over its length")
    if not moves and travel > 0.5:
        log.append(f"WARNING: {name} moves the hips {travel:.2f} m without root motion")
    return {"name": name, "clip_name": clip.clip_name, "length": clip.length, "frame_rate": float(clip.rate), "loop": loop, "human": True,
            "frames": len(times), "root_motion": moves, "animated_nodes": len(animated), "data": file}, log


# ---- the rig, the meshes and the materials ----------------------------------------------------------
def write(folder, name, fmt, values):
    with open(os.path.join(folder, name), "wb") as f:
        f.write(struct.pack(f"<{len(values)}{fmt}", *values))
    return name


def files_by_guid(folder):
    out = {}
    for meta in glob(f"{ASSETS}/{folder}/*.meta"):
        out[re.search(r"^guid: (\w+)", open(meta, encoding="utf8").read(), re.M).group(1)] = meta[:-len(".meta")]
    return out


def mesh_data(path):
    """(vertex channels {number: [tuple per vertex]}, [indices per submesh], bind poses) of a Mesh asset."""
    d = load_docs(path)[0]["data"]
    v = d["m_VertexData"]
    count, data, kinds = v["m_VertexCount"], bytes.fromhex(v["_typelessdata"]), {0: "f", 1: "e", 10: "I"}
    channels, out, start = v["m_Channels"], {}, 0
    for stream in sorted({c["stream"] for c in channels if c["dimension"]}):
        mine = [(i, c, f"<{c['dimension']}{kinds[c['format']]}") for i, c in enumerate(channels) if c["dimension"] and c["stream"] == stream]
        stride = max(c["offset"] + struct.calcsize(f) for _, c, f in mine)
        for i, c, f in mine:
            out[i] = [struct.unpack_from(f, data, start + k * stride + c["offset"]) for k in range(count)]
        start = (start + count * stride + 15) // 16 * 16
    raw = bytes.fromhex(d["m_IndexBuffer"])
    subs = [[i + s["baseVertex"] for i in struct.unpack_from(f"<{s['indexCount']}{'I' if d['m_IndexFormat'] else 'H'}", raw, s["firstByte"])]
            for s in d["m_SubMeshes"]]
    return out, subs, [[f32(m[f"e{r}{c}"]) for r in range(4) for c in range(4)] for m in d["m_BindPose"]]


def material(path, textures, out, log):
    d = load_docs(path)[0]["data"]
    saved, used = d["m_SavedProperties"], []
    for name, t in saved["m_TexEnvs"].items():
        file = textures.get(t["m_Texture"].get("guid"))
        if file:
            shutil.copyfile(file, f"{out}/textures/{os.path.basename(file)}")
            used.append({"property": name, "file": "textures/" + os.path.basename(file), "scale": list(vec(t["m_Scale"], "xy")), "offset": list(vec(t["m_Offset"], "xy"))})
    color = saved["m_Colors"].get("_BaseColor") or saved["m_Colors"].get("_Color")
    base = next((t["file"] for want in ("_BaseMap", "_MainTex") for t in used if t["property"] == want), "")
    blend = d["m_CustomRenderQueue"] >= 3000
    log.append(f"material {d['m_Name']}: base texture {base}, textures {len(used)}{', alpha blended' if blend else ''}")
    return {"name": d["m_Name"], "base_color": list(vec(color, "rgba")) if color else [1.0] * 4, "base_texture": base, "alpha_blend": blend, "textures": used}


def bake(out):
    os.makedirs(out + "/textures", exist_ok=True)
    for old in glob(out + "/*.*") + glob(out + "/textures/*"):  # a failed bake must leave no old files behind
        os.remove(old)
    docs = {d["file_id"]: d for d in load_docs(ASSETS + "/Resources/PolyPlayer.prefab")}
    name = {i: docs[d["data"]["m_GameObject"]["fileID"]]["data"]["m_Name"] for i, d in docs.items() if d["type"] == "Transform"}
    tr = {i: docs[i]["data"] for i in name}
    top = next(i for i, t in tr.items() if not t["m_Father"]["fileID"])
    kids = lambda i: [c["fileID"] for c in tr[i]["m_Children"] or []]
    order, parent, paths = [next(i for i in kids(top) if name[i] == RIG)], [-1], [""]

    def collect(i, up):
        order.append(i), parent.append(up), paths.append((paths[up] + "/" if up else "") + name[i])
        here = len(order) - 1
        for c in kids(i):
            collect(c, here)

    collect(next(i for i in kids(order[0]) if name[i] == "Root"), 0)
    nodes = [{"name": name[i], "parent": p, "position": list(vec(tr[i]["m_LocalPosition"])), "rotation": list(vec(tr[i]["m_LocalRotation"], "xyzw")),
              "scale": list(vec(tr[i]["m_LocalScale"]))} for i, p in zip(order, parent)]
    nodes[0].update(position=[0.0] * 3, rotation=[0.0, 0.0, 0.0, 1.0])
    scale, avatar = list(vec(tr[top]["m_LocalScale"])), Avatar(ASSETS + "/Avatar/QuickAvatar.asset")
    log = ["rusty1v1 character bake, format 1, bake_character.py (no Unity)",
           f"nodes: {len(nodes)}, humanoid bones mapped: {len(avatar.axes)}, player scale: {scale[0]:.7g}"]

    by_guid = {f: files_by_guid(f) for f in ("Mesh", "Material", "Texture2D", "AnimationClip")}
    component = lambda i, kind: next((docs[c["component"]["fileID"]]["data"] for c in docs[tr[i]["m_GameObject"]["fileID"]]["data"]["m_Component"]
                                      if docs[c["component"]["fileID"]]["type"] == kind), None)
    materials, meshes = [], []
    for m, path in enumerate(RENDERERS):
        holder = order[paths.index(path)] if path in paths else next(i for i in kids(order[0]) if name[i] == path)
        skin, tag = component(holder, "SkinnedMeshRenderer"), f"mesh{m}_"
        channels, subs, bind = mesh_data(by_guid["Mesh"][(skin or component(holder, "MeshFilter"))["m_Mesh"]["guid"]])
        save = lambda file, rows, fmt="f": write(out, tag + file + ".bin", fmt, [v for r in rows for v in r]) if rows else ""
        info = {"name": name[holder], "skinned": bool(skin), "node": -1 if skin else order.index(holder), "vertex_count": len(channels[0])}
        info.update({k: save(k, channels.get(c)) for k, c in (("positions", 0), ("normals", 1), ("tangents", 2), ("uvs", 4))})
        info["joints"] = [order.index(b["fileID"]) for b in skin["m_Bones"]] if skin else []
        info.update(bind_poses=save("bindposes", bind), bone_indices=save("boneindices", channels.get(13), "H"),
                    bone_weights=save("boneweights", channels.get(12)), submeshes=[])
        used = (skin or component(holder, "MeshRenderer"))["m_Materials"]
        for k, sub_mesh in enumerate(subs):
            entry = material(by_guid["Material"][used[k]["guid"]], by_guid["Texture2D"], out, log)
            materials.append(entry)
            info["submeshes"].append({"material": len(materials) - 1, "index_count": len(sub_mesh), "indices": write(out, f"{tag}sub{k}.bin", "I", sub_mesh)})
        meshes.append(info)
        log.append(f"mesh {info['name']}: {info['vertex_count']} vertices, {len(subs)} submesh(es), {len(info['joints'])} joints")

    controller = open(ASSETS + "/AnimatorController/PlayerAnimator.controller", encoding="utf8").read()
    used = {by_guid["AnimationClip"][g] for g in re.findall(r"m_Motion: \{fileID: \d+, guid: (\w+)", controller) if g in by_guid["AnimationClip"]}
    names = [os.path.basename(p)[:-len(".anim")] for p in sorted(used)]
    log.append(f"clips in Assets/AnimationClip: {len(names)}, referenced by the controller: {len(names)}")
    with Pool(min(4, os.cpu_count() or 1)) as pool:
        clips = pool.map(bake_clip, [(i, n, avatar, nodes, paths, out) for i, n in enumerate(names)], chunksize=1)
    log += [line for _, lines in clips for line in lines]
    log.append(f"clips: {len(clips)}, frames: {sum(c['frames'] for c, _ in clips)} at {FPS} fps, "
               f"clips that animate the skeleton: {sum(c['animated_nodes'] > 0 for c, _ in clips)}")
    log.append(f"BAKE OK, {sum(x.startswith('WARNING') for x in log)} warning(s)")
    with open(out + "/bake_log.txt", "w", newline="\n") as f:
        f.write("\n".join(log) + "\n")
    with open(out + "/character.json", "w", newline="\n") as f:  # last: a failed bake leaves none
        json.dump({"format_version": 1, "unity_version": "2022.3.53f1", "fps": FPS, "character": "PolyPlayer", "player_scale": scale,
                   "nodes": nodes, "materials": materials, "meshes": meshes, "clips": [c for c, _ in clips]}, f, indent=4)
        f.write("\n")
    print("\n".join(log))


# ---- checks ----------------------------------------------------------------------------------------
def differences(a, b, where=""):
    """Where two JSON values differ (numbers by more than 1e-6)."""
    if isinstance(a, dict) and isinstance(b, dict):
        return [x for k in a.keys() | b.keys() for x in differences(a.get(k), b.get(k), f"{where}.{k}")]
    if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        return [x for i, (p, q) in enumerate(zip(a, b)) for x in differences(p, q, f"{where}[{i}]")]
    same = abs(a - b) <= 1e-6 if isinstance(a, float) and isinstance(b, float) else a == b
    return [] if same else [f"{where}: {a!r} / {b!r}"]


def check(mine, other):
    read = lambda folder, name: open(os.path.join(folder, name), "rb").read()
    a, b = (json.loads(read(f, "character.json")) for f in (mine, other))
    for line in sorted(differences(a, b)):
        print("character.json" + line)
    files = [v for m in b["meshes"] for v in [*m.values(), *(s["indices"] for s in m["submeshes"])] if isinstance(v, str) and v.endswith(".bin")]
    for file in files + sorted({t["file"] for m in b["materials"] for t in m["textures"]}):
        if not os.path.isfile(os.path.join(mine, file)) or read(mine, file) != read(other, file):
            print(file, "differs")
    total, count, theirs, worst = [0.0, 0.0], 0, {c["name"]: c for c in b["clips"]}, []
    print(f"{'clip':28}{'position, m: max':>18}{'mean':>10}{'rotation, deg: max':>22}{'mean':>10}")
    for c in a["clips"]:
        o = theirs.get(c["name"])
        if not o or o["frames"] != c["frames"]:
            continue  # already in the list above
        p, q = (struct.unpack(f"<{len(x) // 4}f", x) for x in (read(mine, c["data"]), read(other, o["data"])))
        f, n = c["frames"], len(a["nodes"])
        rows = [(i, 10) for i in range(f, f + f * n * 10, 10)] + [(i, 7) for i in range(f + f * n * 10, len(p), 7)]
        dp = [math.dist(p[i:i + 3], q[i:i + 3]) for i, _ in rows]
        dr = [math.degrees(2 * math.asin(min(1.0, min(math.dist(p[i + 3:i + 7], q[i + 3:i + 7]), math.hypot(*map(sum, zip(p[i + 3:i + 7], q[i + 3:i + 7])))) / 2)))
              for i, _ in rows]
        print(f"{c['name']:28}{max(dp):18.2e}{sum(dp) / len(dp):10.1e}{max(dr):22.2e}{sum(dr) / len(dr):10.1e}")
        worst.append((max(dp), max(dr), c["name"]))
        total, count = [total[0] + sum(dp), total[1] + sum(dr)], count + len(dp)
    print(f"{'all ' + str(len(worst)) + ' clips':28}{max(w[0] for w in worst):18.2e}{total[0] / count:10.1e}{max(w[1] for w in worst):22.2e}{total[1] / count:10.1e}")


def test():
    near = lambda a, b: all(abs(x - y) < 1e-12 for x, y in zip(a, b))
    q, p = unit((0.1, -0.5, 0.3, 0.8)), (0.3, -1.2, 2.0)
    assert near(qrot(conj(q), qrot(q, p)), p) and near(xmul(xinv((p, q)), (p, q))[1], (0, 0, 0, 1))
    for r in (q, unit((1, 0.1, 0.2, 0.01)), unit((0.1, 1, 0.2, 0.01)), unit((0.1, 0.2, 1, 0.01))):
        assert near(from_axes(*(qrot(r, e) for e in ((1, 0, 0), (0, 1, 0), (0, 0, 1)))), r)
    assert near(yaw(qmul(turn_y(40), unit((1, 0, 0, 2)))), turn_y(40)) and near(xlerp((p, q), 1)[1], q)
    cubic, stepped = curve([(0, 1, 0, 3), (2, 7, 15, 0)], 30), curve([(0, 1, 0, math.inf), (2, 7, 0, 0)], 30)  # t^3 + 1 has slopes 0 and 12
    assert cubic(0) == 1 and cubic(2) == cubic(3) == 7 and abs(cubic(1) - (4 + (3 - 15) * 2 / 8)) < 1e-12 and stepped(1.9) == 1
    assert curve([(0, 0, 0, 0), (1, 1, 0, 0), (2, 0, 0, 0)], 1)(0.25) == 0.25
    assert sample_times(0.0) == [0.0] and [round(t, 4) for t in sample_times(f32(0.1))] == [0.0, 0.0333, 0.0667, 0.1]
    assert abs(sum(1 / len(j) for js in [MASS_AT] for j in js.values() for _ in j) - len(BONES)) < 1e-9 and set(MASS_AT) == set(BONES)
    print("ok")


if __name__ == "__main__":
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if "--test" in sys.argv:
        test()
    elif "--check" in sys.argv:
        check(args[0] if len(args) > 1 else OUT, args[-1])
    else:
        bake(args[0] if args else OUT)
