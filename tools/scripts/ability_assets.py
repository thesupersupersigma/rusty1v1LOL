"""Extract the champions' ability sounds and effects into ignored/assets/abilities/ (Task 17, docs/port/abilities.md).

Usage (the repo venv, docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/ability_assets.py          # (re)write ignored/assets/abilities/
  target/venv/bin/python -I tools/scripts/ability_assets.py --test   # the parser's self-checks only

Reads the AssetRipper export (EXP): the MasterAudio sound groups the abilities play (their `*SFX.prefab`s and the
`MasterAudio` of `Scenes/Maps/NormalMap.unity`), the effect prefabs the `* UX.asset`s and behaviour prefabs name
(every `ParticleSystem` with its renderer and material), and a few textures. Writes, all under
ignored/assets/abilities/ (ABILITY_ASSETS_OUT: elsewhere), never git:
  abilities.ron        sounds: {<group>: (clips, volume, looped, spatial, rolloff..)}, effects: {<prefab>: [emitter]},
                       textures: {<name>: path}
  audio/<clip>.ogg     every clip a group plays
  textures/<name>.png  every particle texture, and the City Of Gold building texture
The client reads abilities.ron (`crates/client/src/ability_art.rs`); without the folder the game runs silent with
stand-in shapes. Positions and rotations are converted to Bevy space here (mirror Z, docs/port/coordinates.md);
shape directions stay in the emitter's Unity-local frame (the client mirrors them).
"""
import json
import math
import os
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from modes_uyaml import num, parse_lines, split_docs  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
EXP = os.path.join(ROOT, "ignored/ripped/unity/AssetRipper_export_20261111_234728/ExportedProject/Assets")
OUT = os.environ.get("ABILITY_ASSETS_OUT") or os.path.join(ROOT, "ignored/assets/abilities")

# The MasterAudio groups the abilities play, by the name their code asks for (`AudioManager.PlayClip(name)`):
# the `* UX.asset` fields and the behaviour prefabs' serialized names (docs/port/abilities.md "Sounds").
SOUND_GROUPS = [
    # Offence
    "CombustAppear", "CombustLoop", "CombustTick", "ElectroOrbFire", "ElectroOrbProjectileLoopSFX",
    "PlasmaFieldSpawn", "PlasmaFieldLoop", "ConductivitySFX", "DragonsGraspActivationSFX", "DragonsGraspChainSFX",
    "DragonsGraspPullSFX", "CannonWindUpSFX", "CannonBlastSFX", "OceansFuryStartSFX", "ElectrostormSpawn",
    "ElectrostormLoop", "SmokeCloudSpawn",
    # Defence
    "BarrierShockwaveAppear", "BarrierShockwaveBlast", "BarrierShockwaveAbsorb", "ShadowCloneDisappear",
    "RoyalDecreeSummonSFX", "RoyalDecreeConstructionSFX", "RoyalDecreeThrowSFX", "RoyalDecreeDestroySFX",
    "SnowballAppear", "SnowballRoll", "SnowballExplode", "FrostyRecoverySFX",
    # Mobility
    "Dash", "LeapSFX", "DeathFromAboveSFX", "BatSwarmActivationSFX", "ShadowCloneReappear", "OnTheRunSFX",
    "AmbushSFX", "SprintStart", "Slice",
]
# Where the groups are defined: the UX assets' `SFXGroup` prefabs, else the scene's MasterAudio.
SOUND_SOURCES = [
    "GameObject/CombustSFX.prefab", "GameObject/ElectroOrbSFX.prefab", "GameObject/ConductivitySFX.prefab",
    "GameObject/DragonsGraspSFX.prefab", "GameObject/AquaCannonSFX.prefab", "GameObject/OceansFurySFX.prefab",
    "GameObject/BarrierShockwaveSFX.prefab", "GameObject/RoyalDecreeSFX.prefab", "GameObject/SnowballSFX.prefab",
    "GameObject/FrostyRecoverySFX.prefab", "GameObject/LeapSFX.prefab", "GameObject/DeathFromAboveSFX.prefab",
    "GameObject/BatSwarmSFX.prefab", "GameObject/OnTheRunSFX.prefab", "GameObject/AmbushSFX.prefab",
    "Scenes/Maps/NormalMap.unity",
]
# The effect prefabs (`GameObject/<name>.prefab`) the abilities spawn (docs/port/abilities.md "Effects"). `P#Child`:
# only the particle systems under the prefab's GameObject `Child` (a part the behaviour switches on and off, e.g.
# the barrier's `_blastVFX`), which then stay out of `P` itself; activity counts below that GameObject only.
EFFECTS = [
    "CombustAura", "BurnStatusVFX", "ElectroOrbMuzzle", "ElectroOrbProjectile", "ElectroField",
    "DragonsGraspProjectile", "DragonsGraspPullVFX", "DragonsGraspImmobilizeVFX",
    "PoseidonAquaCannon", "PoseidonOceansFury", "BarrierShockwave_0#BarrierShockwaveVFX",
    "BarrierShockwave_0#BarrierShockwaveExplosion", "Hit_VFX_Shield_1", "RoyalDecree_0#AuraChargeYellow",
    "RoyalDecree_0#FlashExplosionGold", "Snowball_0", "SnowballExplosionVFX", "FrostyRecoveryProjectile",
    "FrostyRecoveryVFX", "FrostyRecoveryPickup#LootRayGreen", "FrostyRecoveryPickup#LootRayRed",
    "ProtectiveArmorVFX", "DashFX", "LeapVFX", "BatSwarmAppearVFX", "BatSwarmVFX", "ShadowInvisibilityFX",
    "ShadowCloneReappearFX", "ShadowCloneDissipateFX_0", "AmbushHitFX",
]
# Unity's built-in meshes a mesh particle may use (`Library/unity default resources`), by fileID.
BUILTIN_MESHES = {10202: "cube", 10206: "cylinder", 10207: "sphere", 10208: "capsule", 10209: "plane",
                  10210: "quad"}
# Meshes the abilities show (AssetRipper's GLB of the prefab, `primary/Assets/PrefabHierarchyObject/`): the name the
# client asks for -> (prefab, nodes to hide: inactive in the prefab, or the health bar drawn by the HUD).
# `GLOW`: materials drawn in a colour and opacity instead (their shader graph has no glTF equivalent): opacity 1
# adds the colour over the texture, less blends a plain see-through sheet (inferred opacity).
MODELS = {
    "barrier": ("BarrierShockwave_0", ["Model2", "Detail (2)", "Detail (3)"]),
    "snowball": ("Snowball_0", ["HealthBar"]),
    "goo": ("FrostyRecoveryPickup", []),
    "javelin": ("JavelinProjectile", []),
    "shield": ("ProtectiveArmorVFX", []),
}
MESHES = {}  # mesh particles' meshes, filled while reading the effects: file name -> GLB in the primary export
GLOW = {
    # `Material/SentinelShield_0.mat` (`Shader Graphs/SentinelShield`, transparent): `_MainTexColor`.
    "barrier": {"SentinelShield": (0.3748665, 0.8370482, 0.9811321, 0.35)},
    # `Material/HexShield_0.mat` (`HexShield`): `_ColorA`.
    "shield": {"HexShield": (0.0, 0.5803922, 1.0, 1.0)},
}
PRIMARY = os.path.join(ROOT, "ignored/ripped/primary/Assets/PrefabHierarchyObject")
# Particle textures larger than this are halved until they fit (2048 px sheets are 2 MB each on the web).
MAX_TEXTURE = 1024
# Extra textures by name (`Material/Builds_Golden_0.mat` `_BaseMap`: City Of Gold's building material).
TEXTURES = {"gold_builds": "179c8323004264f438c39143b103c009"}


def guid_paths():
    out = {}
    for d, _, files in os.walk(EXP):
        for f in files:
            if f.endswith(".meta"):
                with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
                    for ln in fh:
                        if ln.startswith("guid: "):
                            out[ln[6:].strip()] = os.path.join(d, f[:-5])
                            break
    return out


class Doc:
    """A Unity YAML file: its documents by fileID, parsed on demand."""

    def __init__(self, path):
        text = open(path, encoding="utf-8", errors="ignore").read()
        self.raw = {fid: (cls, lines) for cls, fid, lines in split_docs(text)}
        self.cache = {}

    def get(self, fid):
        fid = int(fid)
        if fid not in self.cache:
            cls, lines = self.raw[fid]
            body = parse_lines(lines)
            self.cache[fid] = (cls, next(iter(body.values())) if isinstance(body, dict) and body else {})
        return self.cache[fid]

    def of_class(self, cls):
        return [fid for fid, (c, _) in self.raw.items() if c == cls]


def fid(ref):
    return int(ref.get("fileID", 0)) if isinstance(ref, dict) else 0


def vec(d, keys="xyz"):
    return [float(num(d.get(k, 0))) for k in keys]


# ---------------------------------------------------------------------------------------------------------- sounds
def curve_keys(curve):
    keys = (curve or {}).get("m_Curve") or []
    if isinstance(keys, dict):
        keys = [keys]
    return [[float(num(k.get("time"))), float(num(k.get("value")))] for k in keys if isinstance(k, dict)]


def sound_groups(path, wanted, paths):
    """Every group of `wanted` defined in `path`: {name: entry}. A group is a GameObject with a MonoBehaviour that
    has `groupMasterVolume` (MasterAudio's `DynamicSoundGroup` / `MasterAudioGroup`); its children are the
    variations, each with an `AudioSource` (clip, volume, loop, distances)."""
    doc = Doc(path)
    out = {}
    for f, (cls, lines) in list(doc.raw.items()):
        if cls != 114 or not any("groupMasterVolume:" in ln for ln in lines):
            continue
        _, mb = doc.get(f)
        go = doc.get(fid(mb["m_GameObject"]))[1]
        name = go.get("m_Name")
        if name not in wanted or name in out:
            continue
        tr = next(doc.get(fid(c["component"]))[1] for c in go["m_Component"]
                  if doc.raw[fid(c["component"])][0] == 4)
        variations = []
        for child in tr.get("m_Children") or []:
            cgo = doc.get(fid(doc.get(fid(child))[1]["m_GameObject"]))[1]
            for c in cgo["m_Component"]:
                if doc.raw[fid(c["component"])][0] == 82:
                    variations.append(doc.get(fid(c["component"]))[1])
        if not variations:
            continue
        a = variations[0]
        clips = []
        for v in variations:
            src = paths.get(v["m_audioClip"].get("guid", ""))
            if src:
                clips.append((os.path.basename(src), src, float(num(v.get("m_Volume"), 1))))
        out[name] = {
            "clips": clips,
            "volume": float(num(mb.get("groupMasterVolume"), 1)),
            # MasterAudio `ItemSpatialBlendType`: 0 ForceTo2D, 1 ForceTo3D, 2 ForceToCustom (`spatialBlend`),
            # 3 UseCurveFromAudioSource.
            "spatial": {0: 0.0, 1: 1.0, 2: float(num(mb.get("spatialBlend"), 1))}.get(
                int(num(mb.get("spatialBlendType"), 1)), 1.0),
            "looped": int(num(a.get("Loop"))) == 1,
            "min_distance": float(num(a.get("MinDistance"), 1)),
            "max_distance": float(num(a.get("MaxDistance"), 500)),
            # AudioRolloffMode: 0 logarithmic, 1 linear, 2 custom (the curve over distance / max distance).
            "rolloff": int(num(a.get("rolloffMode"))),
            "curve": curve_keys(a.get("rolloffCustomCurve")),
        }
    return out


# --------------------------------------------------------------------------------------------------------- effects
def minmax(c, scale=1.0):
    """A `MinMaxCurve` as the (min, max) a particle starts with: 0 constant, 1 curve (its keys' range times the
    scalar), 2 two curves, 3 two constants."""
    if not isinstance(c, dict):
        return [0.0, 0.0]
    mode = int(num(c.get("minMaxState")))
    s = float(num(c.get("scalar")))
    if mode == 0:
        lo = hi = s
    elif mode == 3:
        lo, hi = float(num(c.get("minScalar"))), s
    else:
        vals = [k[1] for k in curve_keys(c.get("maxCurve"))]
        if mode == 2:
            vals += [k[1] for k in curve_keys(c.get("minCurve"))]
        vals = vals or [1.0]
        lo, hi = s * min(vals), s * max(vals)
    return [min(lo, hi) * scale, max(lo, hi) * scale]


def over_life(c):
    """A `MinMaxCurve` over a particle's life as (t, value) keys: constant -> one key; curve -> scalar x keys; two
    curves -> their mean; two constants -> their mean."""
    mode = int(num(c.get("minMaxState")))
    s = float(num(c.get("scalar")))
    if mode == 0:
        return [[0.0, s]]
    if mode == 3:
        return [[0.0, (s + float(num(c.get("minScalar")))) / 2]]
    keys = curve_keys(c.get("maxCurve"))
    if mode == 2:
        lo = curve_keys(c.get("minCurve"))
        if len(lo) == len(keys):
            keys = [[k[0], (k[1] + m[1]) / 2] for k, m in zip(keys, lo)]
    return [[t, s * v] for t, v in keys] or [[0.0, s]]


def color(d):
    return [float(num(d.get(k), 1)) for k in "rgba"]


def gradient(g):
    """A Unity `Gradient` (8 key slots, times 0..65535) as colour keys (t, r, g, b) and alpha keys (t, a)."""
    nc, na = int(num(g.get("m_NumColorKeys"), 2)), int(num(g.get("m_NumAlphaKeys"), 2))
    cs = [[num(g.get(f"ctime{i}")) / 65535.0] + color(g[f"key{i}"])[:3] for i in range(nc)]
    al = [[num(g.get(f"atime{i}")) / 65535.0, color(g[f"key{i}"])[3]] for i in range(na)]
    return {"colors": cs, "alphas": al}


def start_colors(c):
    """`startColor` (a `MinMaxGradient`) as the two colours a particle's start colour lies between: 0 a colour,
    1 a gradient over the emitter's duration (its first and last keys), 2 two colours, 3 two gradients, 4 random
    from a gradient (its first and last keys)."""
    mode = int(num(c.get("minMaxState")))
    if mode == 0:
        return [color(c["maxColor"])] * 2
    if mode == 2:
        return [color(c["minColor"]), color(c["maxColor"])]

    def ends(g):
        gr = gradient(g)
        a = lambda t: next((k[1] for k in gr["alphas"] if k[0] >= t), gr["alphas"][-1][1])  # noqa: E731
        return [gr["colors"][0][1:] + [a(0.0)], gr["colors"][-1][1:] + [gr["alphas"][-1][1]]]

    if mode == 3:
        return [ends(c["minGradient"])[0], ends(c["maxGradient"])[0]]
    return ends(c["maxGradient"])


def quat_mul(a, b):
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return [aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz]


def quat_rot(q, v):
    x, y, z, w = q
    p = quat_mul(quat_mul(q, [v[0], v[1], v[2], 0.0]), [-x, -y, -z, w])
    return p[:3]


def euler_quat(e):
    """Unity Inspector Euler degrees -> quaternion (Z, then X, then Y: q = qy qx qz)."""
    rx, ry, rz = (math.radians(a) / 2 for a in e)
    qx = [math.sin(rx), 0, 0, math.cos(rx)]
    qy = [0, math.sin(ry), 0, math.cos(ry)]
    qz = [0, 0, math.sin(rz), math.cos(rz)]
    return quat_mul(quat_mul(qy, qx), qz)


def to_root(doc, go_id, top=None):
    """The GameObject's transform relative to the prefab root (Unity space): position, rotation, scale; whether
    it and its parents below `top` (the effect's own root, switched on when it plays) are active; and the names of
    the GameObjects on the way up."""
    pos, rot, scl, active, names = [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0], True, []
    counting = True
    while go_id:
        go = doc.get(go_id)[1]
        names.append(go.get("m_Name", ""))
        counting &= go_id != top
        if counting:
            active &= int(num(go.get("m_IsActive"), 1)) == 1
        tr_id = next(fid(c["component"]) for c in go["m_Component"] if doc.raw[fid(c["component"])][0] in (4, 224))
        tr = doc.get(tr_id)[1]
        father = fid(tr.get("m_Father"))
        if not father:
            break  # the root's own transform stays out: the client places the effect
        lp, lr, ls = vec(tr["m_LocalPosition"]), vec(tr["m_LocalRotation"], "xyzw"), vec(tr["m_LocalScale"])
        # child-in-root = parent o child: p' = lp + lr (ls * p), r' = lr r, s' = ls * s
        pos = [a + b for a, b in zip(lp, quat_rot(lr, [s * p for s, p in zip(ls, pos)]))]
        rot = quat_mul(lr, rot)
        scl = [a * b for a, b in zip(ls, scl)]
        go_id = fid(doc.get(father)[1]["m_GameObject"])
    return pos, rot, scl, active, names


def bevy_pos(p):
    return [p[0], p[1], -p[2] + 0.0]


def bevy_rot(q):
    return [-q[0] + 0.0, -q[1] + 0.0, q[2], q[3]]


def material(path, paths, textures):
    """A particle material: its texture (copied once), tint, blending. Legacy particle shaders tint with
    `_TintColor` x 2; the Standard/URP particle shaders with `_Color`/`_BaseColor`. Additive when the blend is
    (SrcAlpha | One, One) or the name/shader says so."""
    doc = Doc(path)
    m = doc.get(doc.of_class(21)[0])[1]
    props = m.get("m_SavedProperties", {})
    texs = props.get("m_TexEnvs") or {}
    floats = props.get("m_Floats") or {}
    cols = props.get("m_Colors") or {}
    tex = None
    for key in ("_MainTex", "_BaseMap", "_MainTexture", "_Texture", "_TextureSample0"):
        t = texs.get(key)
        g = isinstance(t, dict) and isinstance(t.get("m_Texture"), dict) and t["m_Texture"].get("guid")
        src = g and paths.get(g)
        if src and src.endswith(".png"):
            name = os.path.splitext(os.path.basename(src))[0]
            textures[name] = src
            tex = name
            break
    if "_TintColor" in cols and "_Mode" not in floats:
        tint = [min(c * 2, 4.0) for c in color(cols["_TintColor"])]
    elif "_MainColor" in cols:
        # RubfishVFX's water shaders (the Aqua Cannon): `_MainColor`, the alpha their fresnel's (inferred 0.6).
        tint = color(cols["_MainColor"])[:3] + [0.6]
    else:
        tint = color(cols.get("_BaseColor") or cols.get("_Color") or {})
    name = m.get("m_Name", "")
    src, dst = int(num(floats.get("_SrcBlend"), 5)), int(num(floats.get("_DstBlend"), 10))
    additive = dst == 1 or "_ADD" in name.upper() or "ADDITIVE" in name.upper()
    if "_AB" in name and dst != 1:
        additive = False
    return {"texture": tex, "tint": tint, "additive": additive, "premultiplied": src == 1 and dst == 10}


def emitter(doc, ps_id, paths, textures, top=None, laser=None, sizes=None):
    ps = doc.get(ps_id)[1]
    go_id = fid(ps["m_GameObject"])
    go = doc.get(go_id)[1]
    pos, rot, scl, active, names = to_root(doc, go_id, top)
    rend = None
    for c in go["m_Component"]:
        if doc.raw[fid(c["component"])][0] == 199:
            rend = doc.get(fid(c["component"]))[1]
    mode = int(num(rend.get("m_RenderMode"))) if rend else 5
    if not active or rend is None or int(num(rend.get("m_Enabled"), 1)) == 0 or mode == 5:
        return None
    mats = [m for m in (rend.get("m_Materials") or []) if isinstance(m, dict) and m.get("guid")]
    mat_path = paths.get(mats[0]["guid"]) if mats else None
    look = material(mat_path, paths, textures) if mat_path and mat_path.endswith(".mat") else {
        "texture": None, "tint": [1, 1, 1, 1], "additive": True, "premultiplied": False}
    init = ps["InitialModule"]
    shape = ps["ShapeModule"]
    emission = ps["EmissionModule"]
    bursts = []
    raw_bursts = emission.get("m_Bursts") or []
    if isinstance(raw_bursts, dict):
        raw_bursts = [raw_bursts]
    for b in raw_bursts if int(num(emission.get("enabled"))) else []:
        if not isinstance(b, dict):
            continue
        bursts.append({"time": float(num(b.get("time"))), "count": minmax(b.get("countCurve")),
                       "cycles": int(num(b.get("cycleCount"), 1)), "interval": float(num(b.get("repeatInterval"), 0.01))})
    on = lambda m: isinstance(ps.get(m), dict) and int(num(ps[m].get("enabled"))) == 1  # noqa: E731
    e = {
        "name": go.get("m_Name", ""),
        "pos": bevy_pos(pos), "rot": bevy_rot(rot), "scale": scl,
        "duration": float(num(ps.get("lengthInSec"), 1)),
        "looping": int(num(ps.get("looping"))) == 1,
        "delay": minmax(ps.get("startDelay")),
        "lifetime": minmax(init["startLifetime"]),
        "speed": minmax(init["startSpeed"]),
        "size": minmax(init["startSize"]),
        "rotation": minmax(init["startRotation"]),
        # `size3D` / `rotation3D`: the start size and rotation per axis (their means; rotations in radians).
        "size3": [sum(minmax(init[k])) / 2 for k in ("startSize", "startSizeY", "startSizeZ")]
        if int(num(init.get("size3D"))) else None,
        "rotation3": [sum(minmax(init[k])) / 2 for k in ("startRotationX", "startRotationY", "startRotation")]
        if int(num(init.get("rotation3D"))) else None,
        # ParticleSystemRenderSpace: 0 view, 1 world, 2 local, 3 facing, 4 velocity.
        "align": int(num(rend.get("m_RenderAlignment"))),
        "color": start_colors(init["startColor"]),
        "gravity": minmax(init["gravityModifier"]),
        # `moveWithTransform` is the simulation space: 0 local, 1 world, 2 custom (taken as world).
        "world": int(num(ps.get("moveWithTransform"))) != 0,
        "max": int(num(init.get("maxNumParticles"), 1000)),
        "rate": minmax(emission["rateOverTime"]) if int(num(emission.get("enabled"))) else [0.0, 0.0],
        "rate_distance": minmax(emission["rateOverDistance"])[1] if int(num(emission.get("enabled"))) else 0.0,
        "bursts": bursts,
        "shape": None,
        "color_life": None,
        "size_life": [],
        "spin": [0.0, 0.0],
        "velocity": [0.0, 0.0, 0.0],
        "velocity_world": False,
        "sheet": [1, 1],
        "sheet_cycles": 1.0,
        "sheet_random": False,
        "render": mode,
        "mesh": None,
        "length_scale": float(num(rend.get("m_LengthScale"), 2)),
        "velocity_scale": float(num(rend.get("m_VelocityScale"))),
        # `LaserLengthController.ChangeLength` (the Aqua Cannon): these GameObjects' local scale z becomes the beam's
        # length x `_particlesLengthModifier`; the end point's particles move to where the beam stops.
        "stretch": laser["modifier"] if laser and go_id in laser["stretch"] else 0.0,
        "end_point": bool(laser and laser["end"] in names_ids(doc, go_id)),
        # The end point's own place along the beam (Bevy z in the effect), which `ChangeLength` replaces.
        "end_base": bevy_pos(to_root(doc, laser["end"])[0])[2] if laser else 0.0,
        # Resized to the ability's radius at run time (`sizes_of`): shape radius, start size (x 2), or the scale
        # (radius x this factor).
        "radius_param": bool(sizes and ps_id in sizes["radius"]),
        "size_param": bool(sizes and ps_id in sizes["size"]),
        "scale_param": sizes["shield"][1] if sizes and sizes["shield"][0] in names_ids(doc, go_id) else 0.0,
    }
    e.update(look)
    if int(num(shape.get("enabled"))):
        radius = shape.get("radius") or {}
        arc = shape.get("arc") or {}
        e["shape"] = {
            "kind": int(num(shape.get("type"))),
            "radius": float(num(radius.get("value"), 1)),
            "thickness": float(num(shape.get("radiusThickness"), 1)),
            "angle": float(num(shape.get("angle"))),
            "arc": float(num(arc.get("value"), 360)),
            "length": float(num(shape.get("length"), 5)),
            "pos": vec(shape.get("m_Position") or {}),
            "rot": vec(shape.get("m_Rotation") or {}),
            "scale": vec(shape.get("m_Scale") or {"x": 1, "y": 1, "z": 1}),
            "random_dir": float(num(shape.get("randomDirectionAmount"))),
        }
    if on("ColorModule"):
        g = ps["ColorModule"]["gradient"]
        key = "maxGradient" if int(num(g.get("minMaxState"))) in (1, 3) else None
        if key:
            e["color_life"] = gradient(g[key])
        elif int(num(g.get("minMaxState"))) == 0:
            e["color_life"] = {"colors": [[0.0] + color(g["maxColor"])[:3]], "alphas": [[0.0, color(g["maxColor"])[3]]]}
    if on("SizeModule"):
        e["size_life"] = over_life(ps["SizeModule"]["curve"])
    if on("RotationModule"):
        e["spin"] = minmax(ps["RotationModule"]["curve"])
    if on("VelocityModule"):
        v = ps["VelocityModule"]
        e["velocity"] = [sum(minmax(v[k])) / 2 for k in ("x", "y", "z")]
        e["velocity_world"] = int(num(v.get("inWorldSpace"))) == 1
    if on("UVModule"):
        uv = ps["UVModule"]
        e["sheet"] = [max(1, int(num(uv.get("tilesX"), 1))), max(1, int(num(uv.get("tilesY"), 1)))]
        e["sheet_cycles"] = float(num(uv.get("cycles"), 1))
        e["sheet_random"] = minmax(uv.get("startFrame"))[1] > 0
    if mode == 4:
        m = rend.get("m_Mesh") or {}
        src = paths.get(m.get("guid", ""))
        if fid(m) in BUILTIN_MESHES and not src:
            e["mesh"] = BUILTIN_MESHES[fid(m)]
        elif src:
            glb = os.path.join(ROOT, "ignored/ripped/primary/Assets/Mesh", os.path.splitext(os.path.basename(src))[0] + ".glb")
            if os.path.exists(glb):
                MESHES[os.path.basename(glb)] = glb
                e["mesh"] = "meshes/" + os.path.basename(glb)
    return e


def names_ids(doc, go_id):
    """The GameObject and its parents' ids."""
    out = []
    while go_id:
        out.append(go_id)
        go = doc.get(go_id)[1]
        tr_id = next(fid(c["component"]) for c in go["m_Component"] if doc.raw[fid(c["component"])][0] in (4, 224))
        father = fid(doc.get(tr_id)[1].get("m_Father"))
        go_id = fid(doc.get(father)[1]["m_GameObject"]) if father else 0
    return out


def sizes_of(doc):
    """What the behaviour resizes at run time to the ability's radius (`CombustBehaviour.SetAuraSize`: `_particles`'
    shape radius = range, `_shieldVFX` scale = range x `_shieldVfxScale`; `ElectroOrbZone.SetRadius`:
    `_particleRadiusGrow` shape radius = radius, `_particleSizeGrow` start size = radius x 2)."""
    out = {"radius": set(), "size": set(), "shield": (0, 0.0)}
    for f, (cls, lines) in doc.raw.items():
        if cls != 114 or not any(k in ln for ln in lines for k in ("_particles:", "_particleRadiusGrow:")):
            continue
        mb = doc.get(f)[1]
        for k in ("_particles", "_particleRadiusGrow"):
            out["radius"] |= {fid(r) for r in mb.get(k) or []}
        out["size"] |= {fid(r) for r in mb.get("_particleSizeGrow") or []}
        if fid(mb.get("_shieldVFX")):
            out["shield"] = (fid(doc.get(fid(mb["_shieldVFX"]))[1]["m_GameObject"]), float(num(mb.get("_shieldVfxScale"))))
    return out


def laser_of(doc):
    for f, (cls, lines) in doc.raw.items():
        if cls == 114 and any("_particlesToStretch:" in ln for ln in lines):
            mb = doc.get(f)[1]
            return {"stretch": {fid(r) for r in mb.get("_particlesToStretch") or []},
                    "end": fid(mb.get("_endPointParticle")), "modifier": float(num(mb.get("_particlesLengthModifier")))}
    return None


def effect(name, paths, textures):
    prefab, _, part = name.partition("#")
    doc = Doc(os.path.join(EXP, "GameObject", prefab + ".prefab"))
    gos = {f: doc.get(f)[1].get("m_Name") for f in doc.of_class(1)}
    parts = [p.partition("#")[2] for p in EFFECTS if p.startswith(prefab + "#")]
    top = next((f for f, n in gos.items() if n == part), None) if part else None
    if part and top is None:
        raise SystemExit(f"{prefab}: no GameObject {part}")
    laser = laser_of(doc)
    sizes = sizes_of(doc)
    out = []
    for f in sorted(doc.of_class(198)):
        ids = names_ids(doc, fid(doc.get(f)[1]["m_GameObject"]))
        inside = [gos[i] for i in ids]
        if (part and top not in ids) or (not part and any(p in inside for p in parts)):
            continue
        e = emitter(doc, f, paths, textures, top, laser, sizes)
        if e:
            out.append(e)
    return out


# -------------------------------------------------------------------------------------------------------- writing
def ron(v, ind=""):
    """The few RON shapes the client reads: maps {"k": v}, structs (k: v) from dicts with a "__struct" marker,
    lists [..], tuples (..) for fixed arrays, Some/None."""
    nxt = ind + "  "
    if v is None:
        return "None"
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        f = float(v)
        if not math.isfinite(f):
            f = 1e9 if f > 0 else -1e9
        return repr(round(f, 6)) if isinstance(v, float) else str(v)
    if isinstance(v, str):
        return json.dumps(v)
    if isinstance(v, tuple):
        return "(" + ", ".join(ron(x) for x in v) + ")"
    if isinstance(v, list):
        if v and all(isinstance(x, (int, float)) for x in v):
            return "(" + ", ".join(ron(float(x)) for x in v) + ")"
        if not v:
            return "[]"
        return "[\n" + "".join(f"{nxt}{ron(x, nxt)},\n" for x in v) + ind + "]"
    if isinstance(v, dict):
        if v.get("__map"):
            items = sorted((k, x) for k, x in v.items() if k != "__map")
            return "{\n" + "".join(f"{nxt}{json.dumps(k)}: {ron(x, nxt)},\n" for k, x in items) + ind + "}"
        body = "".join(f"{nxt}{k}: {opt(k, x, nxt)},\n" for k, x in v.items())
        return "(\n" + body + ind + ")"
    raise TypeError(v)


OPTIONAL = {"shape", "color_life", "texture", "mesh", "size3", "rotation3"}


def opt(k, x, ind):
    if k in OPTIONAL:
        return "None" if x is None else f"Some({ron(x, ind)})"
    return ron(x, ind)


def main():
    paths = guid_paths()
    os.makedirs(os.path.join(OUT, "audio"), exist_ok=True)
    os.makedirs(os.path.join(OUT, "textures"), exist_ok=True)
    wanted = set(SOUND_GROUPS)
    groups = {}
    for src in SOUND_SOURCES:
        for k, v in sound_groups(os.path.join(EXP, src), wanted - set(groups), paths).items():
            groups[k] = v
    missing = wanted - set(groups)
    if missing:
        print("sound groups not found (the original plays nothing for them either):", sorted(missing))
    sounds = {"__map": True}
    for name, g in groups.items():
        files = []
        for base, src, vol in g["clips"]:
            shutil.copyfile(src, os.path.join(OUT, "audio", base))
            files.append(("audio/" + base, vol))
        sounds[name] = {
            "clips": [f[0] for f in files],
            "volume": g["volume"] * (files[0][1] if files else 1.0),
            "looped": g["looped"], "spatial": g["spatial"], "min_distance": g["min_distance"],
            "max_distance": g["max_distance"], "rolloff": g["rolloff"],
            "curve": [tuple(k) for k in g["curve"]],
        }
    textures = {}
    effects = {"__map": True}
    for name in EFFECTS:
        if not os.path.exists(os.path.join(EXP, "GameObject", name.partition("#")[0] + ".prefab")):
            print("no prefab", name)
            continue
        effects[name] = effect(name, paths, textures)
    for name, guid in TEXTURES.items():
        textures[name] = paths[guid]
    from PIL import Image

    texfiles = {"__map": True}
    for name, src in textures.items():
        dst = os.path.join(OUT, "textures", name + ".png")
        img = Image.open(src)
        if max(img.size) > MAX_TEXTURE:
            k = max(img.size) // MAX_TEXTURE
            img.resize((img.size[0] // k, img.size[1] // k), Image.LANCZOS).save(dst)
        else:
            shutil.copyfile(src, dst)
        texfiles[name] = "textures/" + name + ".png"
    os.makedirs(os.path.join(OUT, "meshes"), exist_ok=True)
    for base, src in MESHES.items():
        shutil.copyfile(src, os.path.join(OUT, "meshes", base))
    os.makedirs(os.path.join(OUT, "models"), exist_ok=True)
    models = {"__map": True}
    for name, (prefab, hide) in MODELS.items():
        shutil.copyfile(os.path.join(PRIMARY, prefab + ".glb"), os.path.join(OUT, "models", name + ".glb"))
        models[name] = {"path": "models/" + name + ".glb", "hide": hide, "glow": {"__map": True, **GLOW.get(name, {})}}
    for e in (x for k, v in effects.items() if k != "__map" for x in v):
        e["shape"] = None if e["shape"] is None else e["shape"]
        for k in ("bursts",):
            e[k] = [dict(b) for b in e[k]]
        e["size_life"] = [tuple(k) for k in e["size_life"]]
        e["color"] = [tuple(c) for c in e["color"]]
        if e["color_life"]:
            e["color_life"] = {"colors": [tuple(c) for c in e["color_life"]["colors"]],
                               "alphas": [tuple(a) for a in e["color_life"]["alphas"]]}
        if e["texture"]:
            e["texture"] = e["texture"]
    with open(os.path.join(OUT, "abilities.ron"), "w", encoding="utf-8") as f:
        f.write("// Written by tools/scripts/ability_assets.py from the AssetRipper export; docs/port/abilities.md.\n")
        f.write(ron({"sounds": sounds, "effects": effects, "textures": texfiles, "models": models}) + "\n")
    count = sum(len(v) for k, v in effects.items() if k != "__map")
    print(f"{len(groups)} sound groups, {len(effects) - 1} effects ({count} emitters), {len(textures)} textures -> {OUT}")


def test():
    # A two-constant MinMaxCurve is (minScalar, scalar); a curve is the scalar times its keys' range.
    assert minmax({"minMaxState": "3", "scalar": "1.3", "minScalar": "0.6"}) == [0.6, 1.3]
    assert minmax({"minMaxState": "1", "scalar": "2", "maxCurve": {"m_Curve": [{"time": "0", "value": "1"},
                                                                                {"time": "1", "value": "0.5"}]}}) == [1.0, 2.0]
    # Over life: constant -> one key; curve -> scalar x keys.
    assert over_life({"minMaxState": "0", "scalar": "3"}) == [[0.0, 3.0]]
    assert over_life({"minMaxState": "1", "scalar": "2", "maxCurve": {"m_Curve": [{"time": "0", "value": "1"},
                                                                                   {"time": "1", "value": "0"}]}}) == [
        [0.0, 2.0], [1.0, 0.0]]
    # Gradient times are 0..65535; only the first m_NumColorKeys / m_NumAlphaKeys slots count.
    g = {"m_NumColorKeys": "2", "m_NumAlphaKeys": "2", "ctime0": "0", "ctime1": "65535", "atime0": "0",
         "atime1": "65535", "key0": {"r": "1", "g": "0", "b": "0", "a": "1"}, "key1": {"r": "0", "g": "0", "b": "1",
                                                                                         "a": "0"}}
    assert gradient(g) == {"colors": [[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0]], "alphas": [[0.0, 1.0], [1.0, 0.0]]}
    # Euler (0, 90, 0) turns +Z to +X; mirroring to Bevy keeps the turn consistent: S(R v) == R_b (S v).
    q = euler_quat([0, 90, 0])
    assert all(abs(a - b) < 1e-9 for a, b in zip(quat_rot(q, [0, 0, 1]), [1, 0, 0]))
    v = [1.0, 2.0, 3.0]
    q = euler_quat([30, -70, 15])
    lhs, rhs = bevy_pos(quat_rot(q, v)), quat_rot(bevy_rot(q), bevy_pos(v))
    assert all(abs(a - b) < 1e-9 for a, b in zip(lhs, rhs))
    # RON: structs, maps, tuples, options.
    assert ron({"a": [1, 2], "shape": None}) == "(\n  a: (1.0, 2.0),\n  shape: None,\n)"
    assert ron({"__map": True, "x": True}) == '{\n  "x": true,\n}'
    print("ability_assets.py: self-checks pass")


if __name__ == "__main__":
    test() if "--test" in sys.argv else main()
