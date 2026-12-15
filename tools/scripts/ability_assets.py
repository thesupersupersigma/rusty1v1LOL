"""Extract the champions' ability sounds and effects into ignored/assets/abilities/ (Task 17, docs/port/abilities.md).

Usage (the repo venv, docs/port/skins.md):
  target/venv/bin/python -I tools/scripts/ability_assets.py          # (re)write ignored/assets/abilities/
  target/venv/bin/python -I tools/scripts/ability_assets.py --test   # the parser's self-checks only

Reads the AssetRipper export (EXP): the MasterAudio sound groups the abilities play (their `*SFX.prefab`s and the
`MasterAudio` of `Scenes/Maps/NormalMap.unity`), the effect prefabs the `* UX.asset`s and behaviour prefabs name
(every `ParticleSystem` with its renderer and material, each module as Unity serializes it: Task 18), the Dragon's
Grasp chain's `LineRenderer` and clip, and a few textures (Unity's built-in `Default-Particle` from the build's
`abilitiesuxdata` bundle, with UnityPy). Writes, all under ignored/assets/abilities/ (ABILITY_ASSETS_OUT: elsewhere),
never git:
  abilities.ron        version: 2, sounds: {<group>: (clips, volume, looped, spatial, rolloff..)},
                       effects: {<prefab>: [emitter]}, lines: {<prefab>: line}, textures: {<name>: path}
  audio/<clip>.ogg     every clip a group plays
  textures/<name>.png  every particle texture, and the City Of Gold building texture
The client reads abilities.ron (`crates/client/src/ability_art.rs`, `particles.rs`); without the folder the game runs silent with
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
TEXTURES = {"gold_builds": "Texture2D/Stone_builds_color_map_0.png"}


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
# Curves and gradients are written as Unity keeps them and evaluated by the client as Unity does
# (`crates/client/src/particles.rs`): a `MinMaxCurve` is (m: minMaxState 0 constant, 1 curve, 2 two curves, 3 two
# constants; s: scalar; lo: minScalar; max/min: the curves' keys (time, value, inSlope, outSlope)); a
# `MinMaxGradient` is (m: 0 colour, 1 gradient, 2 two colours, 3 two gradients, 4 random colour; the colours; the
# gradients' colour keys (t, r, g, b), alpha keys (t, a) and blend mode).
def keys(curve):
    ks = (curve or {}).get("m_Curve") or []
    if isinstance(ks, dict):
        ks = [ks]
    return [[float(num(k.get(f))) for f in ("time", "value", "inSlope", "outSlope")] for k in ks if isinstance(k, dict)]


def mmc(c, default=0.0):
    """A `MinMaxCurve` as it is serialized; a missing one is the constant `default`."""
    if not isinstance(c, dict):
        return {"m": 0, "s": default, "lo": default, "max": [], "min": []}
    mode = int(num(c.get("minMaxState")))
    return {"m": mode, "s": float(num(c.get("scalar"))), "lo": float(num(c.get("minScalar"))),
            "max": keys(c.get("maxCurve")) if mode in (1, 2) else [],
            "min": keys(c.get("minCurve")) if mode == 2 else []}


def color(d):
    return [float(num(d.get(k), 1)) for k in "rgba"]


def gradient(g):
    """A Unity `Gradient` (8 key slots, times 0..65535): colour keys (t, r, g, b), alpha keys (t, a), and
    `m_Mode` 1 (fixed: no blending between keys)."""
    nc, na = int(num(g.get("m_NumColorKeys"), 2)), int(num(g.get("m_NumAlphaKeys"), 2))
    cs = [[num(g.get(f"ctime{i}")) / 65535.0] + color(g[f"key{i}"])[:3] for i in range(nc)]
    al = [[num(g.get(f"atime{i}")) / 65535.0, color(g[f"key{i}"])[3]] for i in range(na)]
    return {"colors": cs, "alphas": al, "fixed": int(num(g.get("m_Mode"))) == 1}


WHITE = {"colors": [[0.0, 1.0, 1.0, 1.0]], "alphas": [[0.0, 1.0]], "fixed": False}


def mmg(c):
    """A `MinMaxGradient` as it is serialized."""
    mode = int(num(c.get("minMaxState")))
    return {"m": mode, "max_color": color(c.get("maxColor") or {}), "min_color": color(c.get("minColor") or {}),
            "max": gradient(c["maxGradient"]) if mode in (1, 3, 4) else WHITE,
            "min": gradient(c["minGradient"]) if mode == 3 else WHITE}


def axes(m, names, default=0.0):
    return [mmc(m.get(k), default) for k in names]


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


# Blending (`blend`): 0 alpha (SrcAlpha, OneMinusSrcAlpha), 1 additive (SrcAlpha | One, One), 2 premultiplied
# (One, OneMinusSrcAlpha), 3 multiply (Zero, SrcColor: the colour lerped to white by its alpha), 4 opaque.
# The build's own shaders (their passes' blend states read with UnityPy from `unitybuiltinshaders` and
# `abilitiesuxdata`, docs/port/abilities.md §6): built-in ones by fileID -> (name, blend or None when the material's
# `_SrcBlend`/`_DstBlend` say, colour property, x2).
BUILTIN_SHADERS = {
    200: ("Legacy Shaders/Particles/Additive", 1, "_TintColor", True),
    201: ("Legacy Shaders/Particles/Additive (Soft)", 1, "_TintColor", True),
    211: ("Particles/Standard Unlit", None, "_Color", False),
    10720: ("Mobile/Particles/Additive", 1, None, False),
    10721: ("Mobile/Particles/Alpha Blended", 0, None, False),
    10723: ("Mobile/Particles/Multiply", 3, None, False),
    # `UI/Unlit/Transparent` is only `FallBack "UI/Default"` in the build: One, OneMinusSrcAlpha of a colour it
    # premultiplies itself, i.e. alpha blending.
    10760: ("UI/Unlit/Transparent", 0, "_Color", False),
    10761: ("UI/Unlit/Detail", 0, "_Color", False),
}
# Project shaders by their `Shader "name"` -> (blend or None, colour property).
SHADERS = {
    "UI/Additive": (1, "_Color"),  # Blend One One (UI/Default's premultiplied colour, inferred)
    "PolygonArsenal/URP/PolygonArsenal-SpriteShaderSoftADD": (1, "_Color"),  # SrcAlpha One
    "UnlitVfxShader": (0, "_Color"),  # SrcAlpha OneMinusSrcAlpha; its _ColorA/_ColorB ramp left out (inferred)
    "Universal Render Pipeline/Particles/Unlit": (None, "_BaseColor"),
    "FadeToonShader": (None, "_Color"),
}
BLENDS = {(5, 10): 0, (5, 1): 1, (1, 1): 1, (1, 10): 2, (0, 3): 3, (2, 0): 3, (1, 0): 4}


def shader_name(ref, paths):
    src = paths.get(ref.get("guid", ""))
    if not src:
        return None
    for ln in open(src, encoding="utf-8", errors="ignore"):
        if ln.startswith("Shader "):
            return ln.split('"')[1]
    return None


# Unity's built-in `Default-Particle` texture (`{fileID: 10300}` of `unity_builtin_extra`): not in the AssetRipper export;
# the build's `abilitiesuxdata` bundle carries a copy, read with UnityPy.
DEFAULT_PARTICLE = "Default-Particle"
BUNDLES = os.path.join(ROOT, "ignored/1v1.LOL/1v1_LOL_Data/StreamingAssets/aa/StandaloneWindows64")


def default_particle(dst):
    import glob

    import UnityPy

    env = UnityPy.load(*glob.glob(os.path.join(BUNDLES, "abilitiesuxdata__*.bundle")))
    for o in env.objects:
        if o.type.name == "Texture2D" and o.peek_name() == DEFAULT_PARTICLE:
            o.read().image.save(dst)
            return
    raise SystemExit("no Default-Particle in the abilitiesuxdata bundle")


def texture(texs, keys_, paths, textures):
    for key in keys_:
        t = texs.get(key)
        ref = t.get("m_Texture") if isinstance(t, dict) else None
        if isinstance(ref, dict) and fid(ref) == 10300 and not ref.get("guid", "").strip("0f"):
            textures[DEFAULT_PARTICLE] = DEFAULT_PARTICLE
            return DEFAULT_PARTICLE
        g = isinstance(t, dict) and isinstance(t.get("m_Texture"), dict) and t["m_Texture"].get("guid")
        src = g and paths.get(g)
        if src and src.endswith(".png"):
            name = os.path.splitext(os.path.basename(src))[0]
            textures[name] = src
            return name
    return None


def material(path, paths, textures):
    """A particle (or line) material as its shader draws it: texture x tint x vertex colour (+ emission), blended
    as the shader's pass says (`blend` above). Particles/Standard Unlit adds `_EmissionMap` x `_EmissionColor` when
    `_EMISSION` is on."""
    doc = Doc(path)
    m = doc.get(doc.of_class(21)[0])[1]
    props = m.get("m_SavedProperties", {})
    texs = props.get("m_TexEnvs") or {}
    floats = props.get("m_Floats") or {}
    cols = props.get("m_Colors") or {}
    tex = texture(texs, ("_MainTex", "_BaseMap", "_MainTexture", "_Texture", "_TextureSample0",
                         "Texture2D_SpriteShaderSoftADD"), paths, textures)
    sh = m.get("m_Shader") or {}
    src_dst = BLENDS.get((int(num(floats.get("_SrcBlend"), 5)), int(num(floats.get("_DstBlend"), 10))), 0)
    if fid(sh) in BUILTIN_SHADERS and not sh.get("guid", "").strip("0f"):
        _, blend, key, twice = BUILTIN_SHADERS[fid(sh)]
    else:
        name = shader_name(sh, paths) or ""
        blend, key = SHADERS.get(name, (None, "_Color"))
        twice = False
        if name.startswith("RubfishVFX"):
            # RubfishVFX's water shader graphs (the Aqua Cannon): `_MainColor`, the alpha their fresnel's (inferred
            # 0.6).
            key = "_MainColor"
    tint = color(cols.get(key) or {}) if key else [1.0, 1.0, 1.0, 1.0]
    if key == "_MainColor":
        tint = tint[:3] + [0.6]
    if twice:
        tint = [c * 2 for c in tint]
    words = m.get("m_ValidKeywords") or m.get("m_ShaderKeywords") or []
    emission = None
    if fid(sh) == 211 and "_EMISSION" in (words if isinstance(words, list) else str(words).split()):
        emission = texture(texs, ("_EmissionMap",), paths, textures)
    return {"texture": tex, "tint": tint, "blend": src_dst if blend is None else blend,
            "emission": emission, "emission_color": color(cols.get("_EmissionColor") or {"a": 1, "r": 0, "g": 0, "b": 0})
            if emission else [0.0, 0.0, 0.0, 1.0]}


def look_of(ref, paths, textures):
    path = paths.get(ref.get("guid", "")) if isinstance(ref, dict) else None
    if path and path.endswith(".mat"):
        return material(path, paths, textures)
    # No material: Unity's magenta in the editor, nothing useful in a build (inferred: a soft white dot).
    return {"texture": None, "tint": [1.0, 1.0, 1.0, 1.0], "blend": 1, "emission": None,
            "emission_color": [0.0, 0.0, 0.0, 1.0]}


def light_of(doc, ref, paths):
    """The `Light` a `LightsModule` copies per particle (in this prefab or another): colour, intensity, range."""
    if not fid(ref):
        return None
    src = paths.get(ref.get("guid", "")) if ref.get("guid") else None
    d = Doc(src) if src else doc
    if fid(ref) not in d.raw:
        return None
    light = d.get(fid(ref))[1]
    return {"light_color": color(light.get("m_Color") or {})[:3], "light_intensity": float(num(light.get("m_Intensity"), 1)),
            "light_range": float(num(light.get("m_Range"), 10))}


def emitter(doc, ps_id, paths, textures, top=None, laser=None, sizes=None, subs=None):
    ps = doc.get(ps_id)[1]
    go_id = fid(ps["m_GameObject"])
    go = doc.get(go_id)[1]
    pos, rot, scl, active, names = to_root(doc, go_id, top)
    rend = None
    for c in go["m_Component"]:
        if doc.raw[fid(c["component"])][0] == 199:
            rend = doc.get(fid(c["component"]))[1]
    on = lambda m: isinstance(ps.get(m), dict) and int(num(ps[m].get("enabled"))) == 1  # noqa: E731
    mode = int(num(rend.get("m_RenderMode"))) if rend else 5
    # Render mode 5 (None) still draws the trails.
    if not active or rend is None or int(num(rend.get("m_Enabled"), 1)) == 0 or (mode == 5 and not on("TrailModule")):
        return None
    mats = [m for m in (rend.get("m_Materials") or []) if isinstance(m, dict)]
    init = ps["InitialModule"]
    shape = ps["ShapeModule"]
    emission = ps["EmissionModule"]
    emits = int(num(emission.get("enabled"))) == 1
    bursts = []
    raw_bursts = emission.get("m_Bursts") or []
    if isinstance(raw_bursts, dict):
        raw_bursts = [raw_bursts]
    for b in raw_bursts if emits else []:
        if not isinstance(b, dict):
            continue
        bursts.append({"time": float(num(b.get("time"))), "count": mmc(b.get("countCurve")),
                       "cycles": int(num(b.get("cycleCount"), 1)), "interval": float(num(b.get("repeatInterval"), 0.01)),
                       "probability": float(num(b.get("probability"), 1))})
    three = int(num(init.get("size3D"))) == 1
    e = {
        "name": go.get("m_Name", ""),
        "pos": bevy_pos(pos), "rot": bevy_rot(rot), "scale": scl,
        "duration": float(num(ps.get("lengthInSec"), 1)),
        "looping": int(num(ps.get("looping"))) == 1,
        # A sub-emitter only emits when its parent's particles are born or die (`SubModule`).
        "sub": bool(subs and ps_id in subs),
        "delay": mmc(ps.get("startDelay")),
        "lifetime": mmc(init["startLifetime"]),
        "speed": mmc(init["startSpeed"]),
        # `size3D` / `rotation3D`: the start size and rotation per axis (x, y, z; rotations in radians, z is the
        # billboard's own).
        "size": axes(init, ("startSize", "startSizeY", "startSizeZ"), 1.0) if three else [mmc(init["startSize"])],
        "rotation": axes(init, ("startRotationX", "startRotationY", "startRotation"))
        if int(num(init.get("rotation3D"))) else [mmc(init["startRotation"])],
        "flip_rotation": float(num(init.get("randomizeRotationDirection"))),
        "color": mmg(init["startColor"]),
        "gravity": mmc(init["gravityModifier"]),
        # `moveWithTransform` is the simulation space: 0 local, 1 world, 2 custom (taken as world).
        "world": int(num(ps.get("moveWithTransform"))) != 0,
        "max": int(num(init.get("maxNumParticles"), 1000)),
        "rate": mmc(emission.get("rateOverTime")) if emits else mmc(None),
        "rate_distance": mmc(emission.get("rateOverDistance")) if emits else mmc(None),
        "bursts": bursts,
        "shape": None,
        "color_life": mmg(ps["ColorModule"]["gradient"]) if on("ColorModule") else None,
        "size_life": None,
        "spin": None,
        "velocity": None,
        "limit": None,
        "inherit": None,
        "noise": None,
        "force": None,
        "spin_speed": None,
        "collision": None,
        "lights": None,
        "sheet": None,
        "trail": None,
        "subs": [],
        "render": mode,
        "mesh": None,
        "length_scale": float(num(rend.get("m_LengthScale"), 2)),
        "velocity_scale": float(num(rend.get("m_VelocityScale"))),
        # `m_MaxParticleSize`: a billboard is never wider than this fraction of the view's height.
        "max_size": float(num(rend.get("m_MaxParticleSize"), 0.5)),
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
        "material": look_of(mats[0] if mats else None, paths, textures),
    }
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
    if on("SizeModule"):
        m = ps["SizeModule"]
        e["size_life"] = axes(m, ("curve", "y", "z"), 1.0) if int(num(m.get("separateAxes"))) else [mmc(m["curve"])]
    if on("RotationModule"):
        m = ps["RotationModule"]
        e["spin"] = axes(m, ("x", "y", "curve")) if int(num(m.get("separateAxes"))) else [mmc(m["curve"])]
    if on("VelocityModule"):
        v = ps["VelocityModule"]
        e["velocity"] = {
            "linear": axes(v, ("x", "y", "z")), "orbital": axes(v, ("orbitalX", "orbitalY", "orbitalZ")),
            "offset": axes(v, ("orbitalOffsetX", "orbitalOffsetY", "orbitalOffsetZ")), "radial": mmc(v.get("radial")),
            "speed": mmc(v.get("speedModifier"), 1.0), "world": int(num(v.get("inWorldSpace"))) == 1,
        }
    if on("ClampVelocityModule"):
        v = ps["ClampVelocityModule"]
        e["limit"] = {
            "separate": int(num(v.get("separateAxis"))) == 1, "axes": axes(v, ("x", "y", "z"), 1.0),
            "magnitude": mmc(v.get("magnitude"), 1.0), "world": int(num(v.get("inWorldSpace"))) == 1,
            "dampen": float(num(v.get("dampen"))), "drag": mmc(v.get("drag")),
            "drag_size": int(num(v.get("multiplyDragByParticleSize"))) == 1,
            "drag_velocity": int(num(v.get("multiplyDragByParticleVelocity"))) == 1,
        }
    if on("InheritVelocityModule"):
        v = ps["InheritVelocityModule"]
        e["inherit"] = {"current": int(num(v.get("m_Mode"))) == 1, "curve": mmc(v.get("m_Curve"))}
    if on("NoiseModule"):
        v = ps["NoiseModule"]
        e["noise"] = {
            "strength": axes(v, ("strength", "strengthY", "strengthZ"), 1.0)
            if int(num(v.get("separateAxes"))) else [mmc(v.get("strength"), 1.0)],
            "frequency": float(num(v.get("frequency"), 0.5)), "damping": int(num(v.get("damping"), 1)) == 1,
            "octaves": int(num(v.get("octaves"), 1)), "octave_multiplier": float(num(v.get("octaveMultiplier"), 0.5)),
            "octave_scale": float(num(v.get("octaveScale"), 2)), "scroll": mmc(v.get("scrollSpeed")),
            "position": mmc(v.get("positionAmount"), 1.0), "rotation": mmc(v.get("rotationAmount")),
            "size": mmc(v.get("sizeAmount")),
            # `quality` 0 low (1D), 1 medium (2D), 2 high (3D noise); `remap`: the noise value through a curve.
            "quality": int(num(v.get("quality"), 2)),
            "remap": (axes(v, ("remap", "remapY", "remapZ"), 1.0) if int(num(v.get("separateAxes")))
                      else [mmc(v.get("remap"), 1.0)]) if int(num(v.get("remapEnabled"))) else None,
        }
    if on("ForceModule"):
        v = ps["ForceModule"]
        # Force over lifetime: an acceleration per axis (local or world), a new random each frame when asked.
        e["force"] = {"axes": axes(v, ("x", "y", "z")), "world": int(num(v.get("inWorldSpace"))) == 1,
                      "randomize": int(num(v.get("randomizePerFrame"))) == 1}
    if on("RotationBySpeedModule"):
        v = ps["RotationBySpeedModule"]
        # Rotation by speed: an angular velocity read at where the speed lies in `range`.
        e["spin_speed"] = {"axes": axes(v, ("x", "y", "curve")) if int(num(v.get("separateAxes")))
                           else [mmc(v["curve"])], "range": vec(v.get("range") or {"x": 0, "y": 1}, "xy")}
    if on("CollisionModule"):
        v = ps["CollisionModule"]
        planes = []
        for ref in v.get("m_Planes") or []:
            if fid(ref):
                # A plane is a Transform: its position and up axis, in the effect's frame (Bevy space).
                ppos, prot, _, _, _ = to_root(doc, fid(doc.get(fid(ref))[1]["m_GameObject"]), top)
                planes.append({"pos": bevy_pos(ppos), "normal": bevy_pos(quat_rot(prot, [0.0, 1.0, 0.0]))})
        e["collision"] = {
            # `type` 0 planes, 1 world (here: the match's colliders).
            "world": int(num(v.get("type"))) == 1, "planes": planes,
            "dampen": mmc(v.get("m_Dampen")), "bounce": mmc(v.get("m_Bounce"), 1.0),
            "lifetime_loss": mmc(v.get("m_EnergyLossOnCollision")),
            "min_kill": float(num(v.get("minKillSpeed"))), "max_kill": float(num(v.get("maxKillSpeed"), 10000)),
            "radius_scale": float(num(v.get("radiusScale"), 1)),
        }
    if on("LightsModule"):
        v = ps["LightsModule"]
        light = light_of(doc, v.get("light") or {}, paths)
        if light:
            e["lights"] = dict(light, **{
                "ratio": float(num(v.get("ratio"))), "random": int(num(v.get("randomDistribution"), 1)) == 1,
                # `color`: x the particle's colour; `range`: x its size; `intensity`: x its alpha.
                "use_color": int(num(v.get("color"), 1)) == 1, "size_range": int(num(v.get("range"), 1)) == 1,
                "alpha_intensity": int(num(v.get("intensity"), 1)) == 1,
                "range_curve": mmc(v.get("rangeCurve"), 1.0), "intensity_curve": mmc(v.get("intensityCurve"), 1.0),
                "max": int(num(v.get("maxLights"), 20)),
            })
    if on("UVModule"):
        uv = ps["UVModule"]
        e["sheet"] = {
            "tiles": [max(1, int(num(uv.get("tilesX"), 1))), max(1, int(num(uv.get("tilesY"), 1)))],
            # `animationType` 0 whole sheet, 1 single row (`rowMode` 0 custom `rowIndex`, 1 random, 2 mesh).
            "row": int(num(uv.get("animationType"))) == 1, "row_mode": int(num(uv.get("rowMode"), 1)),
            "row_index": int(num(uv.get("rowIndex"))),
            "frame": mmc(uv.get("frameOverTime")), "start": mmc(uv.get("startFrame")),
            "cycles": float(num(uv.get("cycles"), 1)),
        }
    if on("TrailModule"):
        t = ps["TrailModule"]
        e["trail"] = {
            # `mode` 0 particles (a ribbon behind each), 1 ribbon (through the particles; taken as 0, inferred).
            "ratio": float(num(t.get("ratio"), 1)), "lifetime": mmc(t.get("lifetime"), 1.0),
            "min_vertex_distance": float(num(t.get("minVertexDistance"), 0.2)),
            "texture_mode": int(num(t.get("textureMode"))), "world": int(num(t.get("worldSpace"))) == 1,
            "die_with_particles": int(num(t.get("dieWithParticles"), 1)) == 1,
            "size_affects_width": int(num(t.get("sizeAffectsWidth"), 1)) == 1,
            "size_affects_lifetime": int(num(t.get("sizeAffectsLifetime"))) == 1,
            "inherit_color": int(num(t.get("inheritParticleColor"), 1)) == 1,
            "life_color": mmg(t["colorOverLifetime"]), "width": mmc(t.get("widthOverTrail"), 1.0),
            "color_trail": mmg(t["colorOverTrail"]),
            # The renderer's second material draws the trails.
            "material": look_of(mats[1] if len(mats) > 1 else None, paths, textures),
        }
    if on("SubModule"):
        raw = ps["SubModule"].get("subEmitters") or []
        for sub in raw if isinstance(raw, list) else [raw]:
            if isinstance(sub, dict) and fid(sub.get("emitter")):
                # `type` 0 birth, 1 collision, 2 death, 3 trigger, 4 manual; the sub-emitter's index is filled in
                # once the effect's emitters are known.
                e["subs"].append({"kind": int(num(sub.get("type"))), "system": fid(sub["emitter"]),
                                  "probability": float(num(sub.get("emitProbability"), 1)),
                                  "properties": int(num(sub.get("properties")))})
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
    e["_id"] = ps_id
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
    subs = set()
    for f in doc.of_class(198):
        sm = doc.get(f)[1].get("SubModule") or {}
        raw = sm.get("subEmitters") or [] if int(num(sm.get("enabled"))) else []
        subs |= {fid(x.get("emitter")) for x in (raw if isinstance(raw, list) else [raw]) if isinstance(x, dict)}
    out = []
    for f in sorted(doc.of_class(198)):
        ids = names_ids(doc, fid(doc.get(f)[1]["m_GameObject"]))
        inside = [gos[i] for i in ids]
        if (part and top not in ids) or (not part and any(p in inside for p in parts)):
            continue
        e = emitter(doc, f, paths, textures, top, laser, sizes, subs)
        if e:
            out.append(e)
    # Sub-emitters by their index in the effect's list (one that draws nothing is dropped).
    index = {e["_id"]: i for i, e in enumerate(out)}
    for e in out:
        e["subs"] = [dict(s, system=index[s["system"]]) for s in e["subs"] if s["system"] in index]
    for e in out:
        del e["_id"]
    return out


# LineRenderer effects (`DragonsGraspChainSnapVFX`): the line, its material and its legacy `Animation` clip.
LINES = {"DragonsGraspChainSnapVFX": "GameObject/DragonsGraspChainSnapVFX.prefab"}


def clip_curves(path):
    """A legacy AnimationClip's curves the client plays: `scale` (the x of `m_ScaleCurves`) and the float curves
    by attribute (`material._Color.r`, `m_Parameters.widthMultiplier`, ..)."""
    doc = Doc(path)
    clip = doc.get(doc.of_class(74)[0])[1]
    out = {"__map": True}
    for c in clip.get("m_ScaleCurves") or []:
        ks = (c.get("curve") or {}).get("m_Curve") or []
        out["scale"] = [[float(num(k["time"])), float(num(k["value"]["x"])), float(num(k["inSlope"]["x"])),
                         float(num(k["outSlope"]["x"]))] for k in (ks if isinstance(ks, list) else [ks])]
    for c in clip.get("m_FloatCurves") or []:
        out[c["attribute"]] = keys(c.get("curve"))
    length = float(num((clip.get("m_AnimationClipSettings") or {}).get("m_StopTime"), 1))
    return out, length


def line_effect(path, paths, textures):
    doc = Doc(path)
    lr = doc.get(doc.of_class(120)[0])[1]
    anim = doc.get(doc.of_class(111)[0])[1]
    par = lr["m_Parameters"]
    curves, length = clip_curves(paths[anim["m_Animation"]["guid"]])
    pts = lr.get("m_Positions") or []
    mats = [m for m in (lr.get("m_Materials") or []) if isinstance(m, dict)]
    return {
        # Unity space (the client turns them): the points in the line's local frame (`m_UseWorldSpace` 0).
        "points": [vec(p) for p in (pts if isinstance(pts, list) else [pts])],
        "width": float(num(par.get("widthMultiplier"), 1)), "width_curve": keys(par.get("widthCurve")),
        "color": gradient(par["colorGradient"]),
        # `textureMode` 0 stretch, 1 tile (once per world unit x `textureScale`).
        "texture_mode": int(num(par.get("textureMode"))), "texture_scale": vec(par.get("textureScale") or {}, "xy"),
        "material": look_of(mats[0] if mats else None, paths, textures),
        "clip": curves, "clip_length": length,
    }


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


OPTIONAL = {"shape", "color_life", "texture", "mesh", "size_life", "spin", "velocity", "limit", "inherit", "noise",
            "sheet", "trail", "emission", "force", "spin_speed", "collision", "lights", "remap"}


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
    lines = {"__map": True, **{name: line_effect(os.path.join(EXP, path), paths, textures) for name, path in LINES.items()}}
    for name, path in TEXTURES.items():
        textures[name] = os.path.join(EXP, path)
    from PIL import Image

    texfiles = {"__map": True}
    # `TextureImporter` `wrapU` 0 (Repeat): a tiled line or trail repeats the texture; the others clamp.
    repeat = []
    for name, src in textures.items():
        meta = src + ".meta"
        if os.path.exists(meta) and any(ln.strip() == "wrapU: 0" for ln in open(meta, encoding="utf-8")):
            repeat.append(name)
        dst = os.path.join(OUT, "textures", name + ".png")
        if src == DEFAULT_PARTICLE:
            default_particle(dst)
            texfiles[name] = "textures/" + name + ".png"
            continue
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
    with open(os.path.join(OUT, "abilities.ron"), "w", encoding="utf-8") as f:
        f.write("// Written by tools/scripts/ability_assets.py from the AssetRipper export; docs/port/abilities.md.\n")
        f.write(ron({"version": 2, "sounds": sounds, "effects": effects, "textures": texfiles, "models": models,
                     "lines": lines, "repeat": sorted(repeat)}) + "\n")
    count = sum(len(v) for k, v in effects.items() if k != "__map")
    print(f"{len(groups)} sound groups, {len(effects) - 1} effects ({count} emitters), {len(textures)} textures -> {OUT}")


def test():
    # A MinMaxCurve keeps its mode, scalars and (for curve modes) its keys with their tangents.
    assert mmc({"minMaxState": "3", "scalar": "1.3", "minScalar": "0.6"}) == {"m": 3, "s": 1.3, "lo": 0.6, "max": [],
                                                                              "min": []}
    c = mmc({"minMaxState": "1", "scalar": "2", "maxCurve": {"m_Curve": [
        {"time": "0", "value": "1", "inSlope": "0", "outSlope": "-1"}, {"time": "1", "value": "0.5", "inSlope": "Infinity",
                                                                       "outSlope": "0"}]}})
    assert c["m"] == 1 and c["s"] == 2.0 and c["max"][0] == [0.0, 1.0, 0.0, -1.0] and c["max"][1][2] == float("inf")
    assert mmc(None, 1.0) == {"m": 0, "s": 1.0, "lo": 1.0, "max": [], "min": []}
    # Gradient times are 0..65535; only the first m_NumColorKeys / m_NumAlphaKeys slots count.
    g = {"m_NumColorKeys": "2", "m_NumAlphaKeys": "2", "ctime0": "0", "ctime1": "65535", "atime0": "0",
         "atime1": "65535", "key0": {"r": "1", "g": "0", "b": "0", "a": "1"}, "key1": {"r": "0", "g": "0", "b": "1",
                                                                                         "a": "0"}}
    assert gradient(g) == {"colors": [[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0]], "alphas": [[0.0, 1.0], [1.0, 0.0]],
                           "fixed": False}
    # Blend states: (SrcAlpha, One) adds, (SrcAlpha, OneMinusSrcAlpha) blends.
    assert BLENDS[(5, 1)] == 1 and BLENDS[(5, 10)] == 0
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
