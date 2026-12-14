"""How each scene of the build is lit (Task 20, docs/port/client.md "Rendering"): its RenderSettings (ambient
mode and colours, the ambient probe Unity computed for it, fog, the skybox material with its shader and
properties) and its active directional lights (world rotation, colour, intensity, shadows), read from the
game's own level files with UnityPy. The AssetRipper export has the same numbers except the ambient probe,
which only the build stores.

Usage (the repo venv):
  target/venv/bin/python -I tools/scripts/render_tables.py [<game data dir>]
    <game data dir>: the folder holding level0, globalgamemanagers ... (default ignored/1v1.LOL/1v1_LOL_Data)
Writes ignored/re/render/scenes.json (RENDER_TABLES_OUT: another file), never git:
  {"<scene path without Assets/Scenes/ and .unity>": {
     "ambient_mode": 0 skybox | 1 trilight | 3 flat, "ambient_sky": [r,g,b], "ambient_equator", "ambient_ground",
     "ambient_intensity", "ambient_probe": [27 floats: SphericalHarmonicsL2, 9 per colour channel],
     "fog": bool, "fog_color", "fog_mode", "fog_density", "fog_start", "fog_end",
     "skybox": null | {"material", "shader", "keywords": [..], "floats": {..}, "colors": {..}, "texture": name | null},
     "sky": null | the name render_assets.py bakes this sky under: the material's, and for the procedural sky
            (which draws the sun) also where the sun is, `Default-Skybox_<azimuth>_<elevation>_<hash>` (whole degrees; the hash tells suns of
            different colours apart),
     "lights": [{"path", "color": [r,g,b], "intensity", "rotation": [x,y,z,w] (world, Unity axes),
                 "shadows": 0 none | 1 hard | 2 soft, "shadow_strength", "bias", "normal_bias"}]}}
Colours are as authored (the project renders in gamma space, ProjectSettings m_ActiveColorSpace 0).
"""
import hashlib
import json
import math
import os
import sys

import UnityPy

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.environ.get("RENDER_TABLES_OUT") or os.path.join(ROOT, "ignored/re/render/scenes.json")


def rgb(c):
    return [c["r"], c["g"], c["b"]]


def qmul(a, b):
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]


def placed(go):
    """(path, world rotation, active in hierarchy) of a GameObject."""
    names, rot, active = [], [0.0, 0.0, 0.0, 1.0], True
    while go is not None:
        names.append(go.m_Name)
        active = active and bool(go.m_IsActive)
        tr = next(c.component.deref() for c in go.m_Component if c.component.deref().type.name in ("Transform", "RectTransform"))
        t = tr.read_typetree()
        q = t["m_LocalRotation"]
        rot = qmul([q["x"], q["y"], q["z"], q["w"]], rot)
        father = tr.read().m_Father
        go = father.deref_parse_as_object().m_GameObject.deref_parse_as_object() if father.m_PathID else None
    return "/".join(reversed(names)), rot, active


def rotate(q, v):
    """The vector v turned by the quaternion q (x, y, z, w)."""
    x, y, z, w = q
    c = [y * v[2] - z * v[1], z * v[0] - x * v[2], x * v[1] - y * v[0]]
    d = [y * c[2] - z * c[1], z * c[0] - x * c[2], x * c[1] - y * c[0]]
    return [v[i] + 2 * (w * c[i] + d[i]) for i in range(3)]


def sky_name(s):
    """The name the scene's sky is baked under."""
    sb = s.get("skybox")
    if sb is None:
        return None
    name = sb["material"].replace(" ", "_")
    if sb["shader"] != "Skybox/Procedural":
        return name
    # `_WorldSpaceLightPos0`, `_LightColor0`: the scene's sun (RenderSettings.m_Sun is unset everywhere: the
    # brightest directional light, and each scene has one).
    sun = s["lights"][0]
    to_sun = [-c for c in rotate(sun["rotation"], [0.0, 0.0, 1.0])]
    az = round(math.degrees(math.atan2(to_sun[0], to_sun[2]))) % 360
    el = round(math.degrees(math.asin(max(-1.0, min(1.0, to_sun[1])))))
    # The sun disc takes the light's colour, normalised once it is 1 or brighter (Skybox-Procedural.shader).
    c = [x * sun["intensity"] for x in sun["color"]]
    n = max(0.25, min(1.0, math.sqrt(sum(x * x for x in c))))
    key = json.dumps([sb, [round(x, 4) for x in to_sun], [round(x / n, 4) for x in c]], sort_keys=True)
    return "%s_%03d_%02d_%s" % (name, az, el, hashlib.sha1(key.encode()).hexdigest()[:6])


def skybox(material):
    if not material.m_PathID:
        return None
    m = material.deref_parse_as_object()
    t = m.object_reader.read_typetree()
    saved = t["m_SavedProperties"]
    tex = None
    for name, env in saved["m_TexEnvs"]:
        if name == "_Tex" and env["m_Texture"]["m_PathID"]:
            tex = m.m_SavedProperties.m_TexEnvs[[n for n, _ in saved["m_TexEnvs"]].index(name)][1].m_Texture.deref_parse_as_object().m_Name
    return {
        "material": m.m_Name,
        "shader": m.m_Shader.deref_parse_as_object().m_ParsedForm.m_Name,
        "keywords": sorted(t.get("m_ValidKeywords") or (t.get("m_ShaderKeywords") or "").split()),
        "floats": dict(saved["m_Floats"]),
        "colors": {k: [v["r"], v["g"], v["b"], v["a"]] for k, v in saved["m_Colors"]},
        "texture": tex,
    }


def scene(level):
    env = UnityPy.load(level)
    out = {"lights": []}
    for o in env.objects:
        if o.type.name == "RenderSettings":
            t = o.read_typetree()
            out.update(
                ambient_mode=t["m_AmbientMode"],
                ambient_sky=rgb(t["m_AmbientSkyColor"]),
                ambient_equator=rgb(t["m_AmbientEquatorColor"]),
                ambient_ground=rgb(t["m_AmbientGroundColor"]),
                ambient_intensity=t["m_AmbientIntensity"],
                ambient_probe=[t["m_AmbientProbe"]["sh[%2d]" % i] for i in range(27)],
                fog=bool(t["m_Fog"]),
                fog_color=rgb(t["m_FogColor"]),
                fog_mode=t["m_FogMode"],
                fog_density=t["m_FogDensity"],
                fog_start=t["m_LinearFogStart"],
                fog_end=t["m_LinearFogEnd"],
                skybox=skybox(o.read().m_SkyboxMaterial),
            )
        elif o.type.name == "Light":
            t = o.read_typetree()
            if t["m_Type"] != 1 or not t["m_Enabled"]:
                continue  # directional lights only (1); the others belong to props and effects
            path, rot, active = placed(o.read().m_GameObject.deref_parse_as_object())
            if not active:
                continue
            s = t["m_Shadows"]
            out["lights"].append({
                "path": path,
                "color": rgb(t["m_Color"]),
                "intensity": t["m_Intensity"],
                "rotation": rot,
                "shadows": s["m_Type"],
                "shadow_strength": s["m_Strength"],
                "bias": s["m_Bias"],
                "normal_bias": s["m_NormalBias"],
            })
    out["lights"].sort(key=lambda l: l["path"])
    return out


def main():
    data = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "ignored/1v1.LOL/1v1_LOL_Data")
    env = UnityPy.load(os.path.join(data, "globalgamemanagers"))
    build = next(o for o in env.objects if o.type.name == "BuildSettings").read_typetree()
    scenes = {}
    for i, path in enumerate(build["scenes"]):
        name = path[len("Assets/Scenes/"):-len(".unity")]
        s = scenes[name] = scene(os.path.join(data, "level%d" % i))
        s["sky"] = sky_name(s)
        print("%-40s sky %-28s lights %d" % (name, s["sky"], len(s["lights"])))
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w") as f:
        json.dump(scenes, f, indent=1, sort_keys=True)
        f.write("\n")
    print("wrote", OUT)


if __name__ == "__main__":
    main()
